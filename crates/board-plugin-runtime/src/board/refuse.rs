//! The top-level `refuse` builtin for Starlark plugin code.

use serde_json::Value as Json;
use starlark::environment::GlobalsBuilder;
use starlark::eval::Evaluator;
use starlark::starlark_module;
use starlark::values::Value;
use starlark::values::none::{NoneOr, NoneType};

use super::{json_of, misused};
use crate::run::host;
use crate::serve::{Bridge, Ended, Refusal};

#[starlark_module]
pub(super) fn refusing(builder: &mut GlobalsBuilder) {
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
