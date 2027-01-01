//! The one owner of child processes and of signal handling (STANDARDS.md 7):
//! a process a built-in plugin or scanner starts (such as git, gh, gitleaks
//! or an agent) with a deadline and bounded output, through crumbkit-process.

use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use crumbkit_process::{
    Capture, Escalation, Input, Outcome, RunError, RunOptions, Signal, Status, StopReason,
    Zeroizing,
};

/// How long a child has to exit after SIGTERM before Board kills it.
const GRACE: Duration = Duration::from_secs(1);
/// The most stdout Board reads.
const STDOUT: usize = 16 * 1024 * 1024;
/// How much of the end of stderr Board keeps.
const STDERR: usize = 64 * 1024;

/// Runs `cleanup` when Board gets SIGINT, SIGTERM or SIGHUP, whether or not
/// a child runs: after the child groups, if any, are stopped and before
/// Board stops as the signal would have. A signal ignored when Board started
/// stays ignored and runs nothing. Each function is kept once. It starts
/// the thread that forwards those signals, if it has not started, and fails
/// when the thread cannot start.
#[cfg(unix)]
#[expect(
    clippy::disallowed_methods,
    reason = "board-plugin's process module owns signal handling"
)]
pub fn clean_up_on_signals(cleanup: fn()) -> io::Result<()> {
    crumbkit_process::forward::clean_up(cleanup);
    forward_signals()
}

/// Starts this run's usage log (docs/architecture/usage-log.md) and returns
/// the guard that writes its line when it drops. The line's writer is the
/// first clean-up of the thread that forwards signals, which starts here,
/// so a run that SIGINT, SIGTERM or SIGHUP ends writes its line marked
/// interrupted, whether or not a child runs. A signal ignored when Board
/// started, as SIGHUP under nohup, stays ignored. A thread that cannot start
/// leaves the line to the guard, which writes it when the run ends. With
/// the log off, nothing starts.
#[cfg(unix)]
pub fn start_usage_log() -> crumbkit_usage::Log {
    crumbkit_usage::start_under(|write| {
        let _ = clean_up_on_signals(write);
    })
}

/// Starts this run's usage log, whose own thread writes the line when a
/// signal ends the run.
#[cfg(not(unix))]
pub fn start_usage_log() -> crumbkit_usage::Log {
    crumbkit_usage::start()
}

/// Starts the thread that forwards SIGINT, SIGTERM and SIGHUP to every
/// child group, if it has not started.
#[cfg(unix)]
#[expect(
    clippy::disallowed_methods,
    reason = "board-plugin's process module owns signal handling"
)]
fn forward_signals() -> io::Result<()> {
    crumbkit_process::forward::install()
}

/// A process to start: its program, found on the environment's `PATH`, its
/// arguments, the directory it runs in, what it reads on stdin, and how
/// long it may run.
#[derive(Clone, Copy, Debug)]
pub struct Process<'a> {
    pub program: &'a str,
    pub arguments: &'a [String],
    pub directory: &'a Path,
    pub input: &'a [u8],
    pub deadline: Duration,
}

/// A process that exited: its exit code, `None` after a signal, and what it
/// wrote. Stdout is whole; stderr keeps its last 64 KiB.
#[derive(Debug)]
pub struct Exited {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// A process that could not start, or was stopped.
#[derive(Debug, thiserror::Error)]
pub enum ProcessError {
    #[error("{source}")]
    NotStarted { source: io::Error },
    /// It ran past its deadline, and its group was stopped.
    #[error("it ran past its deadline and was stopped")]
    Timeout { stderr: Vec<u8> },
    /// It wrote more than 16 MiB to stdout, and its group was stopped.
    #[error("it wrote more than {limit} bytes to stdout and was stopped")]
    TooLarge { limit: usize, stderr: Vec<u8> },
}

/// Runs `process` with only `environment`, as the leader of its own process
/// group. Every process still in the group is killed when the process
/// exits, even while one of them holds its output open, past its deadline,
/// past 16 MiB of stdout, or when Board gets SIGINT, SIGTERM or SIGHUP. A
/// process that left the group, as `setsid` does, is not killed, and a pipe
/// it holds keeps the run for at most a second after the child exits, which
/// can end the run up to a second past its deadline.
pub fn run(
    process: &Process<'_>,
    environment: &[(String, OsString)],
) -> Result<Exited, ProcessError> {
    run_within(process, environment, STDOUT, STDERR)
}

/// [`run`], reading at most `stdout` bytes of stdout and keeping the last
/// `stderr` bytes of stderr.
fn run_within(
    process: &Process<'_>,
    environment: &[(String, OsString)],
    stdout: usize,
    stderr: usize,
) -> Result<Exited, ProcessError> {
    #[cfg(unix)]
    if let Err(source) = forward_signals() {
        return Err(ProcessError::NotStarted { source });
    }
    let settings = RunOptions::new()
        .stdin(Input::Bytes(Zeroizing::new(process.input.to_vec())))
        .stdout(Capture::whole(stdout))
        .stderr(Capture::tail(stderr))
        .deadline(Instant::now() + process.deadline)
        .escalation(Escalation::default().step(Signal::Terminate, GRACE))
        .scope(crumbkit_process::Scope::Group);
    let command = command(
        Path::new(process.program),
        process.arguments,
        process.directory,
        environment,
    );
    let finished = match crumbkit_process::run(command, &settings) {
        Ok(finished) => finished,
        Err(RunError::Start(source) | RunError::Run(source)) => {
            return Err(ProcessError::NotStarted { source });
        }
        Err(other) => {
            return Err(ProcessError::NotStarted {
                source: io::Error::other(other),
            });
        }
    };
    let outcome = finished.outcome();
    // A child can exit before the reader sees its stdout pass the bound, so
    // the kept stdout decides, not only the exit.
    let too_large = finished.stdout().over_limit();
    let (captured_stdout, captured_stderr) = finished.into_output();
    let (captured_stdout, captured_stderr) =
        (captured_stdout.into_bytes(), captured_stderr.into_bytes());
    match outcome {
        Outcome::Stopped(StopReason::OverLimit) => Err(ProcessError::TooLarge {
            limit: stdout,
            stderr: captured_stderr,
        }),
        _ if too_large => Err(ProcessError::TooLarge {
            limit: stdout,
            stderr: captured_stderr,
        }),
        Outcome::Ended(Status::Code(code)) => Ok(Exited {
            code: Some(code),
            stdout: captured_stdout,
            stderr: captured_stderr,
        }),
        Outcome::Ended(Status::Signal(_)) => Ok(Exited {
            code: None,
            stdout: captured_stdout,
            stderr: captured_stderr,
        }),
        Outcome::TimedOut => Err(ProcessError::Timeout {
            stderr: captured_stderr,
        }),
        // Board gives the run no cancel, so only a later crumbkit-process
        // can end it another way.
        _ => Err(ProcessError::NotStarted {
            source: io::Error::other("the child ended in a way board does not know"),
        }),
    }
}

/// The command that starts `program` with `arguments` in `directory` with
/// only `environment`.
#[expect(
    clippy::disallowed_methods,
    reason = "board-plugin owns child processes"
)]
fn command(
    program: &Path,
    arguments: &[String],
    directory: &Path,
    environment: &[(String, OsString)],
) -> Command {
    let mut command = Command::new(program);
    command
        .args(arguments)
        .current_dir(directory)
        .env_clear()
        .envs(environment.iter().map(|(key, value)| (key, value)));
    command
}

#[cfg(test)]
#[cfg(unix)]
mod tests;
