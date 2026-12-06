//! The `json` namespace a plugin sees: `encode` as Starlark's own, and
//! `decode` with Bazel's `default`, which returns it for text that is not
//! JSON. Starlark code cannot catch an error, so the default lets code turn
//! malformed text, such as an agent's answer, into its own refusal.

use starlark::environment::GlobalsBuilder;
use starlark::starlark_module;
use starlark::values::{Heap, Value};

/// Adds the `json` namespace to `builder`.
pub(crate) fn builtins(builder: &mut GlobalsBuilder) {
    builder.namespace("json", json);
}

#[starlark_module]
fn json(builder: &mut GlobalsBuilder) {
    /// `x` as compact JSON.
    fn encode(#[starlark(require = pos)] x: Value) -> starlark::Result<String> {
        x.to_json().map_err(starlark::Error::new_other)
    }

    /// The value the JSON text `x` holds, or `default`, when given, for
    /// text that is not JSON or nests deeper than JSON is read. Without
    /// `default`, such text fails the run.
    fn decode<'v>(
        #[starlark(require = pos)] x: &str,
        default: Option<Value<'v>>,
        heap: Heap<'v>,
    ) -> starlark::Result<Value<'v>> {
        match (serde_json::from_str::<serde_json::Value>(x), default) {
            (Ok(value), _) => Ok(heap.alloc(value)),
            (Err(_), Some(default)) => Ok(default),
            (Err(error), None) => Err(starlark::Error::new_other(error)),
        }
    }
}
