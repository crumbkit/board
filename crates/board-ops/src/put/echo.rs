//! What a put refusal shows: [`PutError::refusal`], the hints that a
//! credential refusal needs in place of its code's, and
//! [`Board::echoless`], which shows each span gitleaks finds a credential
//! in as `*` (docs/architecture/writes/credentials/scan.md).

use board_model::{Code, Fields, Refusal};

use super::{PutError, credential, remove};
use crate::board::Board;
use crate::gitleaks::Unscanned;

/// What to do about a batch, or a plugin's write, whose every refused line
/// holds a credential.
const CREDENTIAL_LINES: &str = "remove the credential from what each listed line writes, such as a record's value or the title or text a command made it from, and run the command or send the batch again; nothing was written";

/// What to do about a batch, or a plugin's write, whose every refused line
/// is still escaped after Board's last decode.
const ESCAPED_LINES: &str = "write each listed line's value with fewer layers of escaping, such as by decoding a JSON text that was escaped again before it was put, or shorten its run of backslashes, and run the command or send the batch again; nothing was written";

/// What to do about a batch, or a plugin's write, whose refused lines hold
/// a credential or are still escaped after Board's last decode.
const CREDENTIAL_OR_ESCAPED_LINES: &str = "remove the credential from each listed line that holds one, write each line that is still escaped with fewer layers of escaping, and run the command or send the batch again; nothing was written";

/// A refusal as it is shown once each span gitleaks finds a credential in
/// is `*`: its code, message, hint and fields.
#[derive(Debug)]
pub struct Redacted {
    pub code: Code,
    pub message: String,
    pub hint: Option<String>,
    pub fields: Fields,
}

impl PutError {
    /// The refusal. A board's put returns its errors through
    /// `Board::echoless`, and the command line shows every refusal it
    /// prints the same way, so no refusal echoes a credential.
    pub fn refusal(&self) -> Refusal {
        self.echoed()
    }

    /// The refusal as the error states it.
    fn echoed(&self) -> Refusal {
        match self {
            Self::Effect(error) => error.refusal(),
            Self::Refs(error) => remove::unsearched(error),
            // A finding in a path or the commit message names only its rule.
            Self::NamedCredential { .. } => Refusal::new(self.code(), self, &self.fields())
                .with_hint(
                    "remove the credential from the path, the commit message (such as rm's -m) or --bulk's reason, and run the command again",
                ),
            Self::Redacted(shown) => {
                let refusal = Refusal::new(shown.code, &shown.message, &shown.fields);
                match &shown.hint {
                    Some(hint) => refusal.with_hint(hint.clone()),
                    None => refusal,
                }
            }
            // A line still escaped after the last decode may hold no
            // credential, so its hint names none.
            Self::Credential(found) if found.rule == credential::ESCAPE_DEPTH => {
                Refusal::new(self.code(), self, &self.fields())
                    .with_hint(credential::ESCAPE_DEPTH_HINT)
            }
            Self::Batch { refusals, .. }
                if (refusals.iter()).all(|line| line.code == Code::PutCredential) =>
            {
                // By the rule, which the masker leaves as it is, since a
                // line's message may be withheld.
                let deep = |line: &board_model::Lined| {
                    line.fields.rule.as_deref() == Some(credential::ESCAPE_DEPTH)
                };
                let hint = if refusals.iter().all(deep) {
                    ESCAPED_LINES
                } else if refusals.iter().any(deep) {
                    CREDENTIAL_OR_ESCAPED_LINES
                } else {
                    CREDENTIAL_LINES
                };
                Refusal::new(self.code(), self, &self.fields()).with_hint(hint)
            }
            _ => Refusal::new(self.code(), self, &self.fields()),
        }
    }
}

impl Board {
    /// `error`, or when its message, hint or fields hold a span gitleaks
    /// finds a credential in, the same refusal with that span shown as
    /// `*`. Only the errors that quote a record's content or a caller's
    /// input change: a batch keeps its variant, with each line's refusal
    /// shown so, and the rest become [`PutError::Redacted`] only when a
    /// span is cut. One gitleaks process reads every text. When it cannot
    /// finish its scan, nothing proves what the refusal quotes, so it is
    /// refused as unscanned in its place; nothing was written, since
    /// these refusals come before any write.
    pub(crate) fn echoless(&self, error: PutError) -> PutError {
        match error {
            PutError::Batch { code, mut refusals } => {
                let redacted = self.try_redacting(&mut |each| {
                    for lined in &mut refusals {
                        credential::lined_texts(lined, each);
                    }
                });
                match redacted {
                    Ok(_) => PutError::Batch { code, refusals },
                    Err(why) => unscanned(&why),
                }
            }
            error @ (PutError::Record { .. }
            | PutError::Unplaced { .. }
            | PutError::Line { .. }
            | PutError::Type(_)
            | PutError::Path(_)
            | PutError::BulkReason { .. }
            | PutError::VarUnused { .. }
            | PutError::FolderUnfilled { .. }
            | PutError::NotAFolder { .. }
            | PutError::NoFolder { .. }
            | PutError::TooDeep { .. }
            | PutError::NameTaken { .. }
            | PutError::Credential(_)) => {
                let (mut echoed, mut fields) = (error.echoed(), error.fields());
                let mut display = error.to_string();
                let redacted = self.try_redacting(&mut |each| {
                    each(&mut display);
                    credential::refusal_texts(&mut echoed, each);
                    credential::field_texts(&mut fields, each);
                });
                match redacted {
                    Ok(true) => {}
                    Ok(false) => return error,
                    Err(why) => return unscanned(&why),
                }
                let message = if error.echoed().message == error.to_string() {
                    display
                } else {
                    echoed.message
                };
                PutError::Redacted(Box::new(Redacted {
                    code: error.code(),
                    message,
                    hint: echoed.hint,
                    fields,
                }))
            }
            error => error,
        }
    }
}

/// The refusal a put gets in place of one it raised before any write, when
/// the scan of what that refusal quotes could not finish.
fn unscanned(why: &Unscanned) -> PutError {
    PutError::Unscanned {
        why: why.describe(),
    }
}
