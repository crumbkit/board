//! Why `board put` refuses a record, and how its message says so.

use board_model::{Code, Fields, FrontmatterError, JsonError, LogicalPath};
use board_validate::RecordError;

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
    /// A record still refused after a command-line put dropped the fields
    /// its type does not name, or kept one.
    #[error("{}", lost(refused.to_string(), notes))]
    AfterDrops {
        refused: Box<Self>,
        /// What the put dropped or kept, each a clause after "; ", or a
        /// line of its own in text after a refusal of several lines.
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
        }
    }

    /// The schema's refusal this holds, if any.
    pub(crate) fn record_error_mut(&mut self) -> Option<&mut RecordError> {
        match self {
            Self::Fault(Fault::Record(error)) => Some(error),
            Self::AfterDrops { refused, .. } => refused.record_error_mut(),
            _ => None,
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
            | Self::NoType => Fields::default(),
        }
    }
}

/// What a refused record is, after "the record" or its path.
pub(super) fn said(refused: &Refused) -> String {
    match refused {
        Refused::Fault(Fault::Code(_)) => "is refused".to_owned(),
        Refused::Fault(Fault::Record(error)) => error.to_string(),
        Refused::AfterDrops { refused, notes } => lost(said(refused), notes),
        _ => format!("is refused: {refused}"),
    }
}

/// What a refused record is, after "the record" or its path, as a first
/// line and the lines text prints after it, when it runs over several: a
/// schema's refusal of several faults or with a smallest input, then each
/// note of what the put dropped or kept on a line of its own.
pub(super) fn said_lines(refused: &Refused) -> Option<(String, Vec<String>)> {
    match refused {
        Refused::Fault(Fault::Record(error)) => {
            let (first, rest) = error.lines();
            (!rest.is_empty()).then_some((first, rest))
        }
        Refused::AfterDrops { refused, notes } => {
            let (first, mut rest) = said_lines(refused)?;
            rest.extend(notes.iter().cloned());
            Some((first, rest))
        }
        _ => None,
    }
}

/// What is wrong with the record at `path`, which Board writes with a
/// warning, after "the record" or its path, on one line, with no word that
/// says the record was refused: the fault as [`said`] states it, or of
/// several faults the first, how many more there are and how to list
/// them, with the command when `command` is true and [`listing`] gives
/// one, else in words.
pub(super) fn stated(refused: &Refused, path: &LogicalPath, command: bool) -> String {
    match refused {
        Refused::Fault(Fault::Record(error)) => {
            let (first, more) = error.first();
            format!(" {first}{}", counted(more, path, command))
        }
        Refused::Fault(Fault::Code(Code::RecordBadType)) => {
            ": its $type is not of the form <namespace>/<kind>/v<n>".to_owned()
        }
        Refused::Fault(Fault::Code(code)) => format!(": it fails `{code}`"),
        Refused::AfterDrops { refused, notes } => lost(stated(refused, path, command), notes),
        _ => format!(": {refused}"),
    }
}

/// What a warning says after the fault it states when the record at `path`
/// has `more` faults, and how to list them: by the command, when `command`
/// is true and [`listing`] gives one, else in words; empty when it has
/// none.
fn counted(more: usize, path: &LogicalPath, command: bool) -> String {
    let faults = match more {
        0 => return String::new(),
        1 => "1 more fault".to_owned(),
        _ => format!("{more} more faults"),
    };
    match listing(path).filter(|_| command) {
        Some(listing) => format!(" ({faults}; to list up to 8 in total, run \"{listing}\")"),
        None => format!(
            " ({faults}; to list up to 8 in total, pass what \"board get\" prints for the record to \"board put\" at the same path with --strict --json)"
        ),
    }
}

/// The command that lists up to 8 faults of the stored record at `path`
/// and writes nothing while the record has one, when the path holds only
/// characters that every shell reads as they are ([`plain`]); `None`
/// otherwise, and a warning then says in words what to run.
pub(super) fn listing(path: &LogicalPath) -> Option<String> {
    plain(path.as_str()).then(|| format!("board get {path} | board put {path} --strict --json"))
}

/// Whether `path` holds only ASCII letters and digits, `.`, `_`, `-` and
/// `/`, and does not start with `-`.
fn plain(path: &str) -> bool {
    let allowed = |c: char| c.is_ascii_alphanumeric() || "._-/".contains(c);
    !path.starts_with('-') && path.chars().all(allowed)
}

/// `said`, what a refused record is, then what it lost or kept before its
/// check, each note after "; ".
fn lost(said: String, notes: &[String]) -> String {
    notes.iter().fold(said, |lost, note| lost + "; " + note)
}
