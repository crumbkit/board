#![doc = include_str!("../README.md")]

mod get;
mod put;
mod report;
mod runs;

/// The crate that holds the failure types, so a program that also depends
/// on crumbkit-client can name the same copy of them.
pub use crumbkit_client;
pub use crumbkit_client::failure::{
    Excerpt, Failure, FieldValue, Label, Recovery, Related, Severity,
};
pub use get::{Content, File};
pub use put::{
    BatchLine, Degraded, Dropped, Filled, Location, Pointer, PutReport, Removed, Warning, Write,
};
pub use report::{Data, FailureSchema, Printed, Report};
pub use runs::{
    Actor, CaseResult, Host, Measure, MeasureValue, Outcome, Run, Runner, Scope, Suite, SuiteKind,
    Tag, Typed,
};
