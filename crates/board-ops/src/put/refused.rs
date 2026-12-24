//! Why `board put` refuses a record, and how its message says so.

use board_model::command::plain;
use board_model::{Code, Fields, FrontmatterError, JsonError, LogicalPath, Refusal};

use super::PutError;
use crate::verdict::Fault;

/// Why a record is refused, with what failed when Board knows more than the
/// code says.
#[derive(Debug, thiserror::Error)]
pub enum Refused {
    #[error(transparent)]
    Json(#[from] JsonError),
    #[error(transparent)]
    Frontmatter(#[from] FrontmatterError),
    #[error(transparent)]
    Fault(#[from] Fault),
    #[error("it is empty")]
    Empty,
    #[error("it is not a json object")]
    NotAnObject,
    #[error("it has no $type")]
    NoType,
    /// An object with a `$type` that `put --as-is` was asked to store
    /// unchecked: a record, which Board checks.
    #[error("it has a $type, so it is a record, which --as-is would store unchecked")]
    Typed,
    /// A record still refused after a command-line put dropped the fields
    /// its type does not name, or kept one.
    #[error("{}", noted(refused, notes))]
    AfterDrops {
        refused: Box<Self>,
        /// What the put dropped or kept, each a clause after "; ".
        notes: Vec<String>,
    },
}

impl Refused {
    pub fn code(&self) -> Code {
        match self {
            Self::Json(error) => error.code(),
            Self::Frontmatter(error) => error.code(),
            Self::Fault(fault) => fault.code(),
            Self::AfterDrops { refused, .. } => refused.code(),
            Self::Empty => Code::JsonParse,
            Self::NotAnObject | Self::NoType => Code::PutInvalid,
            Self::Typed => Code::PutUnchecked,
        }
    }

    /// The type and schema file of a record with no usable schema, or the
    /// pointer a schema refused.
    pub fn fields(&self) -> Fields {
        match self {
            Self::Fault(fault) => fault.fields(),
            Self::AfterDrops { refused, .. } => refused.fields(),
            Self::Json(_)
            | Self::Frontmatter(_)
            | Self::Empty
            | Self::NotAnObject
            | Self::NoType
            | Self::Typed => Fields::default(),
        }
    }
}

/// What a refused record is, after "the record" or its path.
pub(super) fn said(refused: &Refused) -> String {
    match refused {
        Refused::Fault(Fault::Code(_)) => "is refused".to_owned(),
        Refused::Fault(Fault::Record(error)) => error.to_string(),
        Refused::AfterDrops { refused, notes } => match &**refused {
            Refused::Fault(Fault::Record(error)) => error.said_with(notes),
            refused => said(refused) + &lost(notes),
        },
        _ => format!("is refused: {refused}"),
    }
}

/// What a refused record is, after "the record" or its path, as a first
/// line and the lines text prints after it, when it runs over several: a
/// schema's refusal of several faults, then each note of what the put
/// dropped or kept on a line of its own, before the smallest input.
fn said_lines(refused: &Refused) -> Option<(String, Vec<String>)> {
    match refused {
        Refused::Fault(Fault::Record(error)) => {
            let (first, rest) = error.lines();
            (!rest.is_empty()).then_some((first, rest))
        }
        // A single fault with no other line keeps its notes on its line.
        Refused::AfterDrops { refused, notes } => {
            let Refused::Fault(Fault::Record(error)) = &**refused else {
                return None;
            };
            let (first, rest) = error.lines_with(notes);
            (rest.len() > notes.len()).then_some((first, rest))
        }
        _ => None,
    }
}

impl PutError {
    /// [`PutError::refusal`], printed in text over several lines when it
    /// refuses a record whose schema faults it lists: the record's first
    /// line with its path, then each fault on a line of its own.
    pub fn listed_refusal(&self) -> Refusal {
        let refusal = self.refusal();
        let (subject, refused) = match self {
            Self::Record { path, refused } => (format!("the record for {path}"), refused),
            Self::Unplaced { refused } => ("the record".to_owned(), refused),
            _ => return refusal,
        };
        match said_lines(refused) {
            Some((first, rest)) => refusal.with_lines(format!("{subject} {first}"), rest),
            None => refusal,
        }
    }
}

/// What is wrong with a record Board writes with a warning, after "the
/// record" or its path, on one line, with no word that says the record
/// was refused: the fault as [`said`] states it, or of several faults the
/// first, how many more there are, and how to list them: by running
/// `listing`, the command [`listing`] gives, or else in words.
pub(super) fn stated(refused: &Refused, listing: Option<&str>) -> String {
    match refused {
        Refused::Fault(Fault::Record(error)) => {
            let (first, more) = error.first();
            format!(" {first}{}", counted(more, listing))
        }
        Refused::Fault(Fault::Code(Code::RecordBadType)) => {
            ": its $type is not of the form <namespace>/<kind>/v<n>".to_owned()
        }
        Refused::Fault(Fault::Code(code)) => format!(": it fails `{code}`"),
        Refused::AfterDrops { refused, notes } => stated(refused, listing) + &lost(notes),
        _ => format!(": {refused}"),
    }
}

/// How many schema faults a warned record has in all, which its warning
/// counts: one for a fault that is not a schema's.
pub(super) fn faults(refused: &Refused) -> usize {
    match refused {
        Refused::Fault(Fault::Record(error)) => error.first().1 + 1,
        Refused::AfterDrops { refused, .. } => faults(refused),
        _ => 1,
    }
}

/// What a warning says after the fault it states when the record has
/// `more` faults, and how to list them, as the owner's text gives it: by
/// running `listing`, or in words when there is no command; empty when it
/// has none.
fn counted(more: usize, listing: Option<&str>) -> String {
    let faults = match more {
        0 => return String::new(),
        1 => "1 more fault".to_owned(),
        _ => format!("{more} more faults"),
    };
    match listing {
        Some(listing) => format!(" ({faults}; to list up to 8 in total, run \"{listing}\")"),
        None => format!(
            " ({faults}; to list up to 8 in total, pass what \"board get\" prints for the record to \"board put\" at the same path with --strict --json)"
        ),
    }
}

/// The command that lists up to 8 faults of the stored record at `path`
/// and writes nothing while the record has one, when the path is
/// [`plain`], which every shell reads as written; `None` otherwise.
pub(super) fn listing(path: &LogicalPath) -> Option<String> {
    let path = path.as_str();
    plain(path).then(|| format!("board get {path} | board put {path} --strict --json"))
}

/// `refused` with what the put lost or kept before its check, each note
/// after "; ", and after a schema's faults before its smallest input.
fn noted(refused: &Refused, notes: &[String]) -> String {
    match refused {
        Refused::Fault(Fault::Record(error)) => error.said_with(notes),
        refused => refused.to_string() + &lost(notes),
    }
}

/// What a refused record lost or kept before its check, each note after
/// "; ".
fn lost(notes: &[String]) -> String {
    notes
        .iter()
        .fold(String::new(), |lost, note| lost + "; " + note)
}

impl PutError {
    /// What a warning in place of this refusal says: the fault, with no
    /// word that says the record was refused or cannot be written, and of
    /// several schema faults how to list them, by running `listing` or in
    /// words.
    fn warning_text(&self, listing: Option<&str>) -> String {
        match self {
            Self::Record { path, refused } => {
                format!("the record for {path}{}", stated(refused, listing))
            }
            Self::Nul { path, offset } => format!("{path} holds NUL at byte offset {offset}"),
            Self::Unchecked { path, json, .. } => {
                let unparsed = if *json {
                    ""
                } else {
                    ", which are not JSON, so `board check` reports it degraded until a put replaces it or `board rm` removes it"
                };
                format!(
                    "{path} was stored unchecked: Board did not parse or check its bytes{unparsed}"
                )
            }
            _ => self.to_string(),
        }
    }
}

/// What a warning's message, or its task's entry, says of one refusal:
/// with the command that lists the record's faults and with the same
/// advice in words, and the record's path and the command, when it gives
/// one.
pub(super) struct Said {
    pub(super) with: String,
    pub(super) without: String,
    pub(super) given: Option<[String; 2]>,
    /// How many schema faults the record has; one for any other fault.
    pub(super) faults: usize,
}

impl Said {
    /// What `error` says, with a command that names the record by the
    /// path `read` gives for it, or else by the path `error` names it by.
    pub(super) fn of(error: &PutError, read: impl Fn(&LogicalPath) -> Option<LogicalPath>) -> Self {
        let (given, faults) = match error {
            PutError::Record { path, refused } => {
                let path = read(path).unwrap_or_else(|| path.clone());
                let given = listing(&path).map(|listing| [path.to_string(), listing]);
                (given.filter(|_| faults(refused) > 1), faults(refused))
            }
            _ => (None, 1),
        };
        let listing = given.as_ref().map(|[_, listing]| listing.as_str());
        Self {
            with: error.warning_text(listing),
            without: error.warning_text(None),
            given,
            faults,
        }
    }

    /// Whether `shown`, [`Said::with`] as the mask shows it, lacks a
    /// character of the command or of the record's path in it, so that
    /// the command could name another record or end early.
    pub(super) fn hidden(&self, shown: &str) -> bool {
        let Some(given) = &self.given else {
            return false;
        };
        let count = |text: &str, part: &str| text.matches(part).count();
        (given.iter()).any(|part| count(&self.with, part) != count(shown, part))
    }
}
