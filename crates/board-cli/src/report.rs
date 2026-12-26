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

/// Whether this run gave the note that it builds the index from nothing.
static BUILDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Gives at once, and only once a run, the note that the run builds a
/// board's index from nothing over `tracked` files, before the work.
pub(crate) fn building(tracked: u32) {
    if !BUILDING.swap(true, std::sync::atomic::Ordering::Relaxed) {
        let note = format!(
            "note: building this board's index from nothing ({} tracked files); this can take a minute or more, and later runs reuse it\n",
            grouped(tracked)
        );
        emit(&Output::default().noted(&note));
    }
}

/// `count` with a comma between each group of three digits, such as 55,194.
pub(crate) fn grouped(count: u32) -> String {
    let digits = count.to_string();
    let mut text = String::new();
    for (at, digit) in digits.char_indices() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// Whether this run's output went straight to stdout as a stream, so its
/// [`Output`] holds no stdout to count.
static STREAMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `board self runs export`, which prints each record of the usage log to
/// stdout as it reads it, through crumbkit's stream, and returns an
/// [`Output`] with nothing more to print and the stream's exit code.
///
/// Glue: crumbkit-usage prints the export only to the process's stdout, so
/// this module, the owner of stdout, runs it.
pub(crate) fn export(view: crumbkit::Run, args: &crumbkit_usage::SelfRunsExport) -> Output {
    STREAMED.store(true, std::sync::atomic::Ordering::Relaxed);
    let exited = crumbkit_usage::export(view, args);
    let code = (0..=u8::MAX)
        .find(|code| std::process::ExitCode::from(*code) == exited)
        .unwrap_or(1);
    Output {
        code,
        ..Output::default()
    }
}

/// The bytes `output` printed to stdout, for the usage log, or none when
/// a stream printed them and they were not counted.
pub(crate) fn stdout_bytes(output: &Output) -> Option<u64> {
    if STREAMED.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    u64::try_from(output.stdout.len()).ok()
}
