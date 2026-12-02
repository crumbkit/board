//! The slots a cadence names: each match of a cron expression in its zone,
//! each whole interval from a start, or one moment. Times are Unix
//! seconds. croner finds a cron's matches over wall times that board-model
//! reads from jiff's zone database, so a slot keeps its wall time across a
//! change of daylight saving.

use std::cmp::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use board_model::{Placed, Wall, Zone, moment};
use croner::parser::{CronParser, Seconds, Year};
use croner::{
    CivilDate, CivilDateTime, CivilTime, Cron, CronDateTime, CronError, Resolution, Weekday,
};

use crate::records::Cadence;

/// A cadence read and checked.
#[derive(Debug)]
pub(crate) enum Slots {
    Cron { cron: Box<Cron>, zone: Zone },
    Every { from: i64, every: i64 },
    At(i64),
}

/// A cadence field that cannot be read: the code that says so, the
/// field's name, such as `cadence.cron`, and why.
#[derive(Debug)]
pub(crate) struct Bad {
    pub(crate) code: &'static str,
    pub(crate) field: &'static str,
    pub(crate) why: String,
}

fn bad(field: &'static str, why: String) -> Bad {
    Bad {
        code: "schedules::cadence::invalid",
        field,
        why,
    }
}

/// 2000-01-01T00:00:00Z, from which a cron is searched for a first match.
/// A five-field cron that ever matches does so within 28 years of any
/// moment, as the calendar repeats itself every 28 years until 2100.
const SEARCH_FROM: i64 = 946_684_800;

impl Slots {
    /// `cadence` read and checked. A cron needs its zone in `tz`, so every
    /// machine reads the same slots, and a cron that never matches, such as
    /// `0 9 31 2 *`, is refused.
    pub(crate) fn of(cadence: &Cadence) -> Result<Self, Bad> {
        match cadence {
            Cadence {
                cron: Some(cron),
                every: None,
                at: None,
                from: None,
                tz,
            } => {
                let name = tz.as_deref().ok_or_else(|| {
                    bad(
                        "cadence.tz",
                        "a cron schedule names the IANA zone its cron is read in, such as \
                         Europe/London, so every machine reads the same slots"
                            .to_owned(),
                    )
                })?;
                let zone = Zone::named(name).ok_or_else(|| {
                    bad(
                        "cadence.tz",
                        format!("{name:?} is no time zone the IANA database names, such as Europe/London"),
                    )
                })?;
                let parser = CronParser::builder()
                    .seconds(Seconds::Disallowed)
                    .year(Year::Disallowed)
                    .build();
                let parsed = parser.parse(cron).map_err(|error| {
                    bad(
                        "cadence.cron",
                        format!("{cron:?} is no cron expression of five fields, such as `0 9 * * 1-5`: {error}"),
                    )
                })?;
                let start = Moment::new(&zone, SEARCH_FROM);
                if start.is_none_or(|start| parsed.find_next_occurrence(&start, true).is_err()) {
                    return Err(Bad {
                        code: "schedules::cron::never_matches",
                        ..bad(
                            "cadence.cron",
                            format!("{cron:?} matches no date, so the schedule would never be due"),
                        )
                    });
                }
                Ok(Self::Cron {
                    cron: Box::new(parsed),
                    zone,
                })
            }
            Cadence {
                every: Some(every),
                from: Some(from),
                cron: None,
                tz: None,
                at: None,
            } => {
                let every = seconds(every).ok_or_else(|| {
                    bad(
                        "cadence.every",
                        format!("{every:?} is no length of time, such as `30m` or `1h30m`"),
                    )
                })?;
                let from = instant(from).ok_or_else(|| {
                    bad(
                        "cadence.from",
                        format!("{from:?} is no time, such as `2026-12-01T09:00:00Z`"),
                    )
                })?;
                Ok(Self::Every { from, every })
            }
            Cadence {
                at: Some(at),
                cron: None,
                tz: None,
                every: None,
                from: None,
            } => instant(at).map(Self::At).ok_or_else(|| {
                bad(
                    "cadence.at",
                    format!("{at:?} is no time, such as `2026-12-01T09:00:00Z`"),
                )
            }),
            _ => Err(bad(
                "cadence",
                "a cadence is one of cron (with tz), every with from, or at".to_owned(),
            )),
        }
    }

    /// Whether the schedule has one slot only.
    pub(crate) fn one_shot(&self) -> bool {
        matches!(self, Self::At(_))
    }

    /// The latest slot at or before `at`, or none before the first.
    pub(crate) fn latest(&self, at: i64) -> Option<i64> {
        match self {
            Self::Cron { cron, zone } => {
                let start = Moment::new(zone, at)?;
                let found = cron.find_previous_occurrence(&start, true).ok()?;
                Some(found.second)
            }
            Self::Every { from, every } => {
                (at >= *from).then(|| from + (at - from) / every * every)
            }
            Self::At(moment) => (at >= *moment).then_some(*moment),
        }
    }
}

/// The Unix second of an RFC 3339 `text`, or none.
pub(crate) fn instant(text: &str) -> Option<i64> {
    moment(text).map(second)
}

/// The Unix second of `time`; a time before 1970 is negative.
pub(crate) fn second(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_secs()).unwrap_or(i64::MAX),
        Err(before) => -i64::try_from(before.duration().as_secs()).unwrap_or(i64::MAX),
    }
}

/// Unix second `second` as RFC 3339 in UTC to the second; a second before
/// 1970 is the epoch.
pub(crate) fn utc(second: i64) -> String {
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
