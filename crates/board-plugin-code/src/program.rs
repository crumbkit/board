use std::panic::resume_unwind;

use starlark::syntax::{AstModule, Dialect};

use crate::limits::Limits;
use crate::nesting::{MAX_NESTING, PARSE_STACK};

/// Plugin code that parsed: no `load`, within the source limit, and with a
/// syntax tree no deeper than the nesting limit.
#[derive(Clone, Debug)]
pub struct Program {
    ast: AstModule,
}

/// `board::plugin::code_invalid`: the source cannot run as plugin code.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CodeError {
    #[error("{name} is {bytes} bytes, over the limit of {limit} bytes for plugin code")]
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
    #[error("the plugin code defines no function {function}")]
    Missing { function: String },
    /// `board::plugin::code_deep`: the source nests deeper than starlark
    /// can parse and compile without overflowing the stack.
    #[error(
        "{name} nests more than {limit} levels deep at line {line}, counting brackets, operators and indented blocks"
    )]
    TooDeep {
        name: String,
        line: usize,
        limit: usize,
    },
    /// `board::plugin::parser_unavailable`: the machine could not start the
    /// thread that parses plugin code, whose stack reserves 256 MiB of
    /// address space. The source is not at fault.
    #[error("{name} was not parsed: the parser's thread did not start: {message}")]
    ParserUnavailable { name: String, message: String },
}

impl CodeError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::TooDeep { .. } => "board::plugin::code_deep",
            Self::ParserUnavailable { .. } => "board::plugin::parser_unavailable",
            Self::TooLarge { .. } | Self::Syntax { .. } | Self::Missing { .. } => {
                "board::plugin::code_invalid"
            }
        }
    }

    /// The 1-based line the error is on, when it has one.
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::Syntax { line, .. } => *line,
            Self::TooDeep { line, .. } => Some(*line),
            Self::TooLarge { .. } | Self::Missing { .. } | Self::ParserUnavailable { .. } => None,
        }
    }
}

impl Program {
    /// Parses `source`, which `name` names in errors and tracebacks.
    pub fn parse(name: &str, source: &str, limits: &Limits) -> Result<Self, CodeError> {
        parse_on(name, source, limits, PARSE_STACK)
    }

    pub(crate) fn ast(&self) -> AstModule {
        self.ast.clone()
    }
}

/// [`Program::parse`], with the parser on a thread of `stack` bytes.
fn parse_on(name: &str, source: &str, limits: &Limits, stack: usize) -> Result<Program, CodeError> {
    if source.len() > limits.source_bytes {
        return Err(CodeError::TooLarge {
            name: name.to_owned(),
            bytes: source.len(),
            limit: limits.source_bytes,
        });
    }
    // The parser, the compiler and the syntax tree's drop recurse once
    // for each level, so source nested too deep is refused in the
    // three steps crate::nesting describes.
    if let Some(line) = crate::nesting::gate(source, MAX_NESTING) {
        return Err(too_deep(name, line));
    }
    let parsed = std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("board-plugin-parse".to_owned())
            .stack_size(stack)
            .spawn_scoped(scope, || parsed(name, source))
            .map(std::thread::ScopedJoinHandle::join)
    });
    match parsed {
        Ok(Ok(parsed)) => parsed,
        Ok(Err(panic)) => resume_unwind(panic),
        Err(error) => Err(CodeError::ParserUnavailable {
            name: name.to_owned(),
            message: error.to_string(),
        }),
    }
}

/// `source` parsed, on the parse thread, and refused when its tree nests
/// deeper than [`MAX_NESTING`]. A refused tree is dropped here, because its
/// drop recurses as deep as it nests.
fn parsed(name: &str, source: &str) -> Result<Program, CodeError> {
    let dialect = Dialect {
        enable_load: false,
        ..Dialect::Standard
    };
    let ast =
        AstModule::parse(name, source.to_owned(), &dialect).map_err(|error| CodeError::Syntax {
            name: name.to_owned(),
            line: crate::run::line(&error),
            message: error.without_diagnostic().to_string(),
        })?;
    match crate::nesting::deepest(&ast, MAX_NESTING) {
        Some(line) => Err(too_deep(name, line)),
        None => Ok(Program { ast }),
    }
}

fn too_deep(name: &str, line: usize) -> CodeError {
    CodeError::TooDeep {
        name: name.to_owned(),
        line,
        limit: MAX_NESTING,
    }
}

#[cfg(test)]
mod tests;
