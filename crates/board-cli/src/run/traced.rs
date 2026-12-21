//! What one run recorded, which the tests read.

/// What one run recorded: the logical path it started in and the trace of
/// the board it opened, or of the plugin manifests `board commands` and
/// `board schemas` read.
#[derive(Debug, Default)]
pub(crate) struct Traced {
    pub(crate) prefix: Option<String>,
    pub(crate) trace: board_ops::Trace,
}
