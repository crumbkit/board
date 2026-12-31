//! A plugin's sibling modules (docs/plugins/starlark.md, Modules): a
//! module may `load("<file>.star", ...)` another `.star` file of its own
//! plugin by its bare name. [`resolve`] reads and parses every module the
//! source loads, directly or through another, before anything runs, and
//! [`frozen`] evaluates them, dependencies first, each with the builtins
//! and `programs` the source sees.

use std::collections::{BTreeMap, BTreeSet};

use starlark::any::AnyLifetime;
use starlark::environment::{FrozenModule, Globals, Module};
use starlark::eval::{Evaluator, FileLoader};
use starlark::syntax::{AstModule, Dialect};
use starlark::values::structs::AllocStruct;

use crate::budget::Budget;
use crate::limits::Limits;
use crate::program::{CodeError, Program};
use crate::run::{Printed, RunError, refused};

/// The dialect every module parses in: the Starlark standard, `load`
/// included.
pub(crate) const DIALECT: Dialect = Dialect {
    enable_load: true,
    ..Dialect::Standard
};

/// A sibling module: the bare file name its loads give, the name errors
/// give it, and its parsed source.
#[derive(Clone, Debug)]
pub(crate) struct Sibling {
    pub(crate) file: String,
    pub(crate) name: String,
    pub(crate) ast: AstModule,
}

/// Reads a sibling by its bare file name: its text, none when the folder
/// holds no such file, or why it could not be read.
pub(crate) type Fetch<'a> = dyn FnMut(&str) -> Result<Option<String>, String> + 'a;

/// Whether `file` is a bare `.star` file name, such as `helpers.star`. The
/// extension matches exactly, as Board matches `.md` and `.json`.
fn bare(file: &str) -> bool {
    std::path::Path::new(file)
        .extension()
        .is_some_and(|extension| extension == "star")
        && !file.starts_with('.')
        && !file.contains(['/', '\\'])
}

/// The `(file, line)` of each `load` in `ast`.
fn loads(ast: &AstModule) -> Vec<(String, usize)> {
    (ast.loads().iter())
        .map(|load| {
            let line = load.span.resolve_span().begin.line + 1;
            (load.module_id.to_owned(), line)
        })
        .collect()
}

/// A module being read: its file, its name, its source, its loads and how
/// many of them are read.
struct Frame {
    file: String,
    name: String,
    ast: AstModule,
    loads: Vec<(String, usize)>,
    next: usize,
}

/// Every sibling `main` loads, directly or through another sibling, read
/// with `fetch` and parsed, dependencies first. `bytes` is `main`'s size;
/// every module counts towards the source limit together. The walk keeps
/// its own stack, so a long chain of loads cannot overflow the thread's.
pub(crate) fn resolve(
    (name, ast, bytes): (&str, &AstModule, usize),
    limits: &Limits,
    fetch: &mut Fetch<'_>,
) -> Result<Vec<Sibling>, CodeError> {
    let folder = name.rfind('/').map_or("", |at| &name[..=at]);
    let main_file = &name[folder.len()..];
    let mut total = bytes;
    let mut done = BTreeSet::new();
    let mut order = Vec::new();
    let mut stack = vec![Frame {
        file: main_file.to_owned(),
        name: name.to_owned(),
        ast: ast.clone(),
        loads: loads(ast),
        next: 0,
    }];
    while let Some(frame) = stack.last_mut() {
        let Some((file, line)) = frame.loads.get(frame.next).cloned() else {
            let frame = stack.pop().expect("the loop holds the last frame");
            if !stack.is_empty() {
                done.insert(frame.file.clone());
                order.push(Sibling {
                    file: frame.file,
                    name: frame.name,
                    ast: frame.ast,
                });
            }
            continue;
        };
        frame.next += 1;
        let holder = frame.name.clone();
        let failed = |message: String| CodeError::Module {
            name: holder.clone(),
            line: Some(line),
            message,
        };
        if !bare(&file) {
            return Err(failed(format!(
                "load names {file:?}, which is no .star file beside it; load a sibling by its bare name, such as helpers.star"
            )));
        }
        if done.contains(&file) {
            continue;
        }
        if let Some(at) = stack.iter().position(|each| each.file == file) {
            let mut chain: Vec<&str> = stack[at..].iter().map(|each| each.file.as_str()).collect();
            chain.push(&file);
            return Err(failed(format!(
                "the load of {file} closes a cycle: {}",
                chain.join(" loads ")
            )));
        }
        let text = match fetch(&file) {
            Ok(Some(text)) => text,
            Ok(None) => {
                return Err(failed(format!(
                    "load names {file}, which the plugin's folder does not hold"
                )));
            }
            Err(why) => return Err(failed(format!("{file} cannot be read: {why}"))),
        };
        total = total.saturating_add(text.len());
        if total > limits.source_bytes {
            return Err(CodeError::TooLarge {
                name: format!("{name} with the modules it loads"),
                bytes: total,
                limit: limits.source_bytes,
            });
        }
        let sibling = format!("{folder}{file}");
        let ast =
            AstModule::parse(&sibling, text, &DIALECT).map_err(|error| CodeError::Syntax {
                name: sibling.clone(),
                line: crate::run::line(&error),
                message: error.without_diagnostic().to_string(),
            })?;
        stack.push(Frame {
            file,
            name: sibling,
            loads: loads(&ast),
            ast,
            next: 0,
        });
    }
    Ok(order)
}

/// The frozen siblings of a run by file name, which a module's `load`
/// reads.
#[derive(Default)]
pub(crate) struct Frozen(BTreeMap<String, FrozenModule>);

impl FileLoader for Frozen {
    fn load(&self, path: &str) -> starlark::Result<FrozenModule> {
        self.0.get(path).cloned().ok_or_else(|| {
            starlark::Error::new_other(Unread {
                file: path.to_owned(),
            })
        })
    }
}

/// A `load` of a module the parse did not read, which [`resolve`] rules out.
#[derive(Debug, thiserror::Error)]
#[error("{file} was not read when the plugin's source parsed")]
struct Unread {
    file: String,
}

/// What evaluating a module needs beside it: the program, the builtins,
/// the host state, the print handler, the limits and the budget.
pub(crate) struct Evaluation<'a, 'h, T: AnyLifetime<'h>> {
    pub(crate) program: &'a Program,
    pub(crate) globals: &'a Globals,
    pub(crate) host: &'a T,
    pub(crate) printed: &'a Printed,
    pub(crate) limits: &'a Limits,
    pub(crate) budget: &'a Budget,
    pub(crate) _host: std::marker::PhantomData<&'h T>,
}

/// Each sibling of the program, evaluated dependencies first and frozen.
pub(crate) fn frozen<'h, T: AnyLifetime<'h>>(
    run: &Evaluation<'_, 'h, T>,
) -> Result<Frozen, RunError> {
    let mut frozen = Frozen::default();
    for sibling in run.program.siblings() {
        let module = Module::with_temp_heap(|module| {
            {
                let mut eval = Evaluator::new(&module);
                prepare(&mut eval, run, &frozen)?;
                evaluate(
                    &module,
                    &mut eval,
                    run,
                    (&sibling.name, sibling.ast.clone()),
                )?;
            }
            module.freeze().map_err(|error| RunError::Failed {
                message: format!("{} did not freeze: {error:?}", sibling.name),
                line: None,
            })
        })?;
        frozen.0.insert(sibling.file.clone(), module);
    }
    Ok(frozen)
}

/// Sets what every evaluator of a run shares, whichever module it
/// evaluates: the host state, the print handler, the deadline's cancel
/// check, the loader of the frozen siblings, and the call stack of
/// `limits.stack_frames`, so code runs the same in `main.star` and in a
/// sibling.
pub(crate) fn prepare<'a, 'h, T: AnyLifetime<'h>>(
    eval: &mut Evaluator<'_, 'a, 'h>,
    run: &'a Evaluation<'a, 'h, T>,
    loader: &'a Frozen,
) -> Result<(), RunError> {
    eval.extra = Some(run.host);
    eval.set_print_handler(run.printed);
    eval.set_check_cancelled(Box::new(|| run.budget.passed()));
    eval.set_loader(loader);
    eval.set_max_callstack_size(run.limits.stack_frames)
        .map_err(|error| RunError::Failed {
            message: error.to_string(),
            line: None,
        })
}

/// Evaluates the module `ast`, named `name`, in `module`, after setting
/// `programs` to a frozen struct of each program its plugin declares, under
/// its attribute, and with static typechecking on, so a function naming an
/// undeclared program fails here. A failure that no limit explains is the
/// module failing to load, `board::plugin::code_invalid` at its line.
pub(crate) fn evaluate<'v, 'h, T: AnyLifetime<'h>>(
    module: &Module<'v>,
    eval: &mut Evaluator<'v, '_, 'h>,
    run: &Evaluation<'_, 'h, T>,
    (name, ast): (&str, AstModule),
) -> Result<(), RunError> {
    let declared = (run.program.programs().iter()).map(|name| (name.as_str(), name.as_str()));
    let programs = module.heap().alloc(AllocStruct(declared));
    module.set("programs", programs);
    eval.enable_static_typechecking(true);
    match eval.eval_module(ast, run.globals) {
        Ok(_) => Ok(()),
        Err(error) => match refused(&error, run.budget) {
            RunError::Failed { message, line } => Err(RunError::Code(CodeError::Load {
                name: name.to_owned(),
                line,
                message,
            })),
            other => Err(other),
        },
    }
}
