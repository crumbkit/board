use board_model::Code;
use starlark::syntax::AstModule;

use crate::limits::Limits;
use crate::loads::{DIALECT, Sibling};

/// A plugin's starlark source that parsed, with each sibling module it
/// loads, all within the source limit together, and the attributes of the
/// programs its plugin declares, which the run sets as the frozen struct
/// `programs`.
#[derive(Clone, Debug)]
pub struct Program {
    name: String,
    ast: AstModule,
    siblings: Vec<Sibling>,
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
    /// A `load` names no `.star` file beside the module, a file the
    /// folder does not hold, or one that closes a cycle.
    #[error("{name} cannot load a module: {message}")]
    Module {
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
    pub fn code(&self) -> Code {
        Code::PluginCodeInvalid
    }

    /// The 1-based line the error is on, when it has one.
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::Syntax { line, .. } | Self::Load { line, .. } | Self::Module { line, .. } => {
                *line
            }
            Self::TooLarge { .. } | Self::Missing { .. } => None,
        }
    }
}

impl Program {
    /// Parses `source`, which `name` names in errors and tracebacks. Its
    /// folder holds no sibling, so a `load` fails.
    pub fn parse(name: &str, source: &str, limits: &Limits) -> Result<Self, CodeError> {
        Self::parse_with(name, source, limits, &mut |_| Ok(None))
    }

    /// Parses `source` as [`Program::parse`] does, with each sibling it
    /// loads read by `fetch` by its bare file name: its text, none when the
    /// folder holds no such file, or why it could not be read.
    pub fn parse_with(
        name: &str,
        source: &str,
        limits: &Limits,
        fetch: &mut dyn FnMut(&str) -> Result<Option<String>, String>,
    ) -> Result<Self, CodeError> {
        if source.len() > limits.source_bytes {
            return Err(CodeError::TooLarge {
                name: name.to_owned(),
                bytes: source.len(),
                limit: limits.source_bytes,
            });
        }
        let ast = AstModule::parse(name, source.to_owned(), &DIALECT).map_err(|error| {
            CodeError::Syntax {
                name: name.to_owned(),
                line: crate::run::line(&error),
                message: error.without_diagnostic().to_string(),
            }
        })?;
        let siblings = crate::loads::resolve((name, &ast, source.len()), limits, fetch)?;
        Ok(Self {
            name: name.to_owned(),
            ast,
            siblings,
            programs: Vec::new(),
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

    /// Each sibling it loads, dependencies first.
    pub(crate) fn siblings(&self) -> &[Sibling] {
        &self.siblings
    }
}

/// The function that runs `capability`: its name with `_` for each `-`,
/// and one more `_` at the end when that is a word Starlark reserves, such
/// as `import`, alone or followed by `_`. `import` therefore runs `import_`
/// and `import-` runs `import__`, so two capabilities never share one.
pub fn function_name(capability: &str) -> String {
    let name = capability.replace('-', "_");
    let word = name.trim_end_matches('_');
    if !word.is_empty() && !names_a_function(word) && names_a_function(&format!("{word}_")) {
        format!("{name}_")
    } else {
        name
    }
}

/// Whether the parser takes `name` as a function's name, which it does not
/// for a reserved word.
fn names_a_function(name: &str) -> bool {
    AstModule::parse("name", format!("def {name}(): pass\n"), &DIALECT).is_ok()
}

#[cfg(test)]
mod tests;
