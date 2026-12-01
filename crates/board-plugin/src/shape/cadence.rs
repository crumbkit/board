//! The shapes of a schedule's cadence and the call it names.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

patterned! {
    /// A cron expression of five fields separated by single spaces: minute,
    /// hour, day of the month, month and day of the week, such as
    /// `0 9 * * 1-5`. Only the program that reads it parses the fields.
    Cron = "^\\S+( \\S+){4}$";
    /// A length of time as one or more whole units, each a number from 1
    /// with no leading zero and `w`, `d`, `h`, `m` or `s`, such as `30m` or
    /// `1h30m`.
    Duration = "^([1-9][0-9]*[wdhms])+$";
    /// A time zone as the IANA database names it, such as `Europe/London`
    /// or `UTC`.
    TimeZone = "^[A-Za-z0-9_+-]+(/[A-Za-z0-9_+-]+)*$";
    /// A plugin's capability as `board call` names it, a plugin name and a
    /// capability name joined by `.`, such as `plans.stale`.
    CallName = "^[a-z0-9-]+\\.[a-z0-9-]+$";
}
