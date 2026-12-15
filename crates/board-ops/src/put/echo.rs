//! What a put refusal shows: [`PutError::refusal`], the hints that a
//! credential refusal needs in place of its code's, and
//! [`Board::echoless`], which shows each span gitleaks finds a credential
//! in as `*` (docs/architecture/writes/credentials/scan.md).

use board_model::{Code, Fields, Refusal};

use super::refused::said_lines;
use super::{PutError, credential, remove};
use crate::board::Board;
use crate::gitleaks::Unscanned;

/// What to do about a batch, or a plugin's write, whose every refused line
/// holds a credential.
const CREDENTIAL_LINES: &str = "remove the credential from what each listed line writes, such as a record's value or the title or text a command made it from, and run the command or send the batch again; nothing was written";

/// A refusal as it is shown once each span gitleaks finds a credential in
/// is `*`: its code, message, hint and fields.
#[derive(Debug)]
pub struct Redacted {
    pub code: Code,
    pub message: String,
    pub hint: Option<String>,
    pub fields: Fields,
    /// The refusal as text prints it when it runs over several lines.
    pub lines: Option<Box<board_model::Lines>>,
}

impl PutError {
    /// The refusal as text prints it when it runs over several lines, as
    /// [`board_model::Refusal::lines`] holds it: the record's first line with its path,
    /// then each line after it.
    pub(crate) fn lines(&self) -> Option<(String, Vec<String>)> {
        let (subject, refused) = match self {
            Self::Record { path, refused } => (format!("the record for {path}"), refused),
            Self::Unplaced { refused } => ("the record".to_owned(), refused),
            _ => return None,
        };
        let (first, rest) = said_lines(refused)?;
        Some((format!("{subject} {first}"), rest))
    }

    /// The schema's refusal of the record this refuses, if any.
    pub(crate) fn record_error_mut(&mut self) -> Option<&mut board_validate::RecordError> {
        match self {
            Self::Record { refused, .. } | Self::Unplaced { refused } => refused.record_error_mut(),
            _ => None,
        }
    }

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
                let mut refusal = Refusal::new(shown.code, &shown.message, &shown.fields);
                refusal.lines.clone_from(&shown.lines);
                match &shown.hint {
                    Some(hint) => refusal.with_hint(hint.clone()),
                    None => refusal,
                }
            }
            Self::Batch { refusals, .. }
                if (refusals.iter()).all(|line| line.code == Code::PutCredential) =>
            {
                Refusal::new(self.code(), self, &self.fields()).with_hint(CREDENTIAL_LINES)
            }
            _ => {
                let refusal = Refusal::new(self.code(), self, &self.fields());
                match self.lines() {
                    Some((first, rest)) => refusal.with_lines(first, rest),
                    None => refusal,
                }
            }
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
            mut error @ (PutError::Record { .. }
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
                // A schema's faults are shown first, as the record holds
                // them, before any escape is written into the message.
                if let Some(record) = error.record_error_mut() {
                    self.shown_faults([record]);
                }
                let (mut echoed, mut fields) = (error.echoed(), error.fields());
                let mut display = error.to_string();
                let mut lines = echoed.lines.clone();
                let redacted = self.try_redacting(&mut |each| {
                    each(&mut display);
                    credential::refusal_texts(&mut echoed, each);
                    credential::field_texts(&mut fields, each);
                    if let Some(lines) = &mut lines {
                        lines.each(each);
                    }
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
                    lines,
                }))
            }
            error => error,
        }
    }

    /// Shows as `*` each span of the faults of `errors` that gitleaks finds
    /// a credential in, with one gitleaks process, reading each fault's
    /// pointer and sentence as the record holds them, before anything
    /// escapes them for printing. An escape, such as `\0` for a NUL in a
    /// property name, could otherwise join a credential to the character
    /// before it, where a rule that needs a word boundary misses it. When
    /// gitleaks cannot finish the scan, each text shows as `*`.
    pub(crate) fn shown_faults<'e>(
        &self,
        errors: impl IntoIterator<Item = &'e mut board_validate::RecordError>,
    ) {
        let mut errors: Vec<&mut board_validate::RecordError> = errors.into_iter().collect();
        if errors.is_empty() {
            return;
        }
        self.redacting(&mut |each| {
            for error in &mut errors {
                error.texts(each);
            }
        });
    }
}

/// The refusal a put gets in place of one it raised before any write, when
/// the scan of what that refusal quotes could not finish.
fn unscanned(why: &Unscanned) -> PutError {
    PutError::Unscanned {
        why: why.describe(),
    }
}
