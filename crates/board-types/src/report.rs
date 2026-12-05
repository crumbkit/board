//! The envelope every `board --json` report prints, and the failure
//! document `board/failure/v1`, in the shape crumbkit prints them.

use crumbkit_client::failure::Failure;
use serde::de;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The data of a report, which names the report's `schema`.
pub trait Data {
    /// The report's id, such as `board/put-report/v2`.
    const SCHEMA: &'static str;
}

/// A report: its `schema`, its `data`, the `failures` of the keys that did
/// not work, and `dry_run` when the run changed nothing. A listing's
/// `total`, `truncated` and `summary` are not read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Report<D> {
    pub schema: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    pub data: D,
    /// The failures, when the report lists them. A command that takes
    /// several keys lists them even when there are none, as `[]`; others
    /// leave the field out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failures: Option<Vec<Failure>>,
}

/// What one run printed: the report of `D`, or the failure document,
/// told apart by `schema`. Reading one refuses any schema other than
/// `D`'s and `board/failure/v1`, naming the one it found, unless `data`
/// is refused first.
#[derive(Clone, Debug, PartialEq)]
pub enum Printed<D> {
    Report(Report<D>),
    Failure(Box<Failure>),
}

/// The id of Board's failure document. It is a trait because Rust allows
/// no inherent impl on `Failure`, which crumbkit-client defines.
pub trait FailureSchema {
    /// The failure document's id.
    const SCHEMA: &'static str;
}

impl FailureSchema for Failure {
    const SCHEMA: &'static str = "board/failure/v1";
}

/// The failure document as printed: `schema`, then the failure's fields.
#[derive(Serialize)]
struct Schemed<'a> {
    schema: &'static str,
    #[serde(flatten)]
    failure: &'a Failure,
}

/// A printed document's fields, before its `schema` says which it is.
#[derive(Deserialize)]
struct Either<D> {
    schema: String,
    #[serde(default)]
    dry_run: bool,
    data: Option<D>,
    #[serde(default)]
    failures: Option<Vec<Failure>>,
    /// The failure the other fields make, if they make one.
    #[serde(flatten)]
    failure: Option<Failure>,
}

impl<D: Serialize> Serialize for Printed<D> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Report(report) => report.serialize(serializer),
            Self::Failure(failure) => Schemed {
                schema: Failure::SCHEMA,
                failure: failure.as_ref(),
            }
            .serialize(serializer),
        }
    }
}

impl<'de, D: Data + Deserialize<'de>> Deserialize<'de> for Printed<D> {
    fn deserialize<De: Deserializer<'de>>(deserializer: De) -> Result<Self, De::Error> {
        let Either {
            schema,
            dry_run,
            data,
            failures,
            failure,
        } = Either::deserialize(deserializer)?;
        if schema == Failure::SCHEMA {
            failure
                .map(|failure| Printed::Failure(Box::new(failure)))
                .ok_or_else(|| {
                    de::Error::custom("the failure document lacks code, message or recovery")
                })
        } else if schema == D::SCHEMA {
            let data = data.ok_or_else(|| de::Error::missing_field("data"))?;
            Ok(Printed::Report(Report {
                schema,
                dry_run,
                data,
                failures,
            }))
        } else {
            Err(de::Error::custom(format!(
                "the document's schema is {schema}, not {} or {}",
                D::SCHEMA,
                Failure::SCHEMA
            )))
        }
    }
}

#[cfg(test)]
mod tests;
