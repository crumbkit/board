//! The gitleaks scan of exactly the commits a push sends, their messages
//! and the paths they touch, and the checks around it: that gitleaks is new
//! enough, that the board holds no gitleaks file that could let a secret
//! through, and the Mac's fingerprints file.

use std::path::{Path, PathBuf};
use std::time::Duration;

use board_ops::gitleaks::{FOUND, HIDDEN, OLDEST, version};
use board_ops::{Host, Pushing, Run};
use board_plugin::child::ProcessError;
use serde::Serialize;

use crate::origin::git;

/// The files gitleaks reads from the root of the repository it scans,
/// either of which could let a secret through.
pub(crate) const BOARD_CONFIG: [&str; 2] = [".gitleaks.toml", ".gitleaksignore"];

/// The largest fingerprints file.
pub(crate) const MAX_FINGERPRINTS: u64 = 1024 * 1024;

/// Whether gitleaks can scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Scanner {
    Ready,
    Missing,
    TooOld { version: String },
}

/// `gitleaks version`, run from the fixed path the host names and never
/// from `PATH`, against [`OLDEST`]. A host that names none has none.
pub(crate) fn scanner(host: &dyn Host) -> Scanner {
    let Some(program) = host.gitleaks() else {
        return Scanner::Missing;
    };
    let ran = host.run(&Run {
        program: &program,
        arguments: &["version".to_owned()],
        directory: None,
        input: &[],
        deadline: Duration::from_secs(30),
        added: &[],
    });
    let Ok(exited) = ran else {
        return Scanner::Missing;
    };
    let printed = String::from_utf8_lossy(&exited.stdout).trim().to_owned();
    match version(&printed) {
        Some(found) if exited.code == Some(0) && found >= OLDEST => Scanner::Ready,
        _ if exited.code != Some(0) => Scanner::Missing,
        _ => Scanner::TooOld { version: printed },
    }
}

/// The Mac's fingerprints file, when it exists, or why it cannot be used.
pub(crate) fn fingerprints(file: &Path) -> Result<Option<PathBuf>, u64> {
    match std::fs::metadata(file) {
        Err(_) => Ok(None),
        Ok(held) if held.len() > MAX_FINGERPRINTS => Err(held.len()),
        Ok(_) => Ok(Some(file.to_path_buf())),
    }
}

/// The first gitleaks file the board holds, in the tree at `new` or in the
/// working tree.
pub(crate) fn board_config(host: &dyn Host, board: &Path, new: &str) -> Option<&'static str> {
    BOARD_CONFIG.into_iter().find(|name| {
        let in_tree = git(host, board, &["cat-file", "-e", &format!("{new}:{name}")])
            .is_some_and(|ran| ran.ok());
        in_tree || board.join(name).symlink_metadata().is_ok()
    })
}

/// What a finding keeps: never the secret or its line's text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize, schemars::JsonSchema)]
pub(crate) struct Finding {
    pub(crate) rule: String,
    /// The commit's full id.
    pub(crate) commit: String,
    pub(crate) file: String,
    pub(crate) line: u64,
    /// `<commit>:<file>:<rule>:<line>`, the line that makes gitleaks ignore
    /// this finding when it is added to the fingerprints file; empty for a
    /// finding in a commit message or a file name, which no fingerprint
    /// lets through.
    pub(crate) fingerprint: String,
}

/// What a scan found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Scanned {
    Clean,
    Found(Vec<Finding>),
    Failed(ScanFailure),
}

/// Why a scan said nothing about the commits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScanFailure {
    NotStarted,
    TimedOut,
    Exited(Option<i32>),
    Unreadable,
    /// The names scan's report lacks the check token its input ends with,
    /// so gitleaks skipped the messages and paths.
    Skipped,
}

impl ScanFailure {
    pub(crate) fn describe(self) -> String {
        match self {
            Self::NotStarted => "gitleaks did not start".to_owned(),
            Self::TimedOut => "gitleaks ran past its deadline".to_owned(),
            Self::Exited(Some(code)) => format!("gitleaks exited with {code}"),
            Self::Exited(None) => "gitleaks was stopped by a signal".to_owned(),
            Self::Unreadable => "gitleaks's report could not be read".to_owned(),
            Self::Skipped => "gitleaks did not report the check token Board ends the commit messages and paths with, so it skipped them; a message's first bytes may look like a file type gitleaks does not read".to_owned(),
        }
    }
}

/// How a scan runs: where its report goes, the Mac's fingerprints, and
/// how long it may take.
#[derive(Clone, Debug)]
pub(crate) struct Scan {
    pub(crate) state: PathBuf,
    pub(crate) fingerprints: Option<PathBuf>,
    pub(crate) deadline: Duration,
}

/// The `nice` a scan runs gitleaks under, by its absolute path on macOS
/// and Linux, so a program earlier on `PATH` that calls itself nice never
/// stands in for the scan.
pub(crate) const NICE: &str = "/usr/bin/nice";

/// The directory name each scan's report directory starts with, which the
/// next run removes if a killed run left one.
pub(crate) const SCRATCH: &str = board_ops::gitleaks::SCRATCH;

impl Scan {
    /// Scans exactly the commits `pushing` sends from `board` with gitleaks
    /// at nice 10, both run from fixed paths, gitleaks from the one the
    /// host names, then deletes the report. Both run in a fresh scratch
    /// directory that holds nothing but their reports, because `gitleaks
    /// stdin` reads `.gitleaks.toml` and `.gitleaksignore` from its working
    /// directory, and a file there could let a secret through. `gitleaks
    /// git` reads only what the commits change in files, so a second
    /// gitleaks reads each commit's message and the paths it touches
    /// ([`Scan::names`]).
    pub(crate) fn run(&self, host: &dyn Host, board: &Path, pushing: &Pushing) -> Scanned {
        let Some(program) = host.gitleaks() else {
            return Scanned::Failed(ScanFailure::NotStarted);
        };
        let Ok(scratch) = board_index::scratch_directory(&self.state, SCRATCH) else {
            return Scanned::Failed(ScanFailure::Unreadable);
        };
        let report = scratch.path().join("report.json");
        let range = match pushing.fetched {
            Some(fetched) => format!("{fetched}..{}", pushing.new),
            None => pushing.new.to_string(),
        };
        // gitleaks runs `git log -p` with these options and splits them on
        // spaces. `--text --no-textconv` shows every file as text, whatever
        // a `.gitattributes` says, and `--diff-merges=first-parent` shows
        // what each merge changed, so a merge resolved by hand is scanned.
        let log_options = format!("--text --no-textconv --diff-merges=first-parent {range}");
        let mut arguments = arguments(&program, "git", &report);
        arguments.extend(["--log-opts".to_owned(), log_options]);
        if let Some(fingerprints) = &self.fingerprints {
            arguments.push("--gitleaks-ignore-path".to_owned());
            arguments.push(fingerprints.display().to_string());
        }
        arguments.push(board.display().to_string());
        let ran = self.nice(host, &arguments, scratch.path(), &[]);
        let scanned = match ran {
            Err(ProcessError::NotStarted { .. }) => Scanned::Failed(ScanFailure::NotStarted),
            Err(_) => Scanned::Failed(ScanFailure::TimedOut),
            Ok(exited) if exited.code == Some(0) => Scanned::Clean,
            Ok(exited) if exited.code == Some(FOUND) => match read_report(&report) {
                Some(found) if !found.is_empty() => Scanned::Found(found),
                _ => Scanned::Failed(ScanFailure::Unreadable),
            },
            Ok(exited) => Scanned::Failed(ScanFailure::Exited(exited.code)),
        };
        let scanned = match scanned {
            Scanned::Failed(failure) => Scanned::Failed(failure),
            files => match self.names(host, &program, board, &range, scratch.path()) {
                Err(failure) => Scanned::Failed(failure),
                Ok(named) if named.is_empty() => files,
                Ok(mut named) => {
                    if let Scanned::Found(found) = files {
                        named.splice(0..0, found);
                    }
                    Scanned::Found(named)
                }
            },
        };
        drop(scratch);
        scanned
    }

    /// The findings in the messages of the commits `range` names in
    /// `board`, and in the paths each touches, from `gitleaks stdin` at nice
    /// 10, run in `scratch`, where its report goes, after
    /// [`board_ops::gitleaks::LEAD`] and before a check token
    /// ([`board_ops::gitleaks::Checked`]). Each message is read from its
    /// commit object's bytes ([`Scan::messages`]). A report that lacks the
    /// token fails as [`ScanFailure::Skipped`], so a message whose bytes
    /// make gitleaks skip its input stops the push. A finding names its
    /// commit, `commit message` or `file name` for its file, and its line
    /// among that commit's message lines or paths; it holds neither text. A
    /// line ending `gitleaks:allow` is not let through.
    fn names(
        &self,
        host: &dyn Host,
        program: &str,
        board: &Path,
        range: &str,
        scratch: &Path,
    ) -> Result<Vec<Finding>, ScanFailure> {
        // `-c i18n.logOutputEncoding=UTF-8` keeps a repository's own
        // setting from printing the ids and paths in UTF-16; the messages
        // come from the objects.
        let options = "-c core.quotePath=false -c i18n.logOutputEncoding=UTF-8 log --format=%x00%H --name-only --diff-merges=first-parent";
        let listing: Vec<&str> = options.split(' ').chain([range]).collect();
        let listed = git(host, board, &listing);
        let Some(listed) = listed.filter(crate::origin::Ran::ok) else {
            return Err(ScanFailure::Unreadable);
        };
        let commits = listed_paths(&listed.stdout);
        let ids: Vec<&str> = commits.iter().map(|(id, _)| *id).collect();
        let messages = self
            .messages(host, board, &ids)
            .ok_or(ScanFailure::Unreadable)?;
        let (input, lines) = named_lines(&commits, &messages);
        if input.is_empty() {
            return Ok(Vec::new());
        }
        let checked =
            board_ops::gitleaks::Checked::new(input.as_bytes()).ok_or(ScanFailure::Unreadable)?;
        let report = scratch.join("names.json");
        let mut arguments = arguments(program, "stdin", &report);
        arguments.push("--ignore-gitleaks-allow".to_owned());
        let ran = self.nice(host, &arguments, scratch, checked.bytes());
        let reported = match ran {
            Err(ProcessError::NotStarted { .. }) => return Err(ScanFailure::NotStarted),
            Err(_) => return Err(ScanFailure::TimedOut),
            // Every input holds the check token, so a clean exit is a skip.
            Ok(exited) if exited.code == Some(0) => return Err(ScanFailure::Skipped),
            Ok(exited) if exited.code == Some(FOUND) => {
                board_ops::gitleaks::read_report(&report).filter(|found| !found.is_empty())
            }
            Ok(exited) => return Err(ScanFailure::Exited(exited.code)),
        };
        let reported = reported.ok_or(ScanFailure::Unreadable)?;
        let reported = checked.found(reported).ok_or(ScanFailure::Skipped)?;
        (reported.into_iter())
            .map(|found| {
                let at = (found.line.checked_sub(1)).and_then(|at| usize::try_from(at).ok());
                let (commit, file, line) = at
                    .and_then(|at| lines.get(at))
                    .ok_or(ScanFailure::Unreadable)?;
                Ok(Finding {
                    rule: found.rule,
                    commit: commit.clone(),
                    file: (*file).to_owned(),
                    line: *line,
                    fingerprint: String::new(),
                })
            })
            .collect()
    }

    /// Runs [`NICE`] with `arguments` in `directory`, with `input` on stdin
    /// and without [`HIDDEN`]'s variables.
    fn nice(
        &self,
        host: &dyn Host,
        arguments: &[String],
        directory: &Path,
        input: &[u8],
    ) -> Result<board_plugin::child::Exited, ProcessError> {
        let run = Run {
            program: NICE,
            arguments,
            directory: Some(directory),
            input,
            deadline: self.deadline,
            added: &[],
        };
        host.run_hiding(&run, &HIDDEN)
    }

    /// The message of each commit `ids` names in `board`, read from the
    /// commit object's bytes with `git cat-file --batch`: the bytes after
    /// its headers, with each invalid UTF-8 byte replaced and each NUL read
    /// as a newline. `git log` prints a message re-encoded from the
    /// commit's own `encoding` header, which can print it empty, and cuts
    /// it at a NUL, so it is never what is scanned. `None` when git fails
    /// or prints something other than each commit in turn.
    fn messages(&self, host: &dyn Host, board: &Path, ids: &[&str]) -> Option<Vec<String>> {
        let arguments = ["cat-file", "--batch"].map(str::to_owned);
        let input = ids.join("\n") + "\n";
        let run = Run {
            program: "git",
            arguments: &arguments,
            directory: Some(board),
            input: input.as_bytes(),
            deadline: self.deadline,
            added: &[],
        };
        let exited = (host.run(&run).ok()).filter(|exited| exited.code == Some(0))?;
        let mut rest = exited.stdout.as_slice();
        (ids.iter())
            .map(|id| {
                let newline = rest.iter().position(|byte| *byte == b'\n')?;
                let header = std::str::from_utf8(&rest[..newline]).ok()?;
                let size = match header.split(' ').collect::<Vec<_>>()[..] {
                    [named, "commit", size] if named == *id => size.parse::<usize>().ok()?,
                    _ => return None,
                };
                let object = rest.get(newline + 1..newline + 1 + size)?;
                rest = rest.get(newline + 2 + size..)?;
                let body = (object.windows(2).position(|pair| pair == b"\n\n"))
                    .map_or(&[][..], |at| &object[at + 2..]);
                Some(String::from_utf8_lossy(body).replace('\0', "\n"))
            })
            .collect()
    }
}

/// `nice`'s arguments for gitleaks's `command` at nice 10, with the flags
/// both scans pass: no banner, each secret redacted, exit code 3 for a
/// finding and a JSON report at `report`.
fn arguments(program: &str, command: &str, report: &Path) -> Vec<String> {
    let report = report.display().to_string();
    let fixed = "--no-banner --redact --exit-code 3 --report-format json --report-path";
    (["-n", "10", program, command].into_iter())
        .chain(fixed.split(' '))
        .chain([report.as_str()])
        .map(str::to_owned)
        .collect()
}

/// `git log --format=%x00%H --name-only` output as each commit's id and
/// the paths it touches.
fn listed_paths(listed: &str) -> Vec<(&str, Vec<&str>)> {
    (listed.split('\0'))
        .filter(|commit| !commit.trim().is_empty())
        .map(|commit| {
            let mut lines = commit.lines();
            let id = lines.next().unwrap_or_default().trim();
            (id, lines.filter(|path| !path.is_empty()).collect())
        })
        .collect()
}

/// Each commit's message lines then its paths as gitleaks's input, and for
/// each input line its commit, whether it is in the `commit message` or a
/// `file name`, and its line among those, from 1.
fn named_lines(
    commits: &[(&str, Vec<&str>)],
    messages: &[String],
) -> (String, Vec<(String, &'static str, u64)>) {
    let mut input = String::new();
    let mut lines = Vec::new();
    for ((id, paths), message) in commits.iter().zip(messages) {
        for (kind, texts) in [
            ("commit message", message.lines().collect::<Vec<_>>()),
            ("file name", paths.clone()),
        ] {
            for (number, text) in (1_u64..).zip(texts) {
                input.push_str(text);
                input.push('\n');
                lines.push(((*id).to_owned(), kind, number));
            }
        }
    }
    (input, lines)
}

/// The kept fields of each finding in gitleaks's JSON report, or `None`
/// when it is missing, too large, not a list of findings, or a finding
/// names no commit.
fn read_report(report: &Path) -> Option<Vec<Finding>> {
    let reported = board_ops::gitleaks::read_report(report)?;
    (reported.into_iter())
        .map(|found| {
            let commit = found.commit?;
            Some(Finding {
                fingerprint: format!("{commit}:{}:{}:{}", found.file, found.rule, found.line),
                rule: found.rule,
                commit,
                file: found.file,
                line: found.line,
            })
        })
        .collect()
}
