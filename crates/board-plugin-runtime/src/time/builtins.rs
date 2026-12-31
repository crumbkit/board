//! The `time` namespace, as `starlark_module` builds it from the functions in
//! the parent module.

use serde_json::{Value as Json, json};
use starlark::environment::GlobalsBuilder;
use starlark::eval::Evaluator;
use starlark::starlark_module;
use starlark::values::none::NoneOr;
use starlark::values::{Heap, Value};

use super::Slots;

/// `value` on the run's frozen heap.
fn frozen<'v>(eval: &Evaluator<'v, '_, '_>, value: &Json) -> Value<'v> {
    eval.frozen_heap().alloc(value).to_value()
}

#[starlark_module]
pub(super) fn time(builder: &mut GlobalsBuilder) {
    /// The Unix second an RFC 3339 `text` names, at any offset, or None.
    fn moment(#[starlark(require = pos)] text: &str) -> starlark::Result<NoneOr<i64>> {
        Ok(NoneOr::from_option(super::instant(text)))
    }

    /// The Unix second `at` as RFC 3339 in UTC to the second.
    fn utc(#[starlark(require = pos)] at: i64) -> starlark::Result<String> {
        Ok(super::utc(at))
    }

    /// The seconds a duration such as `30m` or `1h30m` names, or None.
    fn duration(#[starlark(require = pos)] text: &str) -> starlark::Result<NoneOr<i64>> {
        Ok(NoneOr::from_option(super::seconds(text)))
    }

    /// The date `YYYY-MM-DD` at the Unix second `at`, `utc_offset` seconds
    /// east of UTC, or None outside the years Board reads.
    fn date(
        #[starlark(require = pos)] at: i64,
        #[starlark(require = named, default = 0)] utc_offset: i64,
    ) -> starlark::Result<NoneOr<String>> {
        Ok(NoneOr::from_option(super::date(at, utc_offset)))
    }

    /// `(cron, None)` for a five-field `expression` read in the IANA zone
    /// `tz`, where `cron` is `{"cron": expression, "tz": tz}` for
    /// `time.latest`, or `(None, error)` with the `field` at fault, `cron`
    /// or `tz`, `never` when the cron is well formed but matches no date,
    /// and `message`.
    fn cron<'v>(
        #[starlark(require = pos)] expression: &str,
        #[starlark(require = pos)] tz: &str,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<Value<'v>> {
        let pair = match Slots::cron(expression, tz) {
            Ok(_) => json!([{"cron": expression, "tz": tz}, null]),
            Err(bad) => json!([null, {"field": bad.field, "never": bad.never, "message": bad.why}]),
        };
        let (cron, error) = (frozen(eval, &pair[0]), frozen(eval, &pair[1]));
        Ok(eval.heap().alloc((cron, error)))
    }

    /// The latest slot at or before the Unix second `at` of a `cron` that
    /// `time.cron` read, or None before its first.
    fn latest<'v>(
        #[starlark(require = pos)] cron: Value<'v>,
        #[starlark(require = pos)] at: i64,
        heap: Heap<'v>,
    ) -> starlark::Result<NoneOr<i64>> {
        // Measured first, so a deep or huge value is refused before it is
        // converted.
        let read = crate::budget::json_value(cron, heap)?
            .ok()
            .and_then(|cron| {
                let expression = cron.get("cron")?.as_str()?.to_owned();
                let tz = cron.get("tz")?.as_str()?.to_owned();
                Slots::cron(&expression, &tz).ok()
            });
        let Some(slots) = read else {
            return Err(starlark::Error::new_other(NotCron));
        };
        Ok(NoneOr::from_option(slots.latest(at)))
    }
}

/// `time.latest` given what `time.cron` did not return.
#[derive(Debug, thiserror::Error)]
#[error(
    "time.latest takes a cron that time.cron returned, such as time.cron('0 9 * * *', 'UTC')[0]"
)]
struct NotCron;
