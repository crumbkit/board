#![doc = include_str!("../README.md")]

mod get;
mod put;
mod report;

/// The crate that holds the failure types, so a program that also depends
/// on crumbkit-client can name the same copy of them.
pub use crumbkit_client;
pub use crumbkit_client::failure::{
    Excerpt, Failure, FieldValue, Label, Recovery, Related, Severity,
};
pub use get::{Content, File};
pub use put::v2 as put_report_v2;
pub use put::{
    BatchLine, Dropped, Fault, Location, Pointer, PutReport, Removed, Warning, Write, WriteWarning,
};
pub use report::{Data, FailureSchema, Printed, Report};
