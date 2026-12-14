//! Why `board put` refuses a record, and how its message says so.

use board_model::{Code, Fields, FrontmatterError, JsonError};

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
        /// line of its own after a refusal of several lines.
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

/// `said`, what a refused record is, then what it lost or kept before its
/// check: each note after "; " when `said` is one line, and on a line of
/// its own after two spaces when it runs over several, so the last line,
/// such as the smallest input, keeps only what it names.
fn lost(said: String, notes: &[String]) -> String {
    let between = if said.contains('\n') { "\n  " } else { "; " };
    notes.iter().fold(said, |lost, note| lost + between + note)
}
