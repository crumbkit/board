//! The credential scan of what a write adds
//! (docs/architecture/writes/credentials/scan.md): every write sends its
//! changed files, its new paths and its commit message to gitleaks, and a
//! finding on an added line refuses the write unless the owner approved
//! it. What a refusal shows is cut by gitleaks's own findings.

use std::borrow::Cow;

use board_model::{LogicalPath, ObjectId, parse_json};

use board_tree::Lock;

use super::{Failure, Prepared, PutError, Redacted, WriteError};
use crate::board::Board;
use crate::effects::{Approval, EffectError};
use crate::gitleaks::Gitleaks;

mod prefilter;
mod shown;
#[cfg(test)]
pub(crate) use prefilter::could_hold;
pub use shown::shown_output;
pub(crate) use shown::{field_texts, line_pointers, lined_texts, refusal_texts};

/// What a put's credential scan needs: gitleaks, and the rules
/// `--allow-credential` names, which the owner's approval lets one write
/// store.
#[derive(Clone, Debug)]
pub struct Credentials {
    pub gitleaks: Gitleaks,
    pub allowed: Vec<String>,
    /// The time an approval's lapse is checked against: none reads the
    /// Mac's clock. Only a test sets one, through `Credentials::at`.
    now: Option<std::time::SystemTime>,
    /// Set for the board a put reaches through a mount, whose root board's
    /// lock is held while it writes: it leaves the ask and the removal of
    /// ask records to the root, which makes them once that lock is
    /// released, since the root may be the personal board.
    through_mount: bool,
    /// The ask records of the approvals a put reached through a mount
    /// used, which the root removes once its lock is released.
    spent: std::cell::RefCell<Vec<LogicalPath>>,
}

/// A finding on a line a write adds. It holds no part of the secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credential {
    /// Where the file is, by logical path.
    pub path: LogicalPath,
    /// The `/`-separated path in its repository's working tree.
    pub file: String,
    /// The gitleaks rule, such as `github-pat`.
    pub rule: String,
    /// From 1, in the file as written.
    pub line: u64,
    /// The last line the finding spans, from 1. It is past the file's end
    /// when the text gitleaks read after the file completes the finding.
    pub last: u64,
    /// For a record, the JSON pointer of the value on that line.
    pub pointer: Option<String>,
    /// The commit that stores it, once the write commits: in a write
    /// through a mount, the mounted repository's commit.
    pub commit: Option<ObjectId>,
}

impl Credentials {
    /// A scan with `gitleaks` that lets the owner approve what `allowed`'s
    /// rules find, checking an approval's lapse by the Mac's clock.
    #[must_use]
    pub const fn new(gitleaks: Gitleaks, allowed: Vec<String>) -> Self {
        Self {
            gitleaks,
            allowed,
            now: None,
            through_mount: false,
            spent: std::cell::RefCell::new(Vec::new()),
        }
    }

    /// Marks this scan as the one a put reached through a mount runs.
    pub(crate) const fn through_mount(&mut self) {
        self.through_mount = true;
    }

    /// The time an approval's lapse is checked against.
    pub(crate) fn now(&self) -> std::time::SystemTime {
        self.now.unwrap_or_else(std::time::SystemTime::now)
    }

    /// Checks an approval's lapse against `now` in place of the clock.
    #[cfg(test)]
    pub(crate) const fn at(&mut self, now: std::time::SystemTime) {
        self.now = Some(now);
    }

    /// The same scan, allowing no rule.
    #[must_use]
    pub fn unallowed(&self) -> Self {
        Self {
            allowed: Vec::new(),
            ..self.clone()
        }
    }
}

/// `error`, a put that failed after it changed files an approval admitted,
/// with its hint naming each of `kept`, the ask records Board could not
/// remove, so the owner removes them.
pub(crate) fn naming_kept(error: PutError, kept: &[LogicalPath]) -> PutError {
    if kept.is_empty() {
        return error;
    }
    let kept: Vec<&str> = kept.iter().map(LogicalPath::as_str).collect();
    let note = format!(
        "the personal board still holds the ask record {}; while it stays, the same put writes again whenever the path holds its earlier content, until the approval lapses, so the owner removes it",
        kept.join(", ")
    );
    let hint = match error.refusal().hint {
        Some(hint) => format!("{hint}; {note}"),
        None => note,
    };
    PutError::Redacted(Box::new(Redacted {
        code: error.code(),
        message: error.to_string(),
        hint: Some(hint),
        fields: error.fields(),
    }))
}

/// What the scan of one write found.
#[derive(Debug, Default)]
pub(crate) struct Scan {
    /// Each finding, with the index of its prepared file.
    pub(crate) found: Vec<(usize, Credential)>,
}

/// Whether `old`, the lines HEAD's blob holds, holds `span` as consecutive
/// lines in the same order. A finding is ignored only when HEAD already
/// held every line it spans, so a key whose lines HEAD held apart, out of
/// order or without its END line still counts.
pub(crate) fn held_span<T: PartialEq>(old: &[T], span: &[T]) -> bool {
    !span.is_empty() && old.windows(span.len()).any(|window| window == span)
}

/// What one part of gitleaks's input holds: a prepared file, by its index,
/// or the write's new paths and its commit message.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Holds {
    File(usize),
    Names,
}

/// One part of gitleaks's input: what it holds, the line it starts on, its
/// lines, and the lines HEAD's blob holds where it lands.
struct Part {
    holds: Holds,
    start: u64,
    new: Vec<String>,
    old: Vec<String>,
}

impl Part {
    /// Whether HEAD's blob held lines `first` to `last` of this part, from
    /// 1, consecutive and in order. A span that runs past the part is not
    /// held.
    fn held(&self, first: u64, last: u64) -> bool {
        let (Ok(first), Ok(last)) = (usize::try_from(first), usize::try_from(last)) else {
            return false;
        };
        (self.new.get(first.saturating_sub(1)..last)).is_some_and(|span| held_span(&self.old, span))
    }
}

/// gitleaks's input, built a part at a time.
#[derive(Default)]
struct Input {
    bytes: Vec<u8>,
    parts: Vec<Part>,
    next: u64,
}

impl Input {
    /// Adds the whole of `text` as a part holding `holds`, unless it is
    /// what HEAD's blob, `old`, already holds. No prefilter decides: every
    /// changed text goes to gitleaks whole, since a credential that spans
    /// lines can be completed by a private key's END line, or by lines
    /// moved or removed.
    fn add(&mut self, holds: Holds, text: &str, old: Option<&str>) {
        if old.is_some_and(|old| old.lines().eq(text.lines())) {
            return;
        }
        let new: Vec<String> = text.lines().map(str::to_owned).collect();
        let lines = u64::try_from(new.len()).unwrap_or(u64::MAX);
        self.bytes.extend_from_slice(text.as_bytes());
        if !text.ends_with('\n') {
            self.bytes.push(b'\n');
        }
        self.parts.push(Part {
            holds,
            start: self.next.max(1),
            new,
            old: old.map_or_else(Vec::new, |old| old.lines().map(str::to_owned).collect()),
        });
        self.next = self.next.max(1) + lines.max(1);
    }

    /// The part gitleaks's `line` of the input is in.
    fn part(&self, line: u64) -> Option<&Part> {
        (self.parts.iter()).find(|part| {
            let lines = u64::try_from(part.new.len()).unwrap_or(u64::MAX);
            (part.start..part.start.saturating_add(lines.max(1))).contains(&line)
        })
    }
}

/// One file a scan reads: where it lands, the bytes the write puts there,
/// and what HEAD's blob holds there.
struct Scanning<'a> {
    path: &'a LogicalPath,
    file: &'a str,
    bytes: &'a [u8],
    old: Option<Vec<u8>>,
}

/// Scans `files` and `names`, the new paths and commit message, with one
/// gitleaks process. A finding counts unless HEAD's blob held every
/// line it spans, consecutive and in order. A finding in `names` refuses
/// at once, naming only its rule, and one gitleaks puts on a line Board
/// did not send refuses as unscanned.
fn scan(
    gitleaks: &Gitleaks,
    files: &[Scanning<'_>],
    names: &str,
) -> Result<Vec<(usize, Credential)>, PutError> {
    let mut input = Input::default();
    for (at, file) in files.iter().enumerate() {
        let text = String::from_utf8_lossy(file.bytes);
        let old = file.old.as_deref().map(String::from_utf8_lossy);
        input.add(Holds::File(at), &text, old.as_deref());
    }
    input.add(Holds::Names, names, None);
    if input.parts.is_empty() {
        return Ok(Vec::new());
    }
    let reported = (gitleaks.stdin(&input.bytes)).map_err(|why| PutError::Unscanned {
        why: why.describe(),
    })?;
    // Each finding that counts: its file, rule, and first and last lines.
    let mut counted: Vec<(usize, String, u64, u64)> = Vec::new();
    // The lines of each finding in a file, counted or held, whose keys a
    // pointer shows as `*`.
    let mut reported_spans: Vec<(usize, u64, u64)> = Vec::new();
    for finding in reported {
        let Some(part) = input.part(finding.line) else {
            return Err(PutError::Unscanned {
                why: format!(
                    "gitleaks reported a finding on line {}, which is past what Board gave it",
                    finding.line
                ),
            });
        };
        let line = finding.line - part.start + 1;
        let last = finding.end_line.max(finding.line) - part.start + 1;
        if let Holds::File(at) = part.holds {
            reported_spans.push((at, line, last));
        }
        if part.held(line, last) {
            continue;
        }
        let Holds::File(at) = part.holds else {
            return Err(PutError::NamedCredential { rule: finding.rule });
        };
        counted.push((at, finding.rule, line, last));
    }
    let found = (counted.iter())
        .map(|(at, rule, line, last)| {
            let file = &files[*at];
            // A key on any line a finding in this file spans, counted or
            // held, shows as `*`, so a pointer never copies a key HEAD held.
            let spanned = |number: u64| {
                (reported_spans.iter())
                    .any(|(other, first, last)| other == at && (*first..=*last).contains(&number))
            };
            let pointer = (board_model::is_json_file(file.file))
                .then(|| parse_json(file.bytes).ok())
                .flatten()
                .and_then(|value| {
                    let pointers = line_pointers(&value, &spanned);
                    pointers
                        .get(usize::try_from(*line).ok()?.checked_sub(1)?)
                        .cloned()
                });
            let credential = Credential {
                path: file.path.clone(),
                file: file.file.to_owned(),
                rule: rule.clone(),
                line: *line,
                last: *last,
                pointer,
                commit: None,
            };
            (*at, credential)
        })
        .collect();
    Ok(found)
}

/// Refuses with the first finding [`scan`] makes in `files` and `names`,
/// whatever `--allow-credential` names.
fn refuse_first(gitleaks: &Gitleaks, files: &[Scanning<'_>], names: &str) -> Result<(), PutError> {
    match scan(gitleaks, files, names)?.into_iter().next() {
        Some((_, found)) => Err(PutError::Credential(Box::new(found))),
        None => Ok(()),
    }
}

impl Board {
    /// Scans each prepared file in `written` whose text differs from the
    /// file HEAD holds, and the write's new paths and commit `message`,
    /// for a credential.
    /// Text that is not UTF-8 is read with each invalid byte replaced. One
    /// gitleaks process reads every part on stdin. A finding is ignored
    /// only when HEAD's blob held every line it spans, consecutive and in
    /// order, so a key whose END line a later put adds, or whose lines HEAD
    /// held in another order, counts.
    ///
    /// A board with no [`Credentials`] scans nothing: every write path that
    /// opens a board must call [`Board::scan_with`] or [`Board::scan_like`]
    /// before it writes, or its writes commit unscanned. Nothing enforces
    /// that today; a board that refuses to write until it is given a scan,
    /// or told explicitly to write unscanned, would, but it needs every
    /// caller of `Board::open` that writes, most of them tests, to opt in.
    pub(crate) fn scan_credentials(
        &self,
        prepared: &[Prepared],
        written: &[Cow<'_, [u8]>],
        message: &str,
    ) -> Result<Scan, PutError> {
        let Some(credentials) = &self.credentials else {
            return Ok(Scan::default());
        };
        let _timed = self.timed("put.credentials");
        let repository = self.repository();
        let mut files = Vec::with_capacity(prepared.len());
        let mut names = String::new();
        for (item, bytes) in prepared.iter().zip(written) {
            let old = repository
                .head_bytes(&item.target.path)
                .map_err(|error| PutError::Write(error.into()))?;
            if old.is_none() {
                for name in [item.path.as_str(), item.target.path.as_str()] {
                    names.push_str(name);
                    names.push('\n');
                }
            }
            files.push(Scanning {
                path: &item.path,
                file: &item.target.path,
                bytes,
                old,
            });
        }
        names.push_str(message);
        let found = scan(&credentials.gitleaks, &files, &names)?;
        Ok(Scan { found })
    }

    /// Refuses `bytes`, all of what a put lands at `file`, which `path`
    /// names, when gitleaks finds a credential in them that HEAD's blob
    /// did not already hold, or in `path` when HEAD has no `file`,
    /// whatever `--allow-credential` names. An owner write under
    /// `effects/` runs this before it builds the statement the owner
    /// signs, so no credential reaches that statement.
    pub(crate) fn refuse_any_credential(
        &self,
        path: &LogicalPath,
        file: &str,
        bytes: &[u8],
    ) -> Result<(), PutError> {
        let Some(credentials) = &self.credentials else {
            return Ok(());
        };
        let old =
            (self.repository().head_bytes(file)).map_err(|error| PutError::Write(error.into()))?;
        let names = if old.is_none() {
            format!("{path}\n{file}\n")
        } else {
            String::new()
        };
        let files = [Scanning {
            path,
            file,
            bytes,
            old,
        }];
        refuse_first(&credentials.gitleaks, &files, &names)
    }

    /// Refuses `bytes`, a `put --file` at `path` that goes to the board's
    /// store as an attachment, when gitleaks finds a credential in them,
    /// whatever `--allow-credential` names, so no credential reaches the
    /// store. The attachment record the put then writes is scanned as any
    /// write is, path included.
    pub(crate) fn refuse_attached_credential(
        &self,
        path: &LogicalPath,
        bytes: &[u8],
    ) -> Result<(), PutError> {
        let Some(credentials) = &self.credentials else {
            return Ok(());
        };
        let file = path.as_str().trim_start_matches('/').to_owned();
        let files = [Scanning {
            path,
            file: &file,
            bytes,
            old: None,
        }];
        refuse_first(&credentials.gitleaks, &files, "")
    }

    /// Refuses `record`, which the owner is asked to sign as a put at
    /// `path`, when gitleaks finds a credential in its canonical JSON or
    /// in `path`, so no statement the owner signs holds one. A board with
    /// no [`Credentials`] scans nothing.
    pub(crate) fn refuse_signed_credential(
        &self,
        path: &str,
        record: &serde_json::Value,
    ) -> Result<(), PutError> {
        let Some(credentials) = &self.credentials else {
            return Ok(());
        };
        let shown: LogicalPath = path.parse().unwrap_or_else(|_| LogicalPath::root());
        let bytes = board_model::canonical_json(record).into_bytes();
        let file = format!("{}.json", path.trim_start_matches('/'));
        let files = [Scanning {
            path: &shown,
            file: &file,
            bytes: &bytes,
            old: None,
        }];
        let names = format!("{path}\n");
        refuse_first(&credentials.gitleaks, &files, &names)
    }

    /// `error`, a refusal of a put to `path` raised before the scan, or
    /// in its place a refusal that names only the rule when gitleaks finds
    /// a credential in `path`, so a refusal never prints a path that holds
    /// one. Any other span gitleaks flags, such as in a value a schema
    /// refusal quotes, shows as `*` ([`Board::echoless`]).
    pub(crate) fn unechoed(&self, path: &LogicalPath, error: PutError) -> PutError {
        // A put through a mount is sent on with this error, not refused.
        let sent = matches!(
            &error,
            PutError::Write(WriteError::ThroughMount {
                inside: Some(_),
                ..
            })
        );
        if sent {
            return error;
        }
        let error = self.unechoed_path(path, error);
        self.echoless(error)
    }

    /// `error`, or in its place a refusal that names only the rule when
    /// gitleaks finds a credential in `path`.
    pub(super) fn unechoed_path(&self, path: &LogicalPath, error: PutError) -> PutError {
        let Some(credentials) = &self.credentials else {
            return error;
        };
        let passed = matches!(
            error,
            PutError::Credential(_) | PutError::NamedCredential { .. } | PutError::Unscanned { .. }
        );
        if passed {
            return error;
        }
        match credentials.gitleaks.stdin(format!("{path}\n").as_bytes()) {
            Ok(found) => (found.into_iter().next()).map_or(error, |found| {
                PutError::NamedCredential { rule: found.rule }
            }),
            Err(why) => PutError::Unscanned {
                why: why.describe(),
            },
        }
    }

    /// Refuses `scan`'s findings whose rule `--allow-credential` does not
    /// name. For the rest it needs the owner's signed approval of the bytes
    /// over `previous`, the blob each file holds under `lock`: with none,
    /// it releases `lock`, files the pending effect and refuses as asked,
    /// or, reached through a mount, leaves the filing to the root board.
    /// Returns the lock and the path of each approval's ask record, which
    /// [`Board::forget_credentials`] removes once the put commits.
    pub(crate) fn approve_credentials(
        &self,
        lock: Lock,
        (prepared, previous): (&[Prepared], &[Option<ObjectId>]),
        written: &[Cow<'_, [u8]>],
        scan: &Scan,
    ) -> Result<(Lock, Vec<LogicalPath>), Failure> {
        let allowed = self.allowed_credentials();
        let refused: Vec<(usize, PutError)> = (scan.found.iter())
            .filter(|(_, found)| !allowed.contains(&found.rule))
            .map(|(at, found)| (*at, PutError::Credential(Box::new(found.clone()))))
            .collect();
        if !refused.is_empty() {
            return Err(Failure::Lines(refused));
        }
        let mut approved = Vec::new();
        for (at, item) in prepared.iter().enumerate() {
            let found: Vec<&Credential> = (scan.found.iter())
                .filter(|(index, _)| *index == at)
                .map(|(_, found)| found)
                .collect();
            if found.is_empty() {
                continue;
            }
            let landing = (&item.path, item.target.path.as_str());
            let put = (&*written[at], previous[at]);
            let approval = self.credential_approval(landing, put, &found);
            match approval.map_err(|error| Failure::Error(error.into()))? {
                Approval::Approved(ask) => approved.push(ask),
                Approval::Ask(asked) => {
                    drop(lock);
                    let error = if self.through_mount() {
                        EffectError::CredentialUnfiled(asked)
                    } else {
                        self.ask_credential(*asked)
                    };
                    return Err(Failure::Error(error.into()));
                }
            }
        }
        Ok((lock, approved))
    }

    /// `asks`, the ask records of the approvals a write used, once it starts
    /// to change files, so they are removed even if the write then fails.
    /// Reached through a mount, the root removes them once its own lock is
    /// released, so they are kept for it and none are returned.
    pub(crate) fn spend_credentials(&self, asks: Vec<LogicalPath>) -> Vec<LogicalPath> {
        match &self.credentials {
            Some(credentials) if credentials.through_mount => {
                credentials.spent.borrow_mut().extend(asks);
                Vec::new()
            }
            _ => asks,
        }
    }

    /// The ask records a put reached through this board spent, for the root
    /// to remove.
    pub(crate) fn spent_credentials(&self) -> Vec<LogicalPath> {
        (self.credentials.as_ref()).map_or_else(Vec::new, |credentials| credentials.spent.take())
    }

    /// Whether a put reached this board through a mount.
    pub(crate) fn through_mount(&self) -> bool {
        (self.credentials.as_ref()).is_some_and(|credentials| credentials.through_mount)
    }

    /// The rules `--allow-credential` names for this board's writes.
    pub(crate) fn allowed_credentials(&self) -> &[String] {
        (self.credentials.as_ref()).map_or(&[], |credentials| &credentials.allowed)
    }

    /// Scans this board's writes for credentials with `credentials`, and
    /// the personal board's writes this board makes, such as a pending
    /// effect, with the same scan and no rule allowed.
    pub fn scan_with(&mut self, credentials: Credentials) {
        self.asker.credentials = Some(credentials.unallowed());
        self.credentials = Some(credentials);
    }

    /// Scans this board's writes as `other` scans its own, allowing no
    /// rule, as a board a plugin's host opens elsewhere does.
    pub(crate) fn scan_like(&mut self, other: &Self) {
        if let Some(credentials) = &other.credentials {
            self.scan_with(credentials.unallowed());
        }
    }
}
