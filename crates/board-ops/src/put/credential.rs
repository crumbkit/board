//! The credential scan of what a write adds
//! (docs/architecture/writes/credentials/scan.md): an in-process prefilter
//! decides whether gitleaks runs, and a finding on an added line refuses
//! the write unless the owner approved it.

use std::borrow::Cow;

use board_model::{LogicalPath, ObjectId, parse_json};
use serde_json::Value;

use board_tree::Lock;

use super::{Failure, Prepared, PutError, WriteError};
use crate::board::Board;
use crate::effects::Approval;
use crate::gitleaks::Gitleaks;

/// What a put's credential scan needs: gitleaks, and the rules
/// `--allow-credential` names, which the owner's approval lets one write
/// store.
#[derive(Clone, Debug)]
pub struct Credentials {
    pub gitleaks: Gitleaks,
    pub allowed: Vec<String>,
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
    /// For a record, the JSON pointer of the value on that line.
    pub pointer: Option<String>,
    /// The commit that stores it, once the write commits: in a write
    /// through a mount, the mounted repository's commit.
    pub commit: Option<ObjectId>,
}

impl Credentials {
    /// The same scan, allowing no rule.
    #[must_use]
    pub fn unallowed(&self) -> Self {
        Self {
            gitleaks: self.gitleaks.clone(),
            allowed: Vec::new(),
        }
    }
}

/// What the scan of one write found.
#[derive(Debug, Default)]
pub(crate) struct Scan {
    /// Each finding, with the index of its prepared file.
    pub(crate) found: Vec<(usize, Credential)>,
}

/// The prefixes of tokens that gitleaks's rules name, which pass a line
/// when a word starts with one.
const PREFIXES: [&str; 24] = [
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "xoxa-",
    "xoxb-",
    "xoxp-",
    "xoxr-",
    "xoxs-",
    "sk-",
    "sk_live_",
    "rk_live_",
    "AKIA",
    "ASIA",
    "AIza",
    "npm_",
    "hf_",
    "eyJ",
    "dop_v1_",
    "doo_v1_",
    "dor_v1_",
];

/// The shortest run of token characters that passes a line.
const RUN: usize = 20;

/// Whether `line` could hold a secret gitleaks would find: it holds
/// `-----BEGIN`, a word that starts with a known prefix, a URL with a
/// password, or a run of [`RUN`] or more of `A-Za-z0-9+=` that holds both
/// a letter and a digit and is not a hex object id, a record id or a
/// timestamp. A run of letters alone, such as `additionalProperties`,
/// does not pass.
pub(crate) fn could_hold(line: &str) -> bool {
    line.contains("-----BEGIN") || prefixed(line) || passworded(line) || mixed_run(line)
}

fn prefixed(line: &str) -> bool {
    PREFIXES.iter().any(|prefix| {
        line.match_indices(prefix).any(|(at, _)| {
            let before = line[..at].chars().next_back();
            before.is_none_or(|before| !before.is_ascii_alphanumeric())
        })
    })
}

/// A URL such as `scheme://user:pass@host`.
fn passworded(line: &str) -> bool {
    line.match_indices("://").any(|(at, scheme)| {
        let rest = &line[at + scheme.len()..];
        let authority = rest
            .split(|c: char| c.is_whitespace() || matches!(c, '/' | '"' | '\''))
            .next()
            .unwrap_or_default();
        authority.split_once('@').is_some_and(|(user, _)| {
            user.split_once(':')
                .is_some_and(|(name, password)| !name.is_empty() && !password.is_empty())
        })
    })
}

fn mixed_run(line: &str) -> bool {
    let token = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '=');
    line.split(|c: char| !token(c))
        .filter(|run| run.len() >= RUN)
        .any(|run| {
            run.bytes().any(|b| b.is_ascii_alphabetic())
                && run.bytes().any(|b| b.is_ascii_digit())
                && !object_id(run)
                && !record_id(run)
                && !timestamp(run)
        })
}

/// A 40- or 64-digit lowercase hex object id.
fn object_id(run: &str) -> bool {
    matches!(run.len(), 40 | 64) && run.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A record's id: 26 lowercase Crockford base32 characters.
fn record_id(run: &str) -> bool {
    run.len() == 26
        && run
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// A time such as `20261129T031539323474Z`: eight digits, `T`, digits, and
/// an optional `Z`.
fn timestamp(run: &str) -> bool {
    let run = run.strip_suffix('Z').unwrap_or(run);
    let Some((date, time)) = run.split_once('T') else {
        return false;
    };
    date.len() == 8
        && !time.is_empty()
        && date.bytes().chain(time.bytes()).all(|b| b.is_ascii_digit())
}

/// Whether `old`, the lines HEAD's blob holds, holds `span` as consecutive
/// lines in the same order. A finding is ignored only when HEAD already
/// held every line it spans, so a key whose lines HEAD held apart, out of
/// order or without its END line still counts.
pub(crate) fn held_span<T: PartialEq>(old: &[T], span: &[T]) -> bool {
    !span.is_empty() && old.windows(span.len()).any(|window| window == span)
}

/// What a pointer shows in place of a key that could hold a secret.
pub(crate) const REDACTED: &str = "*";

/// A pointer segment as a refusal or an effect shows it: `*` when the key
/// is on a line a finding spans, whatever its length, or is long or
/// passes the prefilter, since a credential can be a key.
fn shown_segment(key: &str, spanned: bool) -> String {
    if spanned || key.len() >= RUN || could_hold(key) {
        REDACTED.to_owned()
    } else {
        key.replace('~', "~0").replace('/', "~1")
    }
}

/// The JSON pointer of the value on each line of `value`'s canonical JSON,
/// in order, with each key that could hold a secret shown as `*`, and
/// each key on a line `spanned` names, from 1: `canonical_json` writes
/// each scalar and empty container on its own line, after its key, and a
/// container's brackets on lines of their own.
pub(crate) fn line_pointers(value: &Value, spanned: &dyn Fn(u64) -> bool) -> Vec<String> {
    fn walk(value: &Value, pointer: &str, spanned: &dyn Fn(u64) -> bool, out: &mut Vec<String>) {
        match value {
            Value::Object(members) if !members.is_empty() => {
                out.push(pointer.to_owned());
                for (key, member) in members {
                    // The key is on the first line its member takes.
                    let line = u64::try_from(out.len()).unwrap_or(u64::MAX) + 1;
                    let segment = shown_segment(key, spanned(line));
                    walk(member, &format!("{pointer}/{segment}"), spanned, out);
                }
                out.push(pointer.to_owned());
            }
            Value::Array(items) if !items.is_empty() => {
                out.push(pointer.to_owned());
                for (at, item) in items.iter().enumerate() {
                    walk(item, &format!("{pointer}/{at}"), spanned, out);
                }
                out.push(pointer.to_owned());
            }
            _ => out.push(pointer.to_owned()),
        }
    }
    let mut out = Vec::new();
    walk(value, "", spanned, &mut out);
    out
}

/// `path` as a credential refusal shows it, with `*` for each segment the
/// prefilter passes, since a plugin can derive a path from what it
/// writes, as `tasks add` makes a path from a title.
pub(crate) fn shown_path(path: &LogicalPath) -> LogicalPath {
    if !path.segments().any(could_hold) {
        return path.clone();
    }
    let shown: Vec<&str> = (path.segments())
        .map(|segment| {
            if could_hold(segment) {
                REDACTED
            } else {
                segment
            }
        })
        .collect();
    format!("/{}", shown.join("/"))
        .parse()
        .unwrap_or_else(|_| LogicalPath::root())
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
    /// Adds the whole of `text` as a part holding `holds`, when one of its
    /// lines passes the prefilter and it is not what HEAD's blob, `old`,
    /// already holds. The whole text is read, since a credential that
    /// spans lines can be completed by a line the prefilter skips, such as
    /// a private key's END line, or by lines moved or removed.
    fn add(&mut self, holds: Holds, text: &str, old: Option<&str>) {
        if old.is_some_and(|old| old.lines().eq(text.lines())) || !text.lines().any(could_hold) {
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
/// gitleaks process, when the prefilter passes a line of a file that
/// changed or of `names`. A finding counts unless HEAD's blob held every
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
        if part.held(line, last) {
            continue;
        }
        let Holds::File(at) = part.holds else {
            return Err(PutError::NamedCredential { rule: finding.rule });
        };
        counted.push((at, finding.rule, line, last));
    }
    let found = (counted.iter())
        .map(|(at, rule, line, _)| {
            let file = &files[*at];
            // A key on any line a finding in this file spans shows as `*`.
            let spanned = |number: u64| {
                (counted.iter()).any(|(other, _, first, last)| {
                    other == at && (*first..=*last).contains(&number)
                })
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
                pointer,
                commit: None,
            };
            (*at, credential)
        })
        .collect();
    Ok(found)
}

impl Board {
    /// Scans each prepared file in `written` whose text differs from the
    /// file HEAD holds, and the write's new paths and commit `message`,
    /// for a credential, when the prefilter passes one of their lines.
    /// Text that is not UTF-8 is read with each invalid byte replaced. One
    /// gitleaks process reads every part on stdin. A finding is ignored
    /// only when HEAD's blob held every line it spans, consecutive and in
    /// order, so a key whose END line a later put adds, or whose lines HEAD
    /// held in another order, counts. A board with no [`Credentials`]
    /// scans nothing.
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
    /// did not already hold, whatever `--allow-credential` names. An owner
    /// write under `effects/` runs this before it builds the statement the
    /// owner signs, so no credential reaches that statement.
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
        let files = [Scanning {
            path,
            file,
            bytes,
            old,
        }];
        match scan(&credentials.gitleaks, &files, "")?.into_iter().next() {
            Some((_, found)) => Err(PutError::Credential(Box::new(found))),
            None => Ok(()),
        }
    }

    /// `error`, a refusal of a put to `path` raised before the scan, or
    /// in its place a refusal that names only the rule when gitleaks finds
    /// a credential in `path`, so a refusal never prints a path that holds
    /// one. A path the prefilter does not pass is never scanned.
    pub(crate) fn unechoed(&self, path: &LogicalPath, error: PutError) -> PutError {
        let Some(credentials) = &self.credentials else {
            return error;
        };
        let passed = matches!(
            error,
            PutError::Credential(_) | PutError::NamedCredential { .. } | PutError::Unscanned { .. }
        );
        // A put through a mount is sent on with this error, not refused.
        let sent = matches!(
            &error,
            PutError::Write(WriteError::ThroughMount {
                inside: Some(_),
                ..
            })
        );
        if passed || sent || !path.segments().any(could_hold) {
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
    /// name. For the rest it needs the owner's signed approval: with none,
    /// it releases `lock`, files the pending effect and refuses as asked.
    pub(crate) fn approve_credentials(
        &self,
        lock: Lock,
        prepared: &[Prepared],
        written: &[std::borrow::Cow<'_, [u8]>],
        scan: &Scan,
    ) -> Result<Lock, Failure> {
        let allowed = self.allowed_credentials();
        let refused: Vec<(usize, PutError)> = (scan.found.iter())
            .filter(|(_, found)| !allowed.contains(&found.rule))
            .map(|(at, found)| (*at, PutError::Credential(Box::new(found.clone()))))
            .collect();
        if !refused.is_empty() {
            return Err(Failure::Lines(refused));
        }
        for (at, item) in prepared.iter().enumerate() {
            let found: Vec<&Credential> = (scan.found.iter())
                .filter(|(index, _)| *index == at)
                .map(|(_, found)| found)
                .collect();
            if found.is_empty() {
                continue;
            }
            let landing = (&item.path, item.target.path.as_str());
            let approval = self.credential_approval(landing, &written[at], &found);
            match approval.map_err(|error| Failure::Error(error.into()))? {
                Approval::Approved => {}
                Approval::Ask(effect, path) => {
                    drop(lock);
                    return Err(Failure::Error(self.ask_credential(&effect, path).into()));
                }
            }
        }
        Ok(lock)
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
