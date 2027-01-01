//! Credential scan configuration (`Credentials`, `Board::scan_with`) shared
//! by `board sync` (the push boundary) and `board put --file` attachment
//! store uploads (docs/architecture/writes/credentials/scan.md).

use board_model::{Fields, LogicalPath};

use super::PutError;
use crate::board::Board;
use crate::gitleaks::{DECODE_LIMIT, Gitleaks, ScanInput};

pub(crate) use crate::gitleaks::ESCAPE_DEPTH;

/// What one part of gitleaks's input holds: the attachment's bytes or its path.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::put) enum Holds {
    File,
    Names,
}

/// What to do about an attachment line still escaped after the last decode.
pub(crate) const ESCAPE_DEPTH_HINT: &str = "write the file with fewer layers of escaping or shorten the run of backslashes on the line the message names; nothing was uploaded";

/// What a [`PutError::Credential`] says for a refused attachment upload.
pub(super) fn message(found: &Credential) -> String {
    if found.line == 0 {
        if found.rule == ESCAPE_DEPTH {
            format!(
                "the attachment's path holds text that is still escaped after Board decodes its escapes {DECODE_LIMIT} times, so nothing was uploaded"
            )
        } else {
            format!(
                "the attachment's path holds a credential that gitleaks's {} rule finds, so nothing was uploaded",
                found.rule
            )
        }
    } else if found.rule == ESCAPE_DEPTH {
        format!(
            "{} holds text on line {} that is still escaped after Board decodes its escapes {DECODE_LIMIT} times, so nothing was uploaded",
            found.path, found.line
        )
    } else {
        format!(
            "{} holds a credential that gitleaks's {} rule finds, on line {}, so nothing was uploaded",
            found.path, found.rule, found.line
        )
    }
}

/// The fields of a [`PutError::Credential`].
pub(super) fn fields(found: &Credential) -> Fields {
    if found.line == 0 {
        Fields {
            rule: Some(found.rule.clone()),
            ..Fields::default()
        }
    } else {
        Fields {
            rule: Some(found.rule.clone()),
            ..Fields::at(&found.path)
        }
    }
}

/// What a credential scan needs: gitleaks. Every finding refuses the push
/// or upload; nothing admits one.
#[derive(Clone, Debug)]
pub struct Credentials {
    pub gitleaks: Gitleaks,
}

/// A finding in an attachment upload. It holds no part of the secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credential {
    /// Where the attachment is, by logical path.
    pub path: LogicalPath,
    /// The `/`-separated path in its repository's working tree.
    pub file: String,
    /// The gitleaks rule, such as `github-pat`, or `board-escape-depth`.
    pub rule: String,
    /// From 1 in the uploaded bytes, or 0 when the finding is in the path.
    pub line: u64,
}

/// Scans `bytes` and `path` of an attachment before uploading to the store.
fn scan_attachment(
    gitleaks: &Gitleaks,
    path: &LogicalPath,
    file: &str,
    bytes: &[u8],
) -> Result<(), PutError> {
    let mut input = ScanInput::default();
    let text = String::from_utf8_lossy(bytes).replace('\0', " ");
    input.add_layered(Holds::File, &text, &[]);
    input.add_layered(Holds::Names, path.as_str(), &[]);
    let findings = input
        .scan(gitleaks)
        .map_err(|why| PutError::Unscanned { why })?;
    let Some(chosen) = findings
        .iter()
        .find(|finding| finding.holds == Holds::Names)
        .or_else(|| findings.first())
    else {
        return Ok(());
    };
    let found = match chosen.holds {
        Holds::Names => Credential {
            path: LogicalPath::root(),
            file: String::new(),
            rule: chosen.rule.clone(),
            line: 0,
        },
        Holds::File => Credential {
            path: path.clone(),
            file: file.to_owned(),
            rule: chosen.rule.clone(),
            line: chosen.line,
        },
    };
    Err(PutError::Credential(Box::new(found)))
}

impl Board {
    /// Refuses `bytes`, a `put --file` at `path` that goes to the board's
    /// store as an attachment, when gitleaks finds a credential in them,
    /// so no credential reaches the store.
    pub(crate) fn refuse_attached_credential(
        &self,
        path: &LogicalPath,
        bytes: &[u8],
    ) -> Result<(), PutError> {
        let Some(credentials) = &self.credentials else {
            return Ok(());
        };
        let file = path.as_str().trim_start_matches('/').to_owned();
        scan_attachment(&credentials.gitleaks, path, &file, bytes)
    }

    /// Scans this board's `board sync` pushes and remote attachment store
    /// uploads for credentials with `credentials`.
    pub fn scan_with(&mut self, credentials: Credentials) {
        self.credentials = Some(credentials);
    }
}
