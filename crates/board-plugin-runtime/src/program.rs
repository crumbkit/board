use starlark::syntax::{AstModule, Dialect};

use crate::limits::Limits;

/// A plugin's starlark source that parsed: no `load`, within the source limit.
#[derive(Clone, Debug)]
pub struct Program {
    ast: AstModule,
}

/// `board::plugin::code_invalid`: the source cannot run as a plugin.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CodeError {
    #[error(
        "{name} is {bytes} bytes, over the limit of {limit} bytes for a plugin's starlark source"
    )]
    TooLarge {
        name: String,
        bytes: usize,
        limit: usize,
    },
    #[error("{name} does not parse: {message}")]
    Syntax {
        name: String,
        line: Option<usize>,
        message: String,
    },
    #[error("the plugin defines no function {function}")]
    Missing { function: String },
}

impl CodeError {
    pub fn code(&self) -> &'static str {
        "board::plugin::code_invalid"
    }

    /// The 1-based line the error is on, when it has one.
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::Syntax { line, .. } => *line,
            Self::TooLarge { .. } | Self::Missing { .. } => None,
        }
    }
}

impl Program {
    /// Parses `source`, which `name` names in errors and tracebacks.
    pub fn parse(name: &str, source: &str, limits: &Limits) -> Result<Self, CodeError> {
        if source.len() > limits.source_bytes {
            return Err(CodeError::TooLarge {
                name: name.to_owned(),
                bytes: source.len(),
                limit: limits.source_bytes,
            });
        }
        let dialect = Dialect {
            enable_load: false,
            ..Dialect::Standard
        };
        AstModule::parse(name, source.to_owned(), &dialect)
            .map(|ast| Self { ast })
            .map_err(|error| CodeError::Syntax {
                name: name.to_owned(),
                line: crate::run::line(&error),
                message: error.without_diagnostic().to_string(),
            })
    }

    pub(crate) fn ast(&self) -> AstModule {
        self.ast.clone()
    }
}
