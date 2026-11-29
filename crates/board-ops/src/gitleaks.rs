//! The gitleaks runner that put and autosync share, so Board keeps one
//! secret detector (docs/architecture/writes/credentials/scan.md). It keeps
//! only each finding's rule, file, line and commit, and never reads the
//! secret, its match or its line's text.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use board_plugin::child::{Process, ProcessError};

/// The first gitleaks release with `gitleaks git` and `gitleaks stdin`.
pub const OLDEST: (u64, u64, u64) = (8, 19, 0);

/// The variables that would point gitleaks at another config.
pub const HIDDEN: [&str; 2] = ["GITLEAKS_CONFIG", "GITLEAKS_CONFIG_TOML"];

/// The largest report read.
pub const MAX_REPORT: u64 = 8 * 1024 * 1024;

/// The exit code gitleaks is told to give for a finding.
pub const FOUND: i32 = 3;

/// The directory name each scan's report directory starts with, which the
/// next scan removes if a killed run left one.
pub const SCRATCH: &str = "scan-";

/// `8.30.1`, or `v8.30.1`, as three numbers.
pub fn version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.trim().trim_start_matches('v').splitn(3, '.');
    let mut next = || -> Option<u64> {
        let part = parts.next()?;
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    };
    Some((next()?, next()?, next()?))
}

/// What a finding keeps from gitleaks's report: its rule, the file and
/// line it is on, and in `gitleaks git` the commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reported {
    pub rule: String,
    pub commit: Option<String>,
    pub file: String,
    /// From 1.
    pub line: u64,
}

/// The kept fields of each finding in gitleaks's JSON report at `report`,
/// or `None` when it is missing, too large or not a list of findings.
pub fn read_report(report: &Path) -> Option<Vec<Reported>> {
    if std::fs::metadata(report).ok()?.len() > MAX_REPORT {
        return None;
    }
    let bytes = std::fs::read(report).ok()?;
    let parsed = board_model::parse_json(&bytes).ok()?;
    let found = parsed.as_array()?;
    (found.iter())
        .map(|finding| {
            let text = |key: &str| finding.get(key)?.as_str().map(str::to_owned);
            Some(Reported {
                rule: text("RuleID")?,
                commit: text("Commit").filter(|commit| !commit.is_empty()),
                file: text("File")?,
                line: finding.get("StartLine")?.as_u64()?,
            })
        })
        .collect()
}

/// Why a scan said nothing about its input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unscanned {
    /// gitleaks is not on the PATH.
    Missing,
    TooOld {
        version: String,
    },
    NotStarted,
    TimedOut,
    Exited(Option<i32>),
    Unreadable,
}

impl Unscanned {
    pub fn describe(&self) -> String {
        match self {
            Self::Missing => "gitleaks is not on the PATH".to_owned(),
            Self::TooOld { version } => format!(
                "gitleaks {version} is older than {}.{}.{}",
                OLDEST.0, OLDEST.1, OLDEST.2
            ),
            Self::NotStarted => "gitleaks did not start".to_owned(),
            Self::TimedOut => "gitleaks ran past its deadline".to_owned(),
            Self::Exited(Some(code)) => format!("gitleaks exited with {code}"),
            Self::Exited(None) => "gitleaks was stopped by a signal".to_owned(),
            Self::Unreadable => "gitleaks's report could not be read".to_owned(),
        }
    }
}

/// How put runs gitleaks: the environment it finds gitleaks with, the
/// directory its scratch directories go in, and how long a scan may take.
#[derive(Clone, Debug)]
pub struct Gitleaks {
    /// The variables gitleaks sees, `PATH` among them; [`HIDDEN`] is dropped.
    pub environment: Vec<(String, OsString)>,
    /// Where each scan's `scan-` scratch directory goes.
    pub state: PathBuf,
    pub deadline: Duration,
}

impl Gitleaks {
    /// The deadline of one scan.
    pub const DEADLINE: Duration = Duration::from_secs(10);

    fn run(
        &self,
        arguments: &[String],
        directory: &Path,
        input: &[u8],
    ) -> Result<board_plugin::child::Exited, ProcessError> {
        let environment: Vec<(String, OsString)> = (self.environment.iter())
            .filter(|(name, _)| !HIDDEN.contains(&name.as_str()))
            .cloned()
            .collect();
        let process = Process {
            program: "gitleaks",
            arguments,
            directory,
            input,
            deadline: self.deadline,
        };
        board_plugin::child::run(&process, &environment)
    }

    /// Scans `input` with `gitleaks stdin` and gitleaks's built-in rules,
    /// in an empty scratch directory, so no gitleaks file in a board can
    /// widen what passes. The report is deleted with the directory.
    pub fn stdin(&self, input: &[u8]) -> Result<Vec<Reported>, Unscanned> {
        // A directory a killed scan left goes first. One newer than ten
        // minutes may be another put's scan, so it stays; failing to remove
        // one does not stop this scan.
        let _ = board_index::remove_scratch_older(&self.state, SCRATCH, Duration::from_secs(600));
        let scratch = board_index::scratch_directory(&self.state, SCRATCH)
            .map_err(|_| Unscanned::Unreadable)?;
        let directory = scratch.path();
        let printed = match self.run(&["version".to_owned()], directory, &[]) {
            Err(ProcessError::NotStarted { .. }) => return Err(Unscanned::Missing),
            Err(_) => return Err(Unscanned::TimedOut),
            Ok(exited) if exited.code != Some(0) => return Err(Unscanned::Exited(exited.code)),
            Ok(exited) => String::from_utf8_lossy(&exited.stdout).trim().to_owned(),
        };
        if version(&printed).is_none_or(|found| found < OLDEST) {
            return Err(Unscanned::TooOld { version: printed });
        }
        let report = directory.join("report.json");
        let arguments = [
            "stdin",
            "--no-banner",
            "--redact",
            "--exit-code",
            "3",
            "--report-format",
            "json",
            "--report-path",
            &report.display().to_string(),
        ]
        .map(str::to_owned);
        let scanned = match self.run(&arguments, directory, input) {
            Err(ProcessError::NotStarted { .. }) => Err(Unscanned::NotStarted),
            Err(_) => Err(Unscanned::TimedOut),
            Ok(exited) if exited.code == Some(0) => Ok(Vec::new()),
            Ok(exited) if exited.code == Some(FOUND) => match read_report(&report) {
                Some(found) if !found.is_empty() => Ok(found),
                _ => Err(Unscanned::Unreadable),
            },
            Ok(exited) => Err(Unscanned::Exited(exited.code)),
        };
        drop(scratch);
        scanned
    }
}

#[cfg(test)]
mod tests {
    use super::{OLDEST, version};

    #[test]
    fn a_version_reads_with_or_without_its_v_and_orders_by_number() {
        assert_eq!(version("8.30.1"), Some((8, 30, 1)));
        assert_eq!(version("v8.19.0\n"), Some((8, 19, 0)));
        assert!(version("8.18.4") < Some(OLDEST));
        assert!(version("8.19.0") >= Some(OLDEST));
        assert_eq!(version("dev"), None);
    }
}
