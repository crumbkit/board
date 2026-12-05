use starlark::syntax::{AstModule, Dialect};

use crate::limits::Limits;

/// A plugin's starlark source that parsed: no `load`, within the source
/// limit, with the attributes of the programs its plugin declares, which
/// the run sets as the frozen struct `programs`.
#[derive(Clone, Debug)]
pub struct Program {
    name: String,
    ast: AstModule,
    programs: Vec<String>,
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
    /// The module did not load: its typecheck failed, such as on a
    /// misspelt `programs.<name>`, or its top level failed.
    #[error("{name} does not load: {message}")]
    Load {
        name: String,
        line: Option<usize>,
        message: String,
    },
}

impl CodeError {
    pub fn code(&self) -> &'static str {
        "board::plugin::code_invalid"
    }

    /// The 1-based line the error is on, when it has one.
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::Syntax { line, .. } | Self::Load { line, .. } => *line,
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
            .map(|ast| Self {
                name: name.to_owned(),
                ast,
                programs: Vec::new(),
            })
            .map_err(|error| CodeError::Syntax {
                name: name.to_owned(),
                line: crate::run::line(&error),
                message: error.without_diagnostic().to_string(),
            })
    }

    /// This program with `programs`, the attributes of the programs its
    /// plugin declares, as the struct `programs` holds them.
    #[must_use]
    pub fn with_programs(self, programs: &[&str]) -> Self {
        Self {
            programs: programs.iter().map(|name| (*name).to_owned()).collect(),
            ..self
        }
    }

    /// The attribute of each program its plugin declares.
    pub fn programs(&self) -> &[String] {
        &self.programs
    }

    /// The name errors and tracebacks give the source.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn ast(&self) -> AstModule {
        self.ast.clone()
    }
}
