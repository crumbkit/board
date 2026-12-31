//! What one run recorded, which the tests read.

/// What one run recorded: the logical path it started in and the trace of
/// the board it opened, or of the plugin manifests `board commands` and
/// `board schemas` read.
#[derive(Debug, Default)]
pub struct Traced {
    pub prefix: Option<String>,
    pub trace: board_ops::Trace,
}
