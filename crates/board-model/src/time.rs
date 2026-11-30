//! The times Board writes and reads: RFC 3339 text and the instants it
//! names, and the wall times of a named time zone.

use std::time::{SystemTime, UNIX_EPOCH};

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::{AmbiguousOffset, TimeZone};

/// `time` as a jiff timestamp. A time before 1970 is the epoch and a time
/// after jiff's last timestamp is that timestamp.
fn clamped(time: SystemTime) -> Timestamp {
    match Timestamp::try_from(time) {
        Ok(at) => at.max(Timestamp::UNIX_EPOCH),
        Err(_) if time < UNIX_EPOCH => Timestamp::UNIX_EPOCH,
        Err(_) => Timestamp::MAX,
    }
}

/// `time` as RFC 3339 in UTC to the microsecond, such as
/// `2026-10-30T22:44:54.102864Z`. Every time from 1970 to 9999 has the same
/// width, so text order is time order.
pub fn utc(time: SystemTime) -> String {
    format!("{:.6}", clamped(time))
}

/// `time` as RFC 3339 in UTC to the second, such as `2026-11-01T09:00:00Z`.
pub fn utc_seconds(time: SystemTime) -> String {
    format!("{:.0}", clamped(time))
}

/// The moment an RFC 3339 `text` names, at any offset, or none when `text` is
/// no time.
pub fn moment(text: &str) -> Option<SystemTime> {
    text.parse::<Timestamp>().ok().map(SystemTime::from)
}

/// A wall-clock date and time to the second, in no zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wall {
    pub year: i16,
    pub month: i8,
    pub day: i8,
    pub hour: i8,
    pub minute: i8,
    pub second: i8,
}

/// Where a [`Wall`] time falls in a zone, as Unix seconds: once, twice
/// where the clock goes back (earlier first), or nowhere where it jumps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placed {
    Once(i64),
    Twice(i64, i64),
    Skipped,
}

/// A time zone from the IANA database, such as `Europe/London`.
#[derive(Clone, Debug)]
pub struct Zone(TimeZone);

impl Zone {
    /// The zone the IANA database names `name`, or none.
    pub fn named(name: &str) -> Option<Self> {
        TimeZone::get(name).ok().map(Self)
    }

    /// The IANA name of this machine's zone, or none when the machine names
    /// none the database knows.
    pub fn system_name() -> Option<String> {
        let zone = TimeZone::try_system().ok()?;
        zone.iana_name().map(str::to_owned)
    }

    /// The wall time at Unix second `second` in this zone, and its weekday
    /// counted from Sunday as 0; none outside the years jiff reads.
    pub fn wall(&self, second: i64) -> Option<(Wall, u8)> {
        let at = Timestamp::from_second(second)
            .ok()?
            .to_zoned(self.0.clone());
        let wall = Wall {
            year: at.year(),
            month: at.month(),
            day: at.day(),
            hour: at.hour(),
            minute: at.minute(),
            second: at.second(),
        };
        Some((
            wall,
            u8::try_from(at.weekday().to_sunday_zero_offset()).ok()?,
        ))
    }

    /// Where `wall` falls in this zone, or none when it is no real date
    /// and time.
    pub fn place(&self, wall: Wall) -> Option<Placed> {
        let Wall {
            year,
            month,
            day,
            hour,
            minute,
            second,
        } = wall;
        let civil = DateTime::new(year, month, day, hour, minute, second, 0).ok()?;
        let ambiguous = self.0.to_ambiguous_zoned(civil);
        let seconds =
            |zoned: Result<jiff::Zoned, jiff::Error>| Some(zoned.ok()?.timestamp().as_second());
        Some(match ambiguous.offset() {
            AmbiguousOffset::Unambiguous { .. } => Placed::Once(seconds(ambiguous.unambiguous())?),
            AmbiguousOffset::Fold { .. } => Placed::Twice(
                seconds(ambiguous.clone().earlier())?,
                seconds(ambiguous.later())?,
            ),
            AmbiguousOffset::Gap { .. } => Placed::Skipped,
        })
    }
}

#[cfg(test)]
mod tests;
