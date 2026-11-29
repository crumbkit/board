//! What a put refusal shows: [`PutError::refusal`], with each word, key or
//! path segment the credential prefilter passes shown as `*`
//! (docs/architecture/writes/credentials/scan.md), and the hints that a
//! credential refusal needs in place of its code's.

use board_model::{Code, Fields, Refusal};

use super::{PutError, credential, remove};

/// What to do about a batch, or a plugin's write, whose every refused line
/// holds a credential, which neither may store with `--allow-credential`.
const CREDENTIAL_LINES: &str = "remove the credential from what each listed line writes, such as a record's value or the title or text a command made it from, and run the command or send the batch again; a batch and a plugin's write take no --allow-credential, and nothing was written";

/// A refusal as it is shown once each word, key or path segment the
/// credential prefilter passes is `*`: its code, message, hint and fields.
#[derive(Debug)]
pub struct Redacted {
    pub code: Code,
    pub message: String,
    pub hint: Option<String>,
    pub fields: Fields,
}

impl PutError {
    /// The refusal, with each word, key or path segment the credential
    /// prefilter passes shown as `*`, so no refusal echoes a credential.
    pub fn refusal(&self) -> Refusal {
        credential::shown_refusal(self.echoed())
    }

    /// The refusal as the error states it.
    fn echoed(&self) -> Refusal {
        match self {
            Self::Effect(error) => error.refusal(),
            Self::Refs(error) => remove::unsearched(error),
            // A finding in a path or the commit message cannot be allowed.
            Self::NamedCredential { .. } => Refusal::new(self.code(), self, &self.fields())
                .with_hint(
                    "remove the credential from the path, the commit message (such as rm's -m) or --bulk's reason, and run the command again; --allow-credential cannot admit a credential in a path or the commit message",
                ),
            Self::Redacted(shown) => {
                let refusal = Refusal::new(shown.code, &shown.message, &shown.fields);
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
            _ => Refusal::new(self.code(), self, &self.fields()),
        }
    }

    /// This error, or when its message, hint or fields hold text the
    /// credential prefilter passes, the same refusal with that text shown
    /// as `*`. Only the errors that quote a record's content or a caller's
    /// input change: a batch keeps its variant, with each line's refusal
    /// shown so, and the rest, which name only paths and which callers
    /// match on, keep theirs, since [`PutError::refusal`] shows them so.
    #[must_use]
    pub fn echoless(self) -> Self {
        match self {
            Self::Batch { code, refusals } => Self::Batch {
                code,
                refusals: refusals.iter().map(credential::shown_lined).collect(),
            },
            error @ (Self::Record { .. }
            | Self::Unplaced { .. }
            | Self::Line { .. }
            | Self::Type(_)
            | Self::Path(_)
            | Self::BulkReason { .. }
            | Self::VarUnused { .. }
            | Self::FolderUnfilled { .. }
            | Self::NotAFolder { .. }
            | Self::NoFolder { .. }
            | Self::TooDeep { .. }
            | Self::NameTaken { .. }) => {
                let (echoed, fields) = (error.echoed(), error.fields());
                let shown = credential::shown_refusal(echoed.clone());
                let shown_fields = credential::shown_fields(&fields);
                let display = error.to_string();
                let same = shown.message == echoed.message
                    && shown.hint == echoed.hint
                    && shown_fields == fields
                    && credential::shown_text(&display) == display;
                if same {
                    return error;
                }
                let shown_message = credential::shown_text(&display).into_owned();
                Self::Redacted(Box::new(Redacted {
                    code: error.code(),
                    message: if echoed.message == display {
                        shown_message
                    } else {
                        shown.message
                    },
                    hint: shown.hint,
                    fields: shown_fields,
                }))
            }
            error => error,
        }
    }
}
