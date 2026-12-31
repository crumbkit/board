//! The builtins a plugin sees beside the Starlark standard: the `board`
//! namespace and `refuse` (docs/plugins/starlark.md, Builtins), and the
//! `programs` struct each run sets beside them. Each one
//! reaches the run's [`Bridge`]; a builtin that the reach check refuses ends
//! the run before it asks the host or queues anything.
#![expect(
    clippy::unnecessary_wraps,
    reason = "starlark_module needs each builtin to return a Result, and `board.quote` cannot fail"
)]

use board_model::Code;
use serde_json::{Value as Json, json};
use starlark::collections::SmallMap;
use starlark::environment::GlobalsBuilder;
use starlark::eval::Evaluator;
use starlark::starlark_module;
use starlark::values::list::{AllocList, UnpackList};
use starlark::values::none::{NoneOr, NoneType};
use starlark::values::{Heap, Value};

use crate::run::host;
use crate::serve::{Ask, Bridge, Dangling, Ended, Folder, Refusal};

/// Adds `board`, `time` and `refuse` to `builder`.
pub(crate) fn builtins(builder: &mut GlobalsBuilder) {
    builder.namespace("board", board);
    crate::time::builtins(builder);
    refusing(builder);
}

/// `value` frozen on the run's frozen heap, so the plugin cannot change
/// what Board handed it.
fn frozen<'v>(eval: &Evaluator<'v, '_, '_>, value: &Json) -> Value<'v> {
    eval.frozen_heap().alloc(value).to_value()
}

/// A builtin given what it cannot take.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct Misused(String);

pub(crate) fn misused(text: String) -> starlark::Error {
    starlark::Error::new_other(Misused(text))
}

/// A Starlark value as JSON, or the run's failure saying what `what` held.
/// Its depth is measured first, so a value nested too deep ends the run
/// before Board converts it.
pub(crate) fn json_of<'v>(value: Value<'v>, heap: Heap<'v>, what: &str) -> starlark::Result<Json> {
    crate::budget::json_value(value, heap)?
        .map_err(|error| misused(format!("{what} cannot be JSON: {error}")))
}

/// The answer, or the run ended with Board's refusal.
fn answered(bridge: &Bridge<'_>, answer: Result<Json, Refusal>) -> starlark::Result<Json> {
    answer.map_err(|refusal| bridge.end(Ended::Refused(refusal)))
}

/// Each record whose path a plugin never reaches is dropped.
fn reachable(bridge: &Bridge<'_>, records: Json) -> Json {
    match records {
        Json::Array(rows) => Json::Array(
            rows.into_iter()
                .filter(|row| {
                    (row["path"].as_str()).is_some_and(|path| bridge.setup.reach.read(path).is_ok())
                })
                .collect(),
        ),
        other => other,
    }
}

/// The name of the declared program `program`, or the run ended because
/// `builtin` was given something that is no program the plugin declares.
fn declared(bridge: &Bridge<'_>, program: Value, builtin: &str) -> starlark::Result<String> {
    let declared = (program.unpack_str()).filter(|name| bridge.programs.iter().any(|p| p == name));
    match declared {
        Some(declared) => Ok(declared.to_owned()),
        None => Err(bridge.end(Ended::Refused(Refusal {
            code: Code::PluginUndeclaredProgram.as_str().to_owned(),
            message: format!(
                "{builtin} was given {}, which is no program the plugin declares",
                program.to_repr()
            ),
            hint: Some(
                "pass programs.<name> for a program the plugin's plugin.json declares in programs"
                    .to_owned(),
            ),
            ..Refusal::default()
        }))),
    }
}

#[starlark_module]
fn board(builder: &mut GlobalsBuilder) {
    /// The records of `type`, under the folder `under`, whose path matches
    /// `glob` and is one of `paths`, in path order. Each has `path`, `type`,
    /// `repo`, `degraded`, a frozen `body` and the `blob` that
    /// `board.put`'s `expect` takes.
    fn records<'v>(
        #[starlark(require = named, default = NoneOr::None)] r#type: NoneOr<&str>,
        #[starlark(require = named, default = NoneOr::None)] under: NoneOr<&str>,
        #[starlark(require = named, default = NoneOr::None)] glob: NoneOr<&str>,
        #[starlark(require = named, default = NoneOr::None)] paths: NoneOr<UnpackList<String>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<Value<'v>> {
        let bridge = host::<Bridge<'_>>(eval)?;
        let under = under.into_option();
        if let Some(under) = under {
            (bridge.setup.reach.read(under)).map_err(|error| bridge.reach(&error))?;
        }
        let ask = Ask::Records {
            record_type: r#type.into_option().map(str::to_owned),
            under: under.map(str::to_owned),
            glob: glob.into_option().map(str::to_owned),
            paths: paths.into_option().map(|paths| paths.items),
        };
        let records = answered(bridge, bridge.ask(ask)?)?;
        Ok(frozen(eval, &reachable(bridge, records)))
    }

    /// The record at `path`, or None when no record is there, such as at a
    /// folder. With `dangling = True`, a symbolic link to nothing is a
    /// degraded row rather than the end of the call. With `folder = True`,
    /// a folder is a degraded row rather than None.
    fn get<'v>(
        #[starlark(require = pos)] path: &str,
        #[starlark(require = named, default = false)] dangling: bool,
        #[starlark(require = named, default = false)] folder: bool,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<Value<'v>> {
        let bridge = host::<Bridge<'_>>(eval)?;
        (bridge.setup.reach.read(path)).map_err(|error| bridge.reach(&error))?;
        let record = answered(
            bridge,
            bridge.ask(Ask::Get {
                path: path.to_owned(),
                dangling: if dangling {
                    Dangling::Answer
                } else {
                    Dangling::Refuse
                },
                folder: if folder {
                    Folder::Answer
                } else {
                    Folder::Ignore
                },
            })?,
        )?;
        Ok(frozen(eval, &record))
    }

    /// The references of the record at `path`, or of `path`'s record when
    /// given one, resolved with Board's mount rules.
    fn refs<'v>(
        #[starlark(require = pos)] record: Value<'v>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<Value<'v>> {
        let bridge = host::<Bridge<'_>>(eval)?;
        let path = if let Some(path) = record.unpack_str() {
            path.to_owned()
        } else {
            let record = json_of(record, eval.heap(), "the record to resolve")?;
            (record["path"].as_str())
                .map(str::to_owned)
                .ok_or_else(|| {
                    misused(
                        "board.refs takes a path or a record from board.get or board.records"
                            .to_owned(),
                    )
                })?
        };
        (bridge.setup.reach.read(&path)).map_err(|error| bridge.reach(&error))?;
        let refs = answered(bridge, bridge.ask(Ask::Refs { path })?)?;
        Ok(frozen(eval, &refs))
    }

    /// Queues a write at `path`, committed with every other once the
    /// function returns: `record` alone as a JSON record, `text` alone as
    /// the whole Markdown file, or `record` as the file's frontmatter with
    /// `text` after it. A path given `text` ends `.md`. `expect` is a blob,
    /// `none` or `any`, as `board put --expect` takes it. With `strict =
    /// True`, Board refuses the write where it would otherwise write it
    /// with a warning, as `board put --strict` does.
    fn put<'v>(
        #[starlark(require = pos)] path: &str,
        #[starlark(default = NoneOr::None)] record: NoneOr<Value<'v>>,
        #[starlark(require = named, default = NoneOr::None)] text: NoneOr<&str>,
        #[starlark(require = named, default = NoneOr::None)] expect: NoneOr<&str>,
        #[starlark(require = named, default = false)] strict: bool,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<NoneType> {
        let bridge = host::<Bridge<'_>>(eval)?;
        let mut line = crate::put::line(bridge, eval.heap(), path, record, text)?;
        if let Some(expect) = expect.into_option() {
            line["expect"] = json!(expect);
        }
        if strict {
            line["strict"] = json!(true);
        }
        bridge.queue(line)?;
        Ok(NoneType)
    }

    /// Queues a check that nothing is at `path` when the queued writes
    /// commit. A file there refuses them all as stale, so a plugin that
    /// wrote because it read no record there writes nothing once one lands.
    /// The check expects none, so it never removes a file.
    fn absent(
        #[starlark(require = pos)] path: &str,
        eval: &mut Evaluator<'_, '_, '_>,
    ) -> starlark::Result<NoneType> {
        let bridge = host::<Bridge<'_>>(eval)?;
        (bridge.setup.reach.read(path)).map_err(|error| bridge.reach(&error))?;
        bridge.queue(
            json!({"path": path, "expect": "none", "remove": true, "ignore_unmatch": true}),
        )?;
        Ok(NoneType)
    }

    /// What a record at `into` stores to name `target`, a record or file:
    /// `{path, foreign, written}`. When `path` is a foreign ref the record's
    /// tree lacks, the ref is queued as a write, which any plugin may make,
    /// and committed with every other once the function returns.
    fn foreign<'v>(
        #[starlark(require = pos)] target: &str,
        #[starlark(require = pos)] into: &str,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<Value<'v>> {
        let bridge = host::<Bridge<'_>>(eval)?;
        for path in [target, into] {
            (bridge.setup.reach.read(path)).map_err(|error| bridge.reach(&error))?;
        }
        let ask = Ask::Foreign {
            target: target.to_owned(),
            into: into.to_owned(),
        };
        let planned = answered(bridge, bridge.ask(ask)?)?;
        let mut written = planned["written"].as_bool().unwrap_or(false);
        if let Some(line) = planned.get("line").filter(|line| !line.is_null()) {
            let queued = (bridge.writes.borrow().iter())
                .any(|held| held["path"] == line["path"] && held.get("remove").is_none());
            if queued {
                written = false;
            } else {
                bridge.queue(line.clone())?;
            }
        }
        let shown =
            json!({"path": planned["path"], "foreign": planned["foreign"], "written": written});
        Ok(frozen(eval, &shown))
    }

    /// Calls the capability `target`, `<plugin>.<capability>`, with `input`,
    /// and returns `(output, None)`, or `(None, error)` with the refusal's
    /// `code`, `message` and `hint`.
    fn call<'v>(
        #[starlark(require = pos)] target: &str,
        #[starlark(require = pos)] input: Value<'v>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<Value<'v>> {
        let bridge = host::<Bridge<'_>>(eval)?;
        let input = json_of(input, eval.heap(), "the call's input")?;
        let answer = bridge.ask(Ask::Call {
            target: target.to_owned(),
            input,
        })?;
        let pair = match answer {
            Ok(output) => json!([output, null]),
            Err(refusal) => json!([
                null,
                {"code": refusal.code, "message": refusal.message, "hint": refusal.hint}
            ]),
        };
        let (output, error) = (frozen(eval, &pair[0]), frozen(eval, &pair[1]));
        Ok(eval.heap().alloc((output, error)))
    }

    /// Runs the declared program `program`, an attribute of `programs`,
    /// with each placeholder named as a keyword and `stdin` as its input,
    /// and returns `(out, None)` with `out` as `{exit, stdout, stderr}`, or
    /// `(None, error)` with `code`, `message` and `hint` when it could not
    /// start or ran past its timeout. A non-zero exit is still `out`.
    fn run<'v>(
        #[starlark(require = pos)] program: Value<'v>,
        #[starlark(require = named, default = NoneOr::None)] stdin: NoneOr<&str>,
        #[starlark(kwargs)] arguments: SmallMap<&str, Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<Value<'v>> {
        let bridge = host::<Bridge<'_>>(eval)?;
        let declared = declared(bridge, program, "board.run")?;
        let mut filled = serde_json::Map::new();
        for (name, value) in arguments {
            let value = json_of(value, eval.heap(), "a program's placeholder")?;
            filled.insert(name.to_owned(), value);
        }
        let ask = Ask::Run {
            program: declared,
            arguments: filled,
            stdin: stdin.into_option().map(str::to_owned),
        };
        let pair = answered(bridge, bridge.ask(ask)?)?;
        let (out, error) = (frozen(eval, &pair[0]), frozen(eval, &pair[1]));
        Ok(eval.heap().alloc((out, error)))
    }

    /// Runs the declared program `program` once for each dict of
    /// placeholders in `inputs`, at most 8 at a time, each under its own
    /// timeout, and returns one `(out, error)` pair per input, in their
    /// order, as `board.run` returns one. A placeholder that does not fill
    /// the program refuses the call before any program starts.
    fn run_each<'v>(
        #[starlark(require = pos)] program: Value<'v>,
        #[starlark(require = pos)] inputs: UnpackList<Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<Value<'v>> {
        let bridge = host::<Bridge<'_>>(eval)?;
        let declared = declared(bridge, program, "board.run_each")?;
        let mut each = Vec::with_capacity(inputs.items.len());
        for input in inputs.items {
            match json_of(input, eval.heap(), "a program's placeholders")? {
                Json::Object(placeholders) => each.push(placeholders),
                _ => {
                    return Err(misused(
                        "board.run_each takes a list of dicts of placeholders".to_owned(),
                    ));
                }
            }
        }
        let ask = Ask::RunEach {
            program: declared,
            inputs: each,
        };
        let pairs = answered(bridge, bridge.ask(ask)?)?;
        let pairs: Vec<Value<'v>> = (pairs.as_array().into_iter().flatten())
            .map(|pair| {
                let (out, error) = (frozen(eval, &pair[0]), frozen(eval, &pair[1]));
                eval.heap().alloc((out, error))
            })
            .collect();
        Ok(eval.heap().alloc(AllocList(pairs)))
    }

    /// `text` as sh, bash, zsh and fish each read it back as one word, to
    /// put in a command that a hint or a brief prints, or `None` when `text`
    /// holds a control or format character, which Board prints as its
    /// escape, so a command that held it would not run as printed, or a
    /// backtick, which would end the code span around the command. A quoted
    /// part joins the text beside it into one word, as in
    /// `'/changes/a b'/plan.md`.
    fn quote(#[starlark(require = pos)] text: &str) -> starlark::Result<NoneOr<String>> {
        Ok(match board_model::command::word(text) {
            Some(word) => NoneOr::Other(word.into_owned()),
            None => NoneOr::None,
        })
    }

    /// The clock pinned when the call started: `now`, `utc_offset`,
    /// `day_start` and `today`.
    fn clock<'v>(eval: &mut Evaluator<'v, '_, '_>) -> starlark::Result<Value<'v>> {
        let clock = host::<Bridge<'_>>(eval)?.setup.clock.clone();
        Ok(frozen(eval, &clock))
    }

    /// Who runs the plugin: `machine`, `session`, `remote` and `name`.
    fn context<'v>(eval: &mut Evaluator<'v, '_, '_>) -> starlark::Result<Value<'v>> {
        let bridge = host::<Bridge<'_>>(eval)?;
        let mut context = answered(bridge, bridge.ask(Ask::Context)?)?;
        if !context.is_object() {
            context = json!({});
        }
        context["name"] = json!(bridge.setup.reach.name);
        Ok(frozen(eval, &context))
    }
}

#[starlark_module]
fn refusing(builder: &mut GlobalsBuilder) {
    /// Ends the call with the refusal `code`, `message` and `hint`, naming
    /// `fields`, a dict such as `{'field': 'grace'}`; nothing it queued is
    /// written.
    fn refuse<'v>(
        #[starlark(require = pos)] code: &str,
        #[starlark(require = pos)] message: &str,
        #[starlark(require = pos, default = NoneOr::None)] hint: NoneOr<&str>,
        #[starlark(require = named, default = NoneOr::None)] fields: NoneOr<Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<NoneType> {
        let bridge = host::<Bridge<'_>>(eval)?;
        let fields = match fields.into_option() {
            None => serde_json::Map::new(),
            Some(fields) => match json_of(fields, eval.heap(), "refuse's fields")? {
                Json::Object(fields) => fields,
                _ => return Err(misused("refuse takes its fields as a dict".to_owned())),
            },
        };
        Err(bridge.end(Ended::Refused(Refusal {
            code: code.to_owned(),
            message: message.to_owned(),
            hint: hint.into_option().map(str::to_owned),
            line: None,
            fields,
        })))
    }
}
