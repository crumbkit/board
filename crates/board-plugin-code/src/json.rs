//! The `json` namespace plugin code sees, Board's own in place of
//! starlark's: `encode` writes through the run's budget so a value that is
//! huge as JSON is refused before its text is built, and `decode` refuses
//! text whose parse could pass the heap cap before it parses it.

use starlark::environment::GlobalsBuilder;
use starlark::starlark_module;
use starlark::values::{Heap, Value};

/// Adds `json` to `builder`.
pub(crate) fn builtins(builder: &mut GlobalsBuilder) {
    builder.namespace("json", json);
}

#[starlark_module]
fn json(builder: &mut GlobalsBuilder) {
    /// `x` as compact JSON text.
    fn encode(#[starlark(require = pos)] x: Value) -> starlark::Result<String> {
        crate::budget::encode(x)
    }

    /// The value the JSON text `x` holds.
    fn decode<'v>(
        #[starlark(require = pos)] x: &str,
        heap: Heap<'v>,
    ) -> starlark::Result<Value<'v>> {
        crate::budget::parsable(x.len())?;
        let value: serde_json::Value = serde_json::from_str(x)
            .map_err(|error| starlark::Error::new_other(Undecodable(error.to_string())))?;
        Ok(heap.alloc(value))
    }
}

/// Text `json.decode` cannot read.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct Undecodable(String);
