//! The credential scan of what a write adds
//! (docs/architecture/writes/credentials/scan.md): every write sends its
//! changed files, its new paths and its commit message to gitleaks, and a
//! finding on an added line refuses the write. What a refusal shows is cut
//! by gitleaks's own findings.

use std::collections::HashMap;

use board_model::{Fields, LogicalPath, parse_json};

use super::{Failure, Prepared, PutError, Warning, WriteError};
use crate::board::Board;
use crate::gitleaks::Gitleaks;

pub(in crate::put) mod input;
mod layers;
mod shown;
pub(in crate::put) use input::{Holds, Input};
pub use shown::try_shown_output;
pub(crate) use shown::{field_texts, line_pointers, lined_texts, refusal_texts};

/// The rule a finding names when a line a write adds is still escaped
/// after [`crate::gitleaks::DECODE_LIMIT`] decodes, so no scan read it
/// decoded.
pub(crate) const ESCAPE_DEPTH: &str = "board-escape-depth";

/// What the message of an [`ESCAPE_DEPTH`] finding says of its line,
/// before the number of decodes.
const STILL_ESCAPED: &str = "is still escaped after Board decodes its escapes";

/// What to do about a line still escaped after the last decode.
pub(crate) const ESCAPE_DEPTH_HINT: &str = "write the value with fewer layers of escaping, such as by decoding a JSON text that was escaped again before it was put, or shorten the run of backslashes on the line the message names; nothing was written";

/// What a [`PutError::Credential`] says. A line still escaped after the
/// last decode may hold no credential, so its message names none.
pub(super) fn message(found: &Credential) -> String {
    let at =
        (found.pointer.as_ref()).map_or_else(String::new, |pointer| format!(" at `{pointer}`"));
    if found.rule == ESCAPE_DEPTH {
        format!(
            "{} holds text on line {}{at} that {} {} times, so nothing is written",
            found.path,
            found.line,
            STILL_ESCAPED,
            crate::gitleaks::DECODE_LIMIT
        )
    } else {
        format!(
            "{} holds a credential that gitleaks's {} rule finds, on line {}{at}, so nothing is written",
            found.path, found.rule, found.line
        )
    }
}

/// The fields of a [`PutError::Credential`]: its path, pointer and rule, by
/// which a batch's hint tells a line still escaped from a credential.
pub(super) fn fields(found: &Credential) -> Fields {
    Fields {
        pointer: found.pointer.clone(),
        rule: Some(found.rule.clone()),
        ..Fields::at(&found.path)
    }
}

/// What a put's credential scan needs: gitleaks. Every finding refuses
/// the write; nothing admits one.
#[derive(Clone, Debug)]
pub struct Credentials {
    pub gitleaks: Gitleaks,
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
}

/// What the scan of one write found.
#[derive(Debug, Default)]
pub(crate) struct Scan {
    /// Each finding, with the index of its prepared file.
    pub(crate) found: Vec<(usize, Credential)>,
    /// Each warning whose new task's path holds a credential from the
    /// record's `$type`, with the index of its record's prepared file.
    pub(crate) typed: Vec<(usize, Warning)>,
}

/// One file a scan reads: where it lands, the bytes the write puts there,
/// and what HEAD's blob holds there.
pub(in crate::put) struct Scanning<'a> {
    pub(in crate::put) path: &'a LogicalPath,
    pub(in crate::put) file: &'a str,
    pub(in crate::put) bytes: &'a [u8],
    pub(in crate::put) old: Option<Vec<u8>>,
}

/// What [`scan`] finds: each credential with the index of its file, and
/// the index of each task whose new paths hold one.
pub(in crate::put) type Found = (Vec<(usize, Credential)>, Vec<usize>);

/// Scans `files`, `names`, the new paths and commit message, and each of
/// `tasks`, a new task's paths, with one gitleaks process. Each file is
/// read as it is, with each quoted string decoded once, and as each layer
/// of [`crate::gitleaks::decoded_layers`]. A finding counts unless HEAD's blob held every
/// line it spans, consecutive and in order. A line of a file still escaped
/// after the last layer counts as a finding of [`ESCAPE_DEPTH`] unless
/// HEAD's blob holds that line. A finding in `names` refuses at once, naming only its rule; one
/// in a task's paths is returned by the task's index; and one gitleaks
/// puts on a line Board did not send refuses as unscanned.
pub(in crate::put) fn scan(
    gitleaks: &Gitleaks,
    files: &[Scanning<'_>],
    names: &str,
    tasks: &[String],
) -> Result<Found, PutError> {
    let mut input = Input::default();
    // Each line of a file still escaped after the last layer that HEAD's
    // blob does not hold: the file's index and the line, from 1.
    let mut unsettled: Vec<(usize, u64)> = Vec::new();
    for (at, file) in files.iter().enumerate() {
        let lines = input.add_file(at, file);
        unsettled.extend(lines.into_iter().map(|line| (at, line)));
    }
    input.add(Holds::Names, names, None);
    for (at, paths) in tasks.iter().enumerate() {
        input.add(Holds::Task(at), paths, None);
    }
    if input.parts.is_empty() {
        return Ok(Found::default());
    }
    let reported = (gitleaks.stdin(&input.bytes)).map_err(|why| PutError::Unscanned {
        why: why.describe(),
    })?;
    // Each finding that counts: its file, rule, and first and last lines.
    let mut counted: Vec<(usize, String, u64, u64)> = Vec::new();
    // The lines of each finding in a file, counted or held, whose keys a
    // pointer shows as `*`.
    let mut reported_spans: Vec<(usize, u64, u64)> = Vec::new();
    let mut typed = Vec::new();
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
        let at = match part.holds {
            Holds::File(at) => at,
            Holds::Names => return Err(PutError::NamedCredential { rule: finding.rule }),
            Holds::Task(at) => {
                typed.push(at);
                continue;
            }
        };
        // The file's decoded copy can report what the file itself does.
        let counting = (at, finding.rule, line, last);
        if !counted.contains(&counting) {
            counted.push(counting);
        }
    }
    for (at, line) in unsettled {
        counted.push((at, ESCAPE_DEPTH.to_owned(), line, line));
    }
    // Each file's pointers, made once, by the file's index.
    let mut pointers: HashMap<usize, Option<Vec<String>>> = HashMap::new();
    let found = (counted.iter())
        .map(|(at, rule, line, _)| {
            let file = &files[*at];
            // A key on any line a finding in this file spans, counted or
            // held, shows as `*`, and so does a key that holds a backslash
            // on a line still escaped after the last layer, so a pointer
            // never copies a key HEAD held or one no scan read decoded.
            let spanned = |number: u64, key: &str| {
                (key.contains('\\') && input.unsettled.contains(&(*at, number)))
                    || (reported_spans.iter()).any(|(other, first, last)| {
                        other == at && (*first..=*last).contains(&number)
                    })
            };
            let pointers = pointers.entry(*at).or_insert_with(|| {
                (board_model::is_json_file(file.file))
                    .then(|| parse_json(file.bytes).ok())
                    .flatten()
                    .map(|value| line_pointers(&value, &spanned))
            });
            let pointer = (pointers.as_ref()).and_then(|pointers| {
                let at = usize::try_from(*line).ok()?.checked_sub(1)?;
                pointers.get(at).cloned()
            });
            let credential = Credential {
                path: file.path.clone(),
                file: file.file.to_owned(),
                rule: rule.clone(),
                line: *line,
                pointer,
            };
            (*at, credential)
        })
        .collect();
    let found = Ok((found, typed));
    super::seam::scanned(gitleaks, files, names, tasks, &found);
    found
}

/// Refuses with the first finding [`scan`] makes in `files` and `names`.
fn refuse_first(gitleaks: &Gitleaks, files: &[Scanning<'_>], names: &str) -> Result<(), PutError> {
    match scan(gitleaks, files, names, &[])?.0.into_iter().next() {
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
        message: &str,
    ) -> Result<Scan, PutError> {
        let Some(credentials) = &self.credentials else {
            return Ok(Scan::default());
        };
        let _timed = self.timed("put.credentials");
        let repository = self.repository();
        let mut files = Vec::with_capacity(prepared.len());
        let mut names = String::new();
        let mut tasks = Vec::new();
        for (at, item) in prepared.iter().enumerate() {
            let old = repository
                .head_bytes(&item.target.path)
                .map_err(|error| PutError::Write(error.into()))?;
            if old.is_none() {
                let paths = format!("{}\n{}\n", item.path, item.target.path);
                if item.filed.is_some() {
                    tasks.push((at, paths));
                } else {
                    names.push_str(&paths);
                }
            }
            files.push(Scanning {
                path: &item.path,
                file: &item.target.path,
                bytes: &item.canonical,
                old,
            });
        }
        names.push_str(message);
        let paths: Vec<String> = (tasks.iter()).map(|(_, paths)| paths.clone()).collect();
        let (mut found, held) = scan(&credentials.gitleaks, &files, &names, &paths)?;
        // A record whose task's path would hold a credential is refused as
        // its warning would be under `--strict`, as Board 0.2.0 refused it
        // before any scan, so that refusal stands in place of a finding in
        // the record; its task, which is not written, is not refused for
        // its text.
        let mut typed: Vec<(usize, Warning)> = Vec::new();
        for task in held {
            let (unwritten, _) = tasks[task];
            found.retain(|(at, _)| *at != unwritten);
            let path = &prepared[unwritten].path;
            for (at, item) in prepared.iter().enumerate() {
                let warned = (item.warnings.iter()).find(|warning| warning.filed_in(path));
                if let Some(warning) = warned
                    && !typed.iter().any(|(other, _)| *other == at)
                {
                    typed.push((at, warning.clone()));
                }
            }
        }
        found.retain(|(at, _)| !typed.iter().any(|(other, _)| other == at));
        Ok(Scan { found, typed })
    }

    /// Refuses `bytes`, a `put --file` at `path` that goes to the board's
    /// store as an attachment, when gitleaks finds a credential in them,
    /// so no credential reaches the store. The attachment record the put then writes is scanned as any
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

    /// Refuses the write when `scan` found a credential, naming each
    /// prepared file that holds one. No flag admits a finding.
    pub(crate) fn refuse_found(scan: Scan) -> Result<(), Failure> {
        if scan.found.is_empty() && scan.typed.is_empty() {
            return Ok(());
        }
        let mut refused: Vec<(usize, PutError)> = (scan.found.into_iter())
            .map(|(at, found)| (at, PutError::Credential(Box::new(found))))
            .chain(
                (scan.typed.into_iter())
                    .map(|(at, warning)| (at, PutError::Strict(Box::new(warning)))),
            )
            .collect();
        refused.sort_by_key(|(at, _)| *at);
        Err(Failure::Lines(refused))
    }

    /// Scans this board's writes for credentials with `credentials`, and
    /// the writes this board makes through a mount with the same scan.
    pub fn scan_with(&mut self, credentials: Credentials) {
        self.asker.credentials = Some(credentials.clone());
        self.credentials = Some(credentials);
    }

    /// Scans this board's writes as `other` scans its own, as a board a
    /// plugin's host opens elsewhere does.
    pub(crate) fn scan_like(&mut self, other: &Self) {
        if let Some(credentials) = &other.credentials {
            self.scan_with(credentials.clone());
        }
    }
}
