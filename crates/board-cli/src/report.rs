//! The one module that writes to stdout and stderr.

use std::io::Write;

use crate::render::warning_line;

/// What one run prints, and its exit code: 0 done, 1 failed, 2 the command
/// line was refused.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Output {
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
    pub(crate) code: u8,
    /// The code of the error reported, if one was.
    pub(crate) error: Option<String>,
    /// Whether Board's credential scan has read every text this output
    /// prints, as a refusal whose faults and text one scan read whole,
    /// with the bytes it printed then, so a run that prints more is
    /// scanned again.
    pub(crate) scanned: Option<Box<(Vec<u8>, Vec<u8>)>>,
}

impl Output {
    /// This output with `note` before what it printed on stderr.
    pub(crate) fn noted(mut self, note: &str) -> Self {
        self.stderr.splice(0..0, note.bytes());
        self
    }

    /// This output, with a warning on stderr for each cache root the run
    /// could not mark as a cache.
    pub(crate) fn warned(mut self) -> Self {
        for unmarked in board_ops::take_unmarked() {
            let code = unmarked.code();
            let hint = code.hint(&board_model::Fields::default());
            self.stderr.extend(
                format!("{}\n", warning_line(&format!("{code}: {unmarked}; {hint}"))).into_bytes(),
            );
        }
        self
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "this module is the binary's one owner of stdout and stderr"
)]
pub(crate) fn emit(output: &Output) {
    // A closed pipe is not an error worth reporting; there is nowhere left
    // to report it.
    let _ = std::io::stdout().lock().write_all(&output.stdout);
    let _ = std::io::stderr().lock().write_all(&output.stderr);
}
