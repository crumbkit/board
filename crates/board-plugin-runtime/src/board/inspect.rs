//! Read-only inspection builtins on the `board` namespace: `locate`,
//! `entries`, `log` and `capabilities`.

use serde_json::{Value as Json, json};
use starlark::environment::GlobalsBuilder;
use starlark::eval::Evaluator;
use starlark::starlark_module;
use starlark::values::Value;
use starlark::values::none::NoneOr;

use super::{answered, frozen, reachable};
use crate::run::host;
use crate::serve::{Ask, Bridge, Refusal};

/// `(value, None)` or `(None, {code, message, hint})` frozen on `eval`.
pub(super) fn pair<'v>(eval: &Evaluator<'v, '_, '_>, answer: Result<Json, Refusal>) -> Value<'v> {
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
    /// repository, commit, mounts, exists}`, or None when nothing is there;
    /// with `missing = True`, where a file written there would be (with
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

    /// Indexed entries under the folder `under` (recursively unless
    /// `recursive = False`), whose logical path matches the SQLite GLOB
    /// `glob`, in path order. Each has `path`, `file` and `size`, plus
    /// `text` when `text = True`.
    fn entries<'v>(
        #[starlark(require = named, default = NoneOr::None)] under: NoneOr<&str>,
        #[starlark(require = named, default = NoneOr::None)] glob: NoneOr<&str>,
        #[starlark(require = named, default = true)] recursive: bool,
        #[starlark(require = named, default = false)] text: bool,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<Value<'v>> {
        let bridge = host::<Bridge<'_>>(eval)?;
        let under = under.into_option();
        if let Some(under) = under {
            (bridge.setup.reach.read(under)).map_err(|error| bridge.reach(&error))?;
        }
        let ask = Ask::Entries {
            under: under.map(str::to_owned),
            glob: glob.into_option().map(str::to_owned),
            recursive,
            text,
        };
        let entries = answered(bridge, bridge.ask(ask)?)?;
        Ok(frozen(eval, &reachable(bridge, entries)))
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
