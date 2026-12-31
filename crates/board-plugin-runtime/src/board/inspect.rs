//! Read-only inspection builtins on the `board` namespace: `locate`,
//! `query`, `log` and `capabilities`.

use serde_json::{Value as Json, json};
use starlark::environment::GlobalsBuilder;
use starlark::eval::Evaluator;
use starlark::starlark_module;
use starlark::values::Value;

use super::{answered, frozen};
use crate::run::host;
use crate::serve::{Ask, Bridge, Refusal};

/// `(value, None)` or `(None, {code, message, hint})` frozen on `eval`.
pub(super) fn pair<'v>(
    eval: &Evaluator<'v, '_, '_>,
    answer: Result<Json, Refusal>,
) -> Value<'v> {
    let pair = match answer {
        Ok(value) => json!([value, null]),
        Err(refusal) => json!([
            null,
            {"code": refusal.code, "message": refusal.message, "hint": refusal.hint}
        ]),
    };
    let (value, error) = (frozen(eval, &pair[0]), frozen(eval, &pair[1]));
    eval.heap().alloc((value, error))
}

#[starlark_module]
pub(super) fn builtins(builder: &mut GlobalsBuilder) {
    /// Where `path` resolves through any link or mount: `{display, path,
    /// repository, mounts, exists}`, or None when nothing is there; with
    /// `missing = True`, where a file written there would be (with
    /// `exists = False`) or a folder / oversized file's location. Returns
    /// `(location, None)` or `(None, error)`.
    fn locate<'v>(
        #[starlark(require = pos)] path: &str,
        #[starlark(require = named, default = false)] missing: bool,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<Value<'v>> {
        let bridge = host::<Bridge<'_>>(eval)?;
        (bridge.setup.reach.read(path)).map_err(|error| bridge.reach(&error))?;
        let answer = bridge.ask(Ask::Locate {
            path: path.to_owned(),
            missing,
        })?;
        if let Ok(value) = &answer
            && let Some(display) = value.get("display").and_then(Json::as_str)
        {
            (bridge.setup.reach.read(display)).map_err(|error| bridge.reach(&error))?;
        }
        Ok(pair(eval, answer))
    }

    /// Runs read-only SQL `sql` against the board index, returning
    /// `(rows, None)` where each row is a list of values, or `(None, error)`.
    fn query<'v>(
        #[starlark(require = pos)] sql: &str,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<Value<'v>> {
        let bridge = host::<Bridge<'_>>(eval)?;
        (bridge.setup.reach.read("/")).map_err(|error| bridge.reach(&error))?;
        let answer = bridge.ask(Ask::Query {
            sql: sql.to_owned(),
        })?;
        Ok(pair(eval, answer))
    }

    /// The commits that changed `path`, newest first, walked from `HEAD`:
    /// `{path, entries: [{blob}], complete}`. Returns `(history, None)` or
    /// `(None, error)`.
    fn log<'v>(
        #[starlark(require = pos)] path: &str,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<Value<'v>> {
        let bridge = host::<Bridge<'_>>(eval)?;
        (bridge.setup.reach.read(path)).map_err(|error| bridge.reach(&error))?;
        let answer = bridge.ask(Ask::Log {
            path: path.to_owned(),
        })?;
        if let Ok(value) = &answer
            && let Some(display) = value.get("path").and_then(Json::as_str)
        {
            (bridge.setup.reach.read(display)).map_err(|error| bridge.reach(&error))?;
        }
        Ok(pair(eval, answer))
    }

    /// Each capability of an enabled plugin as `<plugin>.<capability>`,
    /// mapped to `{"read_only": bool}`.
    fn capabilities<'v>(eval: &mut Evaluator<'v, '_, '_>) -> starlark::Result<Value<'v>> {
        let bridge = host::<Bridge<'_>>(eval)?;
        let caps = answered(bridge, bridge.ask(Ask::Capabilities)?)?;
        Ok(frozen(eval, &caps))
    }
}
