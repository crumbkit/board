//! Credential scan configuration (`Credentials`, `Board::scan_with`) shared
//! by `board sync` (the push boundary) and `board put --file` attachment
//! store uploads (docs/architecture/writes/credentials/scan.md).

use board_model::{Fields, LogicalPath};

use super::PutError;
use crate::board::Board;
use crate::gitleaks::{DECODE_LIMIT, Gitleaks};

pub(in crate::put) mod input;
mod layers;
pub(crate) use input::held_span;
use input::{Holds, Input};

/// The rule a finding names when a line is still escaped after
/// [`crate::gitleaks::DECODE_LIMIT`] decodes, so no scan read it decoded.
pub(crate) const ESCAPE_DEPTH: &str = "board-escape-depth";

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

/// One attachment being scanned before upload to a store.
pub(in crate::put) struct Scanning<'a> {
    pub(in crate::put) bytes: &'a [u8],
}

/// Scans `bytes` and `path` of an attachment before uploading to the store.
fn scan_attachment(
    gitleaks: &Gitleaks,
    path: &LogicalPath,
    file: &str,
    bytes: &[u8],
) -> Result<(), PutError> {
    let mut input = Input::default();
    let file_unsettled = input.add_file(&Scanning { bytes });
    let path_unsettled = input.add_layered(Holds::Names, path.as_str());
    let payload = if input.bytes.is_empty() {
        b"\n".as_slice()
    } else {
        &input.bytes
    };
    let reported = (gitleaks.stdin(payload)).map_err(|why| PutError::Unscanned {
        why: why.describe(),
    })?;
    let mut content_finding: Option<(String, u64)> = None;
    for finding in reported {
        let Some(part) = (!input.bytes.is_empty())
            .then(|| input.part(finding.line))
            .flatten()
        else {
            return Err(PutError::Unscanned {
                why: format!(
                    "gitleaks reported a finding on line {}, which is past what Board gave it",
                    finding.line
                ),
            });
        };
        let line = finding.line - part.start + 1;
        match part.holds {
            Holds::Names => {
                return Err(PutError::Credential(Box::new(Credential {
                    path: LogicalPath::root(),
                    file: String::new(),
                    rule: finding.rule,
                    line: 0,
                })));
            }
            Holds::File => {
                if content_finding.is_none() {
                    content_finding = Some((finding.rule, line));
                }
            }
        }
    }
    if !path_unsettled.is_empty() {
        return Err(PutError::Credential(Box::new(Credential {
            path: LogicalPath::root(),
            file: String::new(),
            rule: ESCAPE_DEPTH.to_owned(),
            line: 0,
        })));
    }
    let found = content_finding.or_else(|| {
        file_unsettled
            .into_iter()
            .next()
            .map(|line| (ESCAPE_DEPTH.to_owned(), line))
    });
    if let Some((rule, line)) = found {
        return Err(PutError::Credential(Box::new(Credential {
            path: path.clone(),
            file: file.to_owned(),
            rule,
            line,
        })));
    }
    Ok(())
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
