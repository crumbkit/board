#![doc = include_str!("../README.md")]

pub mod failure;
mod get;
mod put;
mod report;
pub mod reported;

pub use failure::{Decimal, Excerpt, Failure, FieldValue, Label, Recovery, Related, Severity};
pub use get::{Content, File};
pub use put::v2 as put_report_v2;
pub use put::{
    BatchLine, Dropped, Location, Pointer, PutReport, Removed, Warning, Write, WriteWarning,
};
pub use report::{Data, FailureSchema, Printed, Report};
