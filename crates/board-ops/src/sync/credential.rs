//! Pre-push credential scan for `board sync`
//! (docs/architecture/writes/credentials/scan.md): walks every outgoing
//! commit in `fetched..new` (or `..new` on first push) directly via `gix`
//! and scans all commit messages, added/modified file paths, and file blobs
//! (including layered escape decoding) through `Gitleaks::stdin` before
//! `git push` runs. Fails closed on any finding or scanner failure and
//! never echoes a secret, commit message, or flagged path.

use std::collections::HashSet;

use board_model::{Fields, LogicalPath, MAX_RECORD_BYTES, ObjectId};
use board_tree::{OutgoingBlob, OutgoingCommit, Pushing};

use super::SyncError;
use crate::board::Board;
use crate::gitleaks::{DECODE_LIMIT, LEAD, Layers, decoded_layers, decoded_strings};
use crate::put::credential::{ESCAPE_DEPTH, held_span};

/// A credential finding in an outgoing commit that stopped `board sync`
/// before pushing. It holds no part of the secret, commit message, or any
/// flagged file path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncCredential {
    pub commit: ObjectId,
    /// The gitleaks rule id, or `board-escape-depth`.
    pub rule: String,
    pub location: CredentialLocation,
}

/// Where in an outgoing commit a credential was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CredentialLocation {
    /// An added or modified file (whose path itself passed the scan).
    File { path: String, line: u64 },
    /// The commit's message (never echoed).
    Message { line: u64 },
    /// A file path in the commit (never echoed).
    Path,
}

/// What to do when an outgoing commit has a line still escaped past
/// [`DECODE_LIMIT`].
pub(super) const SYNC_ESCAPE_DEPTH_HINT: &str = "rewrite the outgoing commit with fewer layers of escaping (for example by decoding a doubly-escaped JSON string or shortening a long run of backslashes), then run `board sync` again; nothing was pushed";

/// The short commit SHA shown in refusal messages.
fn short(commit: ObjectId) -> String {
    let hex = commit.to_string();
    hex[..hex.len().min(12)].to_owned()
}

/// What a [`SyncError::Credential`] says, naming commit short SHA, rule,
/// and location without ever echoing a secret, commit message, or flagged path.
pub(super) fn message(found: &SyncCredential) -> String {
    let commit = short(found.commit);
    if found.rule == ESCAPE_DEPTH {
        match &found.location {
            CredentialLocation::File { path, line } => format!(
                "commit {commit} holds text in {path} on line {line} that is still escaped after Board decodes its escapes {DECODE_LIMIT} times, so nothing was pushed"
            ),
            CredentialLocation::Message { line } => format!(
                "commit {commit}'s message holds text on line {line} that is still escaped after Board decodes its escapes {DECODE_LIMIT} times, so nothing was pushed"
            ),
            CredentialLocation::Path => format!(
                "commit {commit} has a file path that is still escaped after Board decodes its escapes {DECODE_LIMIT} times, so nothing was pushed"
            ),
        }
    } else {
        match &found.location {
            CredentialLocation::File { path, line } => format!(
                "commit {commit} adds a credential in {path} on line {line} that gitleaks's {} rule finds, so nothing was pushed",
                found.rule
            ),
            CredentialLocation::Message { line } => format!(
                "commit {commit}'s message holds a credential on line {line} that gitleaks's {} rule finds, so nothing was pushed",
                found.rule
            ),
            CredentialLocation::Path => format!(
                "commit {commit} has a file path that holds a credential that gitleaks's {} rule finds, so nothing was pushed",
                found.rule
            ),
        }
    }
}

/// Structured fields for a [`SyncError::Credential`].
pub(super) fn fields(found: &SyncCredential) -> Fields {
    let mut fields = Fields {
        rule: Some(found.rule.clone()),
        ..Fields::default()
    };
    if let CredentialLocation::File { path, .. } = &found.location
        && let Ok(logical) = LogicalPath::of_physical(path)
    {
        fields.path = Some(logical);
    }
    fields
}

/// What one part of the combined `gitleaks stdin` input represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Holds {
    Path { commit: usize },
    Message { commit: usize },
    File { commit: usize, file: usize },
}

/// One scanned text part, its starting line (from 1), its lines, and the
/// lines of each parent blob at the same path.
pub(super) struct Part {
    pub(super) holds: Holds,
    pub(super) start: u64,
    new: Vec<String>,
    olds: Vec<Vec<String>>,
}

impl Part {
    /// Whether any parent blob held lines `first..=last` (from 1)
    /// consecutively and in the same order.
    pub(super) fn held(&self, first: u64, last: u64) -> bool {
        let (Ok(first), Ok(last)) = (usize::try_from(first), usize::try_from(last)) else {
            return false;
        };
        let Some(span) = self.new.get(first.saturating_sub(1)..last) else {
            return false;
        };
        self.olds.iter().any(|old| held_span(old, span))
    }
}

/// Combined input for a single `gitleaks stdin` run across all outgoing commits.
#[derive(Default)]
pub(super) struct ScanInput {
    pub(super) bytes: Vec<u8>,
    parts: Vec<Part>,
    next: u64,
    unsettled: Vec<(Holds, u64)>,
}

impl ScanInput {
    pub(super) fn add(&mut self, holds: Holds, text: &str, olds: &[String]) {
        if text.is_empty() || olds.iter().any(|old| old.lines().eq(text.lines())) {
            return;
        }
        if !self.bytes.is_empty() {
            self.bytes.extend_from_slice(LEAD.as_bytes());
            self.next = self.next.max(1) + 1;
        }
        let new: Vec<String> = text.lines().map(str::to_owned).collect();
        let lines = u64::try_from(new.len()).unwrap_or(u64::MAX);
        self.bytes.extend_from_slice(text.as_bytes());
        if !text.ends_with('\n') {
            self.bytes.push(b'\n');
        }
        let olds = olds
            .iter()
            .map(|old| old.lines().map(str::to_owned).collect())
            .collect();
        self.parts.push(Part {
            holds,
            start: self.next.max(1),
            new,
            olds,
        });
        self.next = self.next.max(1) + lines.max(1);
    }

    fn add_layered(&mut self, holds: Holds, text: &str, olds: &[String]) {
        self.add(holds, text, olds);
        if let Some((decoded, _)) = decoded_strings(text) {
            let old_decoded: Vec<String> = olds
                .iter()
                .map(|old| decoded_strings(old).map_or_else(|| old.clone(), |(d, _)| d))
                .collect();
            self.add(holds, &decoded, &old_decoded);
        }
        let Some(layers) = decoded_layers(text) else {
            return;
        };
        let old_layers: Vec<Option<Layers>> = olds.iter().map(|old| decoded_layers(old)).collect();
        for (depth, layer) in layers.layers.iter().enumerate() {
            let held: Vec<String> = old_layers
                .iter()
                .map(|old| {
                    old.as_ref()
                        .and_then(|old| old.layers.get(depth))
                        .cloned()
                        .unwrap_or_default()
                })
                .collect();
            self.add(holds, layer, &held);
        }
        let old_lines: Vec<HashSet<&str>> =
            olds.iter().map(|old| old.split('\n').collect()).collect();
        let lines: Vec<&str> = text.split('\n').collect();
        for line in layers.unsettled {
            let raw = lines[line];
            if !old_lines.iter().any(|set| set.contains(raw)) {
                let number = u64::try_from(line + 1).unwrap_or(u64::MAX);
                self.unsettled.push((holds, number));
            }
        }
    }

    pub(super) fn part(&self, line: u64) -> Option<&Part> {
        self.parts.iter().find(|part| {
            let lines = u64::try_from(part.new.len()).unwrap_or(u64::MAX);
            (part.start..part.start.saturating_add(lines.max(1))).contains(&line)
        })
    }
}

/// Scans every outgoing commit in `pushing` with `board`'s configured
/// [`crate::Credentials`] before `git push` runs. Does nothing when
/// `board` has no credentials configured or `pushing` sends 0 commits.
pub(super) fn check_push(board: &Board, pushing: &Pushing) -> Result<(), SyncError> {
    let Some(credentials) = &board.credentials else {
        return Ok(());
    };
    if pushing.fetched == Some(pushing.new) {
        return Ok(());
    }
    let _timed = board.timed("sync.credentials");
    let commits = board.repository().outgoing_commits(pushing)?;
    if commits.is_empty() {
        return Ok(());
    }
    scan_commits(&credentials.gitleaks, &commits)
}

/// Builds the combined `gitleaks stdin` input for all outgoing `commits`,
/// failing closed if any outgoing blob exceeds [`MAX_RECORD_BYTES`].
fn build_input(commits: &[OutgoingCommit]) -> Result<ScanInput, SyncError> {
    let mut input = ScanInput::default();
    for (c_idx, commit) in commits.iter().enumerate() {
        let message = String::from_utf8_lossy(&commit.message).replace('\0', "\n");
        if !message.is_empty() {
            input.add_layered(Holds::Message { commit: c_idx }, &message, &[]);
        }
        for (f_idx, file) in commit.files.iter().enumerate() {
            match &file.blob {
                OutgoingBlob::TooLarge { size } => {
                    return Err(SyncError::Unscanned {
                        why: format!(
                            "a file in commit {} is {size} bytes, over the {MAX_RECORD_BYTES}-byte scan limit",
                            short(commit.commit)
                        ),
                    });
                }
                OutgoingBlob::Read { bytes, old } => {
                    let path = file.path.replace('\0', "\n");
                    if !path.is_empty() {
                        input.add_layered(Holds::Path { commit: c_idx }, &path, &[]);
                    }
                    let text = String::from_utf8_lossy(bytes).replace('\0', " ");
                    let olds: Vec<String> = old
                        .iter()
                        .map(|old| String::from_utf8_lossy(old).replace('\0', " "))
                        .collect();
                    if !text.is_empty() {
                        input.add_layered(
                            Holds::File {
                                commit: c_idx,
                                file: f_idx,
                            },
                            &text,
                            &olds,
                        );
                    }
                }
            }
        }
    }
    Ok(input)
}

/// Runs one `gitleaks stdin` scan across all `commits`, failing closed on
/// any finding, oversized blob, or scanner error.
fn scan_commits(
    gitleaks: &crate::gitleaks::Gitleaks,
    commits: &[OutgoingCommit],
) -> Result<(), SyncError> {
    let input = build_input(commits)?;
    // Always invoke gitleaks whenever >= 1 commit is being pushed so missing
    // or broken gitleaks fails closed even on empty commits.
    let payload = if input.bytes.is_empty() {
        b"\n".as_slice()
    } else {
        &input.bytes
    };
    let reported = gitleaks
        .stdin(payload)
        .map_err(|why| SyncError::Unscanned {
            why: why.describe(),
        })?;
    let mut findings: Vec<(Holds, String, u64)> = Vec::new();
    for finding in reported {
        let Some(part) = (!input.bytes.is_empty())
            .then(|| input.part(finding.line))
            .flatten()
        else {
            return Err(SyncError::Unscanned {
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
        findings.push((part.holds, finding.rule, line));
    }
    for (holds, line) in input.unsettled {
        findings.push((holds, ESCAPE_DEPTH.to_owned(), line));
    }
    if findings.is_empty() {
        return Ok(());
    }
    // Report path findings before message findings before file findings so a
    // file path that itself holds a credential is never echoed in a file finding.
    let chosen = findings
        .iter()
        .find(|(holds, _, _)| matches!(holds, Holds::Path { .. }))
        .or_else(|| {
            findings
                .iter()
                .find(|(holds, _, _)| matches!(holds, Holds::Message { .. }))
        })
        .unwrap_or(&findings[0]);
    let (holds, rule, line) = chosen;
    let found = match *holds {
        Holds::Path { commit } => SyncCredential {
            commit: commits[commit].commit,
            rule: rule.clone(),
            location: CredentialLocation::Path,
        },
        Holds::Message { commit } => SyncCredential {
            commit: commits[commit].commit,
            rule: rule.clone(),
            location: CredentialLocation::Message { line: *line },
        },
        Holds::File { commit, file } => SyncCredential {
            commit: commits[commit].commit,
            rule: rule.clone(),
            location: CredentialLocation::File {
                path: commits[commit].files[file].path.clone(),
                line: *line,
            },
        },
    };
    Err(SyncError::Credential(Box::new(found)))
}
