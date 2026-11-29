//! The one module that runs the `git` executable: the fetch and push of
//! `board sync` (docs/architecture.md, Writes). git carries credentials,
//! SSH and hosts as the owner set them up; gix reads what it brings.

use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, ExitStatus, Output};
use std::time::{Duration, Instant};

use crumbkit_process::{Capture, Escalation, Outcome, RunError, RunOptions, Signal, Status};

use crate::git::Repository;
use crate::write::sync::SyncError;

/// How long `board sync` may run before Board stops git. It starts before
/// the wait for the board lock and covers every fetch, push and replay. The
/// time a guarded sync's `before_push` takes is not counted.
pub const GIT_DEADLINE: Duration = Duration::from_mins(1);

/// How long git has to exit after SIGTERM, such as to remove its lock
/// files, before Board kills its group.
const GRACE: Duration = Duration::from_secs(1);
/// The most stdout Board keeps of one git run.
const STDOUT: usize = 16 * 1024 * 1024;
/// How much of the end of git's stderr Board keeps.
const STDERR: usize = 64 * 1024;

/// How long one sync may run, from when it was made: every fetch and push
/// it starts shares it. Time spent in a guard's `before_push` is not
/// counted, because the sync moves the deadline later by that time.
#[derive(Clone, Copy, Debug)]
pub struct Deadline {
    started: Instant,
    pub(crate) given: Duration,
}

impl Deadline {
    /// A deadline `given` from now.
    pub fn after(given: Duration) -> Self {
        Self {
            started: Instant::now(),
            given,
        }
    }

    /// Moves the deadline `spent` later, so time spent outside the sync,
    /// such as in a guard's check before a push, is not charged to it.
    pub(crate) fn excluding(&mut self, spent: Duration) {
        self.started += spent;
    }

    /// The time left, zero once it has passed.
    pub fn left(&self) -> Duration {
        self.given.saturating_sub(self.started.elapsed())
    }
}

/// The remote branch that the branch HEAD is on follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    /// The remote's name, such as `origin`.
    pub remote: String,
    /// The branch on the remote, such as `main`.
    pub branch: String,
    /// The ref here that tracks it, such as `refs/remotes/origin/main`.
    pub(crate) tracking: String,
}

/// How git reaches a remote over ssh, as `GIT_SSH_COMMAND` gives it: the
/// owner's command with `-o BatchMode=yes` added, so ssh asks for no
/// passphrase or host key. git runs in a process group of its own, where a
/// prompt would stop it until the deadline, so a sync that needs one fails
/// at once instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ssh(pub(crate) String);

impl Repository {
    /// The ssh command git would run, as git chooses it: `GIT_SSH_COMMAND`
    /// or `core.sshCommand`, then `GIT_SSH`, then `ssh`, with `BatchMode`
    /// added unless `ssh.variant`, or the program's name, says it is not
    /// OpenSSH. gix reads the variables through git's config, as git does.
    pub(crate) fn ssh(&self) -> Ssh {
        let config = self.git().config_snapshot();
        let shell = |key: &str| config.string(key).map(|value| value.to_string());
        let command = (shell("core.sshCommand").filter(|command| !command.is_empty()))
            .or_else(|| {
                shell("gitoxide.ssh.commandWithoutShellFallback")
                    .filter(|program| !program.is_empty())
                    .map(|program| format!("'{}'", program.replace('\'', "'\\''")))
            })
            .unwrap_or_else(|| "ssh".to_owned());
        let variant = shell("ssh.variant").unwrap_or_default().to_lowercase();
        let program = command.split_whitespace().next().unwrap_or_default();
        let name = program
            .trim_matches(['\'', '"'])
            .rsplit('/')
            .next()
            .unwrap_or_default();
        let openssh = match variant.as_str() {
            "" | "auto" => !["plink", "putty", "tortoiseplink"]
                .iter()
                .any(|other| name.to_lowercase().starts_with(other)),
            other => other == "ssh",
        };
        if openssh {
            Ssh(format!("{command} -o BatchMode=yes"))
        } else {
            Ssh(command)
        }
    }
}

/// What a push did: moved the remote branch, or was refused by the remote
/// with the reason git printed, such as `[rejected] (fetch first)`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Pushed {
    Done,
    Rejected(String),
}

/// Fetches `upstream`'s branch in `workdir` into its tracking ref, checking
/// the objects it brings.
pub(crate) fn fetch(
    workdir: &Path,
    upstream: &Upstream,
    ssh: &Ssh,
    deadline: Deadline,
) -> Result<(), SyncError> {
    let arguments = fetch_arguments(upstream);
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let output = run(workdir, &arguments, "fetch", upstream, ssh, deadline)?;
    if output.status.success() {
        return Ok(());
    }
    Err(failed("fetch", upstream, &output))
}

/// git's arguments for [`fetch`]. The `+` lets the fetch move only the
/// remote-tracking ref, which a rewritten remote moves backwards; the
/// rewound refusal then puts it back.
fn fetch_arguments(upstream: &Upstream) -> Vec<String> {
    let refspec = format!("+refs/heads/{}:{}", upstream.branch, upstream.tracking);
    ["-c", "fetch.fsckObjects=true", "fetch", "--quiet", "--"]
        .into_iter()
        .map(str::to_owned)
        .chain([upstream.remote.clone(), refspec])
        .collect()
}

/// git's arguments for [`push`]: atomic, never forced.
fn push_arguments(upstream: &Upstream, commit: &str) -> Vec<String> {
    let refspec = format!("{commit}:refs/heads/{}", upstream.branch);
    ["push", "--atomic", "--porcelain", "--quiet", "--"]
        .into_iter()
        .map(str::to_owned)
        .chain([upstream.remote.clone(), refspec])
        .collect()
}

/// Whether the remote answered that it has no branch `upstream.branch`:
/// `git ls-remote --exit-code` exits 2 for that. Any other exit is `false`,
/// so the caller keeps the fetch's own failure.
pub(crate) fn lacks_branch(
    workdir: &Path,
    upstream: &Upstream,
    ssh: &Ssh,
    deadline: Deadline,
) -> Result<bool, SyncError> {
    let branch = format!("refs/heads/{}", upstream.branch);
    let arguments = ["ls-remote", "--exit-code", "--", &upstream.remote, &branch];
    let output = run(workdir, &arguments, "check", upstream, ssh, deadline)?;
    Ok(output.status.code() == Some(2))
}

/// Pushes `commit` in `workdir` to `upstream`'s branch, all or nothing.
pub(crate) fn push(
    workdir: &Path,
    upstream: &Upstream,
    commit: &str,
    ssh: &Ssh,
    deadline: Deadline,
) -> Result<Pushed, SyncError> {
    let arguments = push_arguments(upstream, commit);
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let output = run(workdir, &arguments, "push", upstream, ssh, deadline)?;
    if output.status.success() {
        return Ok(Pushed::Done);
    }
    match rejected(&output.stdout) {
        Some(reason) => Ok(Pushed::Rejected(reason)),
        None => Err(failed("push", upstream, &output)),
    }
}

/// The reason in the `!` line of `git push --porcelain`'s stdout, which
/// says the remote refused an update, or `None` when no line does.
pub(crate) fn rejected(stdout: &[u8]) -> Option<String> {
    String::from_utf8_lossy(stdout)
        .lines()
        .find_map(|line| line.strip_prefix('!'))
        .map(|line| line.split('\t').nth(2).unwrap_or(line).trim().to_owned())
}

/// Runs git with `arguments` in `workdir` and returns what it printed.
/// Git leads a process group of its own through crumbkit-process, which
/// stops the whole group, ssh and what it started included, when Board gets
/// SIGINT, SIGTERM or SIGHUP, and kills what is left of it when git exits,
/// so a helper git leaves in its group, such as git-credential-cache's
/// daemon, ends with each fetch or push.
/// When `deadline` passes with git still running, the group gets SIGTERM,
/// then SIGKILL up to a second later, and the run is
/// [`SyncError::TimedOut`], so a hung remote holds the board lock no longer
/// than the sync's deadline. A helper that left the group and holds a pipe
/// holds the run for at most a second after git exits. Neither git nor ssh
/// may ask anything: git gets `GIT_TERMINAL_PROMPT=0` and `ssh` as its
/// `GIT_SSH_COMMAND`. A git that writes more than 16 MiB of stdout is
/// stopped and fails as [`SyncError::Failed`] with a status that says so. A
/// status rebuilt from a signal never says "(core dumped)".
fn run(
    workdir: &Path,
    arguments: &[&str],
    operation: &'static str,
    upstream: &Upstream,
    ssh: &Ssh,
    deadline: Deadline,
) -> Result<Output, SyncError> {
    let mut command = git();
    command
        .arg("-C")
        .arg(workdir)
        .args(arguments)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_SSH_COMMAND", &ssh.0);
    // A signal that stops Board mid-sync removes the board lock and git's
    // index lock that gix holds, so the next write is not refused.
    board_plugin::clean_up_on_signals(gix::tempfile::registry::cleanup_tempfiles)
        .map_err(|source| SyncError::NotStarted { source })?;
    let left = deadline.left();
    let settings = RunOptions::new()
        .stdout(Capture::whole(STDOUT))
        .stderr(Capture::tail(STDERR))
        .deadline(Instant::now() + left)
        .escalation(Escalation::default().step(Signal::Terminate, GRACE));
    let failure = |status: String, stderr: Vec<u8>| SyncError::Failed {
        operation,
        remote: upstream.remote.clone(),
        status,
        stderr,
    };
    let finished = match crumbkit_process::run(command, &settings) {
        Ok(finished) => finished,
        Err(RunError::Start(source)) => return Err(SyncError::NotStarted { source }),
        Err(error) => {
            let reason = match &error {
                RunError::Run(source) => source.to_string(),
                other => other.to_string(),
            };
            let status = format!("its status could not be read: {reason}");
            return Err(failure(status, Vec::new()));
        }
    };
    let outcome = finished.outcome();
    // git can exit before the reader sees its stdout pass the bound, so the
    // kept stdout decides, not only the exit.
    let whole = !finished.stdout().over_limit();
    let (stdout, stderr) = finished.into_output();
    let (stdout, stderr) = (stdout.into_bytes(), stderr.into_bytes());
    // The raw wait status, so the status reads as git's exit status prints.
    let status = match outcome {
        Outcome::Ended(Status::Code(code)) if whole => ExitStatus::from_raw(code << 8),
        Outcome::Ended(Status::Signal(signal)) if whole => ExitStatus::from_raw(signal),
        Outcome::TimedOut => {
            return Err(SyncError::TimedOut {
                operation,
                remote: upstream.remote.clone(),
                left,
                deadline: deadline.given,
            });
        }
        // Stopped over the stdout bound; Board gives the run no cancel.
        _ => {
            return Err(failure(
                format!("it wrote more than {STDOUT} bytes to stdout and was stopped"),
                stderr,
            ));
        }
    };
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// The tags the repository at `url` holds, by name without `refs/tags/`,
/// as `git ls-remote --tags --refs <url>` lists them, within `deadline`.
/// git runs with no repository of its own and asks for nothing. Why it
/// gave none, such as an unreachable host, is the error.
pub fn remote_tags(url: &str, deadline: Duration) -> Result<Vec<String>, String> {
    let mut command = git();
    command
        .args(["ls-remote", "--tags", "--refs", "--", url])
        .env("GIT_TERMINAL_PROMPT", "0");
    let settings = RunOptions::new()
        .stdout(Capture::whole(STDOUT))
        .stderr(Capture::tail(STDERR))
        .deadline(Instant::now() + deadline)
        .escalation(Escalation::default().step(Signal::Terminate, GRACE));
    let finished = crumbkit_process::run(command, &settings)
        .map_err(|error| format!("git ls-remote did not run: {error}"))?;
    let outcome = finished.outcome();
    let (stdout, stderr) = finished.into_output();
    let (stdout, stderr) = (stdout.into_bytes(), stderr.into_bytes());
    match outcome {
        Outcome::Ended(Status::Code(0)) => Ok(tags_listed(&stdout)),
        Outcome::TimedOut => Err(format!(
            "git ls-remote {url} gave no answer within {} s",
            deadline.as_secs()
        )),
        _ => Err(format!(
            "git ls-remote {url} failed: {}",
            String::from_utf8_lossy(&stderr).trim()
        )),
    }
}

/// The tag names in `git ls-remote --tags --refs`' stdout: each line's
/// ref after `refs/tags/`.
fn tags_listed(stdout: &[u8]) -> Vec<String> {
    (String::from_utf8_lossy(stdout).lines())
        .filter_map(|line| line.split_once('\t')?.1.strip_prefix("refs/tags/"))
        .map(str::to_owned)
        .collect()
}

/// The command that starts git.
#[expect(
    clippy::disallowed_methods,
    reason = "board-tree's transport module owns the git child process"
)]
fn git() -> Command {
    Command::new("git")
}

fn failed(operation: &'static str, upstream: &Upstream, output: &Output) -> SyncError {
    SyncError::Failed {
        operation,
        remote: upstream.remote.clone(),
        status: output.status.to_string(),
        stderr: output.stderr.clone(),
    }
}

#[cfg(test)]
#[path = "transport/tests.rs"]
mod tests;
