//! The `time` builtins (docs/plugins/starlark.md, Builtins): moments as
//! Unix seconds, durations, dates, and the slots of a cron read in an IANA
//! zone. croner finds a cron's matches over wall times that board-model
//! reads from jiff's zone database, so a slot keeps its wall time across a
//! change of daylight saving.

use std::cmp::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use board_model::{Placed, Wall, Zone, moment};
use croner::parser::{CronParser, Seconds, Year};
use croner::{
    CivilDate, CivilDateTime, CivilTime, Cron, CronDateTime, CronError, Resolution, Weekday,
};
use serde_json::{Value as Json, json};
use starlark::environment::GlobalsBuilder;
use starlark::eval::Evaluator;
use starlark::starlark_module;
use starlark::values::Value;
use starlark::values::none::NoneOr;

/// Adds the `time` namespace to `builder`.
pub(crate) fn builtins(builder: &mut GlobalsBuilder) {
    builder.namespace("time", time);
}

/// The slots of a cron in a zone.
#[derive(Debug)]
pub(crate) struct Slots {
    cron: Cron,
    zone: Zone,
}

/// Why a cron and zone cannot be read: the field, `cron` or `tz`, whether
/// the cron is well formed but never matches, and why.
#[derive(Debug)]
pub(crate) struct Bad {
    pub(crate) field: &'static str,
    pub(crate) never: bool,
    pub(crate) why: String,
}

/// 2000-01-01T00:00:00Z, from which a cron is searched for a first match.
/// A five-field cron that ever matches does so within 28 years of any
/// moment, as the calendar repeats itself every 28 years until 2100.
const SEARCH_FROM: i64 = 946_684_800;

impl Slots {
    /// The five-field cron `expression` read in the zone `tz`. A cron that
    /// never matches, such as `0 9 31 2 *`, is refused.
    pub(crate) fn cron(expression: &str, tz: &str) -> Result<Self, Bad> {
        let bad = |field, why| Bad {
            field,
            never: false,
            why,
        };
        let zone = Zone::named(tz).ok_or_else(|| {
            bad(
                "tz",
                format!("{tz:?} is no time zone the IANA database names, such as Europe/London"),
            )
        })?;
        let parser = CronParser::builder()
            .seconds(Seconds::Disallowed)
            .year(Year::Disallowed)
            .build();
        let cron = parser.parse(expression).map_err(|error| {
            bad(
                "cron",
                format!(
                    "{expression:?} is no cron expression of five fields, such as `0 9 * * 1-5`: {error}"
                ),
            )
        })?;
        let start = Moment::new(&zone, SEARCH_FROM);
        if start.is_none_or(|start| cron.find_next_occurrence(&start, true).is_err()) {
            return Err(Bad {
                never: true,
                ..bad(
                    "cron",
                    format!("{expression:?} matches no date, so the schedule would never be due"),
                )
            });
        }
        Ok(Self { cron, zone })
    }

    /// The latest slot at or before `at`, or none before the first.
    pub(crate) fn latest(&self, at: i64) -> Option<i64> {
        let start = Moment::new(&self.zone, at)?;
        let found = self.cron.find_previous_occurrence(&start, true).ok()?;
        Some(found.second)
    }
}

/// The Unix second of an RFC 3339 `text`, or none.
pub(crate) fn instant(text: &str) -> Option<i64> {
    moment(text).map(second)
}

/// The Unix second of `time`; a time before 1970 is negative.
fn second(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_secs()).unwrap_or(i64::MAX),
        Err(before) => -i64::try_from(before.duration().as_secs()).unwrap_or(i64::MAX),
    }
}

/// Unix second `second` as RFC 3339 in UTC to the second; a second before
/// 1970 is the epoch.
fn utc(second: i64) -> String {
    let time =
        u64::try_from(second).map_or(UNIX_EPOCH, |after| UNIX_EPOCH + Duration::from_secs(after));
    board_model::utc_seconds(time)
}

/// The seconds a `Duration` shape's text names: the sum of its units, each
/// a number from 1 with no leading zero and `w`, `d`, `h`, `m` or `s`; none
/// for any other text. The grammar is the shape's pattern, so a small
/// reader here does what a crate would.
pub(crate) fn seconds(text: &str) -> Option<i64> {
    let mut total: i64 = 0;
    let mut number = String::new();
    for character in text.chars() {
        if character.is_ascii_digit() {
            if number.is_empty() && character == '0' {
                return None;
            }
            number.push(character);
            continue;
        }
        let unit = match character {
            'w' => 604_800,
            'd' => 86_400,
            'h' => 3_600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        let count: i64 = number.parse().ok()?;
        total = total.checked_add(count.checked_mul(unit)?)?;
        number.clear();
    }
    (number.is_empty() && total > 0).then_some(total)
}

/// The date `YYYY-MM-DD` at `second`, `offset` seconds east of UTC.
fn date(second: i64, offset: i64) -> Option<String> {
    let utc = Zone::named("UTC")?;
    let (wall, _) = utc.wall(second.checked_add(offset)?)?;
    Some(format!(
        "{:04}-{:02}-{:02}",
        wall.year, wall.month, wall.day
    ))
}

/// `value` on the run's frozen heap.
fn frozen<'v>(eval: &Evaluator<'v, '_, '_>, value: &Json) -> Value<'v> {
    eval.frozen_heap().alloc(value).to_value()
}

#[starlark_module]
fn time(builder: &mut GlobalsBuilder) {
    /// The Unix second an RFC 3339 `text` names, at any offset, or None.
    fn moment(#[starlark(require = pos)] text: &str) -> starlark::Result<NoneOr<i64>> {
        Ok(NoneOr::from_option(instant(text)))
    }

    /// The Unix second `at` as RFC 3339 in UTC to the second.
    fn utc(#[starlark(require = pos)] at: i64) -> starlark::Result<String> {
        Ok(utc(at))
    }

    /// The seconds a duration such as `30m` or `1h30m` names, or None.
    fn duration(#[starlark(require = pos)] text: &str) -> starlark::Result<NoneOr<i64>> {
        Ok(NoneOr::from_option(seconds(text)))
    }

    /// The date `YYYY-MM-DD` at the Unix second `at`, `utc_offset` seconds
    /// east of UTC, or None outside the years Board reads.
    fn date(
        #[starlark(require = pos)] at: i64,
        #[starlark(require = named, default = 0)] utc_offset: i64,
    ) -> starlark::Result<NoneOr<String>> {
        Ok(NoneOr::from_option(date(at, utc_offset)))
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
    ) -> starlark::Result<NoneOr<i64>> {
        let read = cron.to_json_value().ok().and_then(|cron| {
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

/// One moment in a zone, with its wall time and weekday, as croner walks
/// them.
#[derive(Clone, Debug)]
struct Moment<'a> {
    zone: &'a Zone,
    second: i64,
    wall: Wall,
    weekday: u8,
}

impl<'a> Moment<'a> {
    fn new(zone: &'a Zone, second: i64) -> Option<Self> {
        let (wall, weekday) = zone.wall(second)?;
        Some(Self {
            zone,
            second,
            wall,
            weekday,
        })
    }
}

impl CronDateTime for Moment<'_> {
    fn to_civil(&self) -> CivilDateTime {
        let Wall {
            year,
            month,
            day,
            hour,
            minute,
            second,
        } = self.wall;
        let part = |value: i8| u32::try_from(value).unwrap_or(0);
        CivilDateTime::new(
            CivilDate::from_parts_unchecked(i32::from(year), part(month), part(day)),
            CivilTime::from_parts_unchecked(part(hour), part(minute), part(second)),
        )
    }

    fn civil_weekday(&self) -> Weekday {
        Weekday::from_days_from_sunday(u32::from(self.weekday))
    }

    fn resolve_civil(&self, civil: CivilDateTime) -> Result<Resolution<Self>, CronError> {
        let part = |value: u32| i8::try_from(value).map_err(|_| CronError::InvalidDate);
        let wall = Wall {
            year: i16::try_from(civil.year()).map_err(|_| CronError::InvalidDate)?,
            month: part(civil.month())?,
            day: part(civil.day())?,
            hour: part(civil.hour())?,
            minute: part(civil.minute())?,
            second: part(civil.second())?,
        };
        let at = |second| Moment::new(self.zone, second).ok_or(CronError::InvalidTime);
        Ok(match self.zone.place(wall).ok_or(CronError::InvalidDate)? {
            Placed::Once(second) => Resolution::Single(at(second)?),
            Placed::Twice(earlier, later) => Resolution::Ambiguous(at(earlier)?, at(later)?),
            Placed::Skipped => Resolution::Gap,
        })
    }

    fn checked_add_seconds(&self, seconds: i64) -> Option<Self> {
        Moment::new(self.zone, self.second.checked_add(seconds)?)
    }

    fn cmp_instant(&self, other: &Self) -> Ordering {
        self.second.cmp(&other.second)
    }
}

#[cfg(test)]
mod tests;
