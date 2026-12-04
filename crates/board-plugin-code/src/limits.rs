use std::time::Duration;

/// The longest deadline a capability's `timeout` can ask for.
pub const MAX_DEADLINE: Duration = Duration::from_secs(30);

/// What one call of plugin code may use. [`Limits::default`] holds the
/// plan's values; a capability's `timeout` raises the deadline through
/// [`Limits::with_timeout`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Bytes the Starlark heap and the buffers the cap patch checks may hold.
    pub heap_bytes: usize,
    /// How long evaluation may run, the module and the function together.
    pub deadline: Duration,
    /// How long the whole call may take, the host's answers to the
    /// builtins included, so code that asks the host many times still ends.
    pub wall: Duration,
    /// Bytes of source.
    pub source_bytes: usize,
    /// Bytes of host data, such as records, handed to the code. The host
    /// builtins enforce it.
    pub host_data_bytes: usize,
    /// Writes the code may queue. The host builtins enforce it.
    pub queued_writes: usize,
    /// Bytes of the returned output, as compact JSON.
    pub output_bytes: usize,
    /// Starlark call frames.
    pub stack_frames: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            heap_bytes: 64 << 20,
            deadline: Duration::from_secs(2),
            wall: MAX_DEADLINE,
            source_bytes: 256 << 10,
            host_data_bytes: 32 << 20,
            queued_writes: 1_000,
            output_bytes: 16 << 20,
            stack_frames: 200,
        }
    }
}

impl Limits {
    /// These limits with the deadline a capability's `timeout` asks for. A
    /// timeout below the default deadline keeps the default, and one above
    /// [`MAX_DEADLINE`] gets [`MAX_DEADLINE`].
    #[must_use]
    pub fn with_timeout(self, timeout: Duration) -> Self {
        let deadline = timeout.clamp(Self::default().deadline, MAX_DEADLINE);
        Self { deadline, ..self }
    }
}
