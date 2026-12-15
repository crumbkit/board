//! The gitleaks runner that put and autosync share, so Board keeps one
//! secret detector (docs/architecture/writes/credentials/scan.md). It keeps
//! only each finding's rule, file, commit, lines and columns, and never
//! reads the secret, its match or its line's text. [`Gitleaks::redact`]
//! shows each span a finding covers as `*`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use board_plugin::child::{Process, ProcessError};

/// The first gitleaks whose `stdin` numbers lines from the start of its
/// input; 8.19 to 8.26 numbered each 10 KB chunk's lines from 1.
pub const OLDEST: (u64, u64, u64) = (8, 27, 0);

/// The first line of every `gitleaks stdin` input. gitleaks 8.30.1 scans
/// nothing when stdin starts like a program or a bzip2, zip or PDF file,
/// and this line lets an input that starts that way be scanned. It cannot
/// stop every skip, since gitleaks also matches file types at fixed
/// offsets further in, so every input also ends with a check token
/// ([`Checked`]) whose absence from the report refuses the scan.
pub const LEAD: &str = "board\n";

mod canary;
pub use canary::{Checked, PER_MIB};
mod windows;

/// The variables that would point gitleaks at another config.
pub const HIDDEN: [&str; 2] = ["GITLEAKS_CONFIG", "GITLEAKS_CONFIG_TOML"];

/// The largest report read.
pub const MAX_REPORT: u64 = 8 * 1024 * 1024;

/// The exit code gitleaks is told to give for a finding.
pub const FOUND: i32 = 3;

/// The gitleaks put trusts: the Homebrew binary at Homebrew's fixed
/// prefix for this platform. Put never looks gitleaks up on `PATH`, so a
/// program earlier on `PATH` that calls itself gitleaks is never run.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub const TRUSTED: &str = "/opt/homebrew/bin/gitleaks";
#[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
pub const TRUSTED: &str = "/usr/local/bin/gitleaks";
#[cfg(not(target_os = "macos"))]
pub const TRUSTED: &str = "/home/linuxbrew/.linuxbrew/bin/gitleaks";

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
/// lines it is on, its columns, and in `gitleaks git` the commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reported {
    pub rule: String,
    pub commit: Option<String>,
    pub file: String,
    /// From 1.
    pub line: u64,
    /// The last line the finding spans, from 1: a private key's END line.
    pub end_line: u64,
    /// The byte columns gitleaks gives for the start and the end of its
    /// match, or 0 when the report has none. See [`Gitleaks::redact`] for
    /// how they are read.
    pub start_column: u64,
    pub end_column: u64,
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
            let line = finding.get("StartLine")?.as_u64()?;
            let end_line = (finding.get("EndLine").and_then(serde_json::Value::as_u64))
                .unwrap_or(line)
                .max(line);
            let column = |key: &str| finding.get(key).and_then(serde_json::Value::as_u64);
            Some(Reported {
                rule: text("RuleID")?,
                commit: text("Commit").filter(|commit| !commit.is_empty()),
                file: text("File")?,
                line,
                end_line,
                start_column: column("StartColumn").unwrap_or(0),
                end_column: column("EndColumn").unwrap_or(0),
            })
        })
        .collect()
}

/// Why a scan said nothing about its input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unscanned {
    /// No gitleaks is at the program's path.
    Missing {
        program: String,
    },
    TooOld {
        version: String,
    },
    NotStarted,
    /// `gitleaks version` ran past `deadline`.
    VersionTimedOut {
        deadline: Duration,
    },
    /// gitleaks ran past `deadline`, which grows with the `bytes` Board
    /// sent it: the input with its lead line, windows and check token.
    TimedOut {
        deadline: Duration,
        bytes: usize,
    },
    Exited(Option<i32>),
    Unreadable,
    /// gitleaks's report lacks the check token the input ends with, so it
    /// skipped the input, as it does when the input's first bytes look
    /// like a file type it does not read.
    Skipped,
    /// The run knows no cache folder to scan in.
    NoCache,
    /// The scan's scratch directory could not be made in `folder`.
    NoScratch {
        folder: String,
    },
    /// The system gave no random bytes for the check token.
    Unchecked,
}

impl Unscanned {
    pub fn describe(&self) -> String {
        match self {
            Self::Missing { program } => format!("no gitleaks is installed at {program}"),
            Self::TooOld { version } => format!(
                "gitleaks {version} is older than {}.{}.{}",
                OLDEST.0, OLDEST.1, OLDEST.2
            ),
            Self::NotStarted => "gitleaks did not start".to_owned(),
            Self::VersionTimedOut { deadline } => format!(
                "`gitleaks version` ran past its deadline of {} s, so running again helps only once the machine is less busy",
                deadline.as_secs()
            ),
            Self::TimedOut { deadline, bytes } => format!(
                "gitleaks ran past its deadline of {} s after Board sent it {bytes} bytes, the input with its overlapping windows; the deadline already grows by {} s for each MiB gitleaks reads, so running again helps only once the machine is less busy",
                deadline.as_secs(),
                PER_MIB.as_secs()
            ),
            Self::Exited(Some(code)) => format!("gitleaks exited with {code}"),
            Self::Exited(None) => "gitleaks was stopped by a signal".to_owned(),
            Self::Unreadable => "gitleaks's report could not be read".to_owned(),
            Self::Skipped => "gitleaks did not report the check token Board ends its input with, so it skipped the input; its first bytes may look like a file type gitleaks does not read".to_owned(),
            Self::NoCache => "Board knows no cache folder to scan in; set HOME or XDG_CACHE_HOME".to_owned(),
            Self::NoScratch { folder } => format!(
                "Board could not make a scratch folder to scan in under {folder}; make that folder writable, or set XDG_CACHE_HOME to one that is"
            ),
            Self::Unchecked => "Board could not make the random check token a scan ends with".to_owned(),
        }
    }
}

/// How put runs gitleaks: the program, the environment it runs in, the
/// directory its scratch directories go in, and how long a scan may take.
#[derive(Clone, Debug)]
pub struct Gitleaks {
    /// The absolute path of the gitleaks put runs: [`TRUSTED`] on the
    /// command line, a scratch path in a test.
    pub program: String,
    /// The variables gitleaks sees; [`HIDDEN`] is dropped.
    pub environment: Vec<(String, OsString)>,
    /// Where each scan's `scan-` scratch directory goes; with none, every
    /// scan is refused as [`Unscanned::NoCache`].
    pub state: Option<PathBuf>,
    /// The least time a scan may take; [`Checked::deadline`] adds time
    /// for a large input.
    pub deadline: Duration,
    /// Set when `gitleaks version` has passed. The scans that share this
    /// value run the check until it passes once, so a run of Board pays
    /// for it once.
    checked: Arc<OnceLock<()>>,
}

impl Gitleaks {
    /// The least deadline of one scan, long enough for a loaded machine;
    /// a large input gets more ([`Checked::deadline`]). Tests pass their
    /// own.
    pub const DEADLINE: Duration = Duration::from_secs(30);

    /// Runs `program` with `environment`, scratch directories in `state`,
    /// and `deadline` for each process.
    pub fn new(
        program: String,
        environment: Vec<(String, OsString)>,
        state: PathBuf,
        deadline: Duration,
    ) -> Self {
        Self {
            program,
            environment,
            state: Some(state),
            deadline,
            checked: Arc::default(),
        }
    }

    /// Runs `program` as [`Gitleaks::new`] does, for a run that knows no
    /// cache folder, so every scan refuses and nothing is written unscanned.
    pub fn without_cache(
        program: String,
        environment: Vec<(String, OsString)>,
        deadline: Duration,
    ) -> Self {
        Self {
            program,
            environment,
            state: None,
            deadline,
            checked: Arc::default(),
        }
    }

    /// `gitleaks version`, against [`OLDEST`], run in `directory`.
    fn check(&self, directory: &Path) -> Result<(), Unscanned> {
        let printed = match self.run(&["version".to_owned()], directory, &[], self.deadline) {
            Err(ProcessError::NotStarted { .. }) => {
                let program = self.program.clone();
                return Err(Unscanned::Missing { program });
            }
            Err(_) => {
                let deadline = self.deadline;
                return Err(Unscanned::VersionTimedOut { deadline });
            }
            Ok(exited) if exited.code != Some(0) => return Err(Unscanned::Exited(exited.code)),
            Ok(exited) => String::from_utf8_lossy(&exited.stdout).trim().to_owned(),
        };
        if version(&printed).is_none_or(|found| found < OLDEST) {
            return Err(Unscanned::TooOld { version: printed });
        }
        Ok(())
    }

    fn run(
        &self,
        arguments: &[String],
        directory: &Path,
        input: &[u8],
        deadline: Duration,
    ) -> Result<board_plugin::child::Exited, ProcessError> {
        let environment: Vec<(String, OsString)> = (self.environment.iter())
            .filter(|(name, _)| !HIDDEN.contains(&name.as_str()))
            .cloned()
            .collect();
        let process = Process {
            program: &self.program,
            arguments,
            directory,
            input,
            deadline,
        };
        board_plugin::child::run(&process, &environment)
    }

    /// Scans `input` with `gitleaks stdin` and gitleaks's built-in rules,
    /// in an empty scratch directory, so no gitleaks file in a board can
    /// widen what passes. It ignores `gitleaks:allow` comments, so nothing
    /// in the input lets a credential through. The input goes after
    /// [`LEAD`], in windows that no gitleaks fragment cuts, and before a
    /// check token ([`Checked`]), and lines come back numbered as in
    /// `input`, without the token's finding. A report that lacks the token
    /// refuses as [`Unscanned::Skipped`].
    pub fn stdin(&self, input: &[u8]) -> Result<Vec<Reported>, Unscanned> {
        let state = self.state.as_deref().ok_or(Unscanned::NoCache)?;
        let checked = Checked::new(input).ok_or(Unscanned::Unchecked)?;
        // A directory a killed scan left goes first. One newer than ten
        // minutes may be another put's scan, so it stays; failing to remove
        // one does not stop this scan.
        let _ = board_index::remove_scratch_older(state, SCRATCH, Duration::from_secs(600));
        let scratch = board_index::scratch_directory(state, SCRATCH).map_err(|_| {
            let folder = state.display().to_string();
            Unscanned::NoScratch { folder }
        })?;
        let directory = scratch.path();
        if self.checked.get().is_none() {
            self.check(directory)?;
            let _ = self.checked.set(());
        }
        let report = directory.join("report.json");
        let arguments = [
            "stdin",
            "--no-banner",
            "--redact",
            "--ignore-gitleaks-allow",
            "--exit-code",
            "3",
            "--report-format",
            "json",
            "--report-path",
            &report.display().to_string(),
        ]
        .map(str::to_owned);
        let deadline = checked.deadline(self.deadline);
        let scanned = match self.run(&arguments, directory, checked.bytes(), deadline) {
            Err(ProcessError::NotStarted { .. }) => Err(Unscanned::NotStarted),
            Err(_) => Err(Unscanned::TimedOut {
                deadline,
                bytes: checked.bytes().len(),
            }),
            // Every input holds the check token, so a clean exit is a skip.
            Ok(exited) if exited.code == Some(0) => Err(Unscanned::Skipped),
            Ok(exited) if exited.code == Some(FOUND) => match read_report(&report) {
                Some(found) if !found.is_empty() => checked.found(found).ok_or(Unscanned::Skipped),
                _ => Err(Unscanned::Unreadable),
            },
            Ok(exited) => Err(Unscanned::Exited(exited.code)),
        };
        drop(scratch);
        scanned
    }
}

/// What a redacted text shows in place of a span gitleaks flags.
pub const REDACTED: &str = "*";

/// `text` with each JSON string escape and each escape of Rust's debug
/// form as spaces of its own length, or `None` when it holds none: `\b`,
/// `\f`, `\n`, `\r`, `\t`, `\"`, `\\` and `\/` as two spaces, `\u` with
/// four hex digits as six, and the debug form's own `\0` as two and `\u{`
/// with one to six hex digits and `}` as its length. A JSON string shows a
/// newline as the two characters `\n`, and a refusal shows a NUL in a name
/// as `\0`, so a key right after one sits after a letter or a digit, where
/// a gitleaks rule that needs a word boundary, such as aws-access-token,
/// does not match it. The spaced copy keeps every byte where it was, so a
/// span found in it is the same span of `text`. A backslash before any
/// other character stays.
pub(crate) fn spaced_escapes(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut changed = false;
    let mut at = 0;
    while at < bytes.len() {
        let length = match (bytes[at], bytes.get(at + 1)) {
            (b'\\', Some(b'b' | b'f' | b'n' | b'r' | b't' | b'"' | b'\\' | b'/' | b'0')) => 2,
            (b'\\', Some(b'u'))
                if (bytes.get(at + 2..at + 6))
                    .is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit)) =>
            {
                6
            }
            (b'\\', Some(b'u')) if let Some(length) = braced(&bytes[at..]) => length,
            (byte, _) => {
                out.push(byte);
                at += 1;
                continue;
            }
        };
        out.extend(std::iter::repeat_n(b' ', length));
        changed = true;
        at += length;
    }
    // Only ASCII bytes were replaced, by ASCII bytes, so `out` is UTF-8.
    changed.then(|| String::from_utf8(out).unwrap_or_default())
}

/// The length of the `\u{...}` escape of Rust's debug form that `bytes`
/// starts with, one to six hex digits between the braces, or `None`.
fn braced(bytes: &[u8]) -> Option<usize> {
    let rest = bytes.strip_prefix(b"\\u{")?;
    let digits = rest
        .iter()
        .take_while(|byte| byte.is_ascii_hexdigit())
        .count();
    ((1..=6).contains(&digits) && rest.get(digits) == Some(&b'}')).then_some(digits + 4)
}

/// `text` with each run that holds a JSON pointer's escapes, `~1` for `/`
/// and `~0` for `~`, decoded and padded with spaces to the run's length,
/// and the byte range of each run; `None` when it holds none. A run is a
/// stretch of text with no space, quote or backtick in it. A refusal names
/// a key by its pointer, so a key that is a URL shows each `/` as `~1`,
/// where gitleaks does not find it. A span found in the copy may sit
/// anywhere in its run, so the caller cuts the whole run; every byte
/// outside the runs keeps its place.
pub(crate) fn decoded_pointers(text: &str) -> Option<(String, Vec<(usize, usize)>)> {
    let bytes = text.as_bytes();
    let ends = |byte: &u8| byte.is_ascii_whitespace() || matches!(byte, b'"' | b'\'' | b'`');
    let mut out = Vec::with_capacity(bytes.len());
    let mut runs = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let length = bytes[at..].iter().take_while(|byte| !ends(byte)).count();
        let run = &bytes[at..at + length];
        let escaped = run
            .windows(2)
            .any(|pair| matches!(pair, [b'~', b'0' | b'1']));
        if !escaped {
            out.extend_from_slice(run);
            if let Some(end) = bytes.get(at + length) {
                out.push(*end);
            }
            at += length + 1;
            continue;
        }
        let mut each = 0;
        while each < run.len() {
            match (run[each], run.get(each + 1)) {
                (b'~', Some(b'1')) => (out.push(b'/'), each += 2),
                (b'~', Some(b'0')) => (out.push(b'~'), each += 2),
                (byte, _) => (out.push(byte), each += 1),
            };
        }
        out.resize(at + length, b' ');
        runs.push((at, at + length));
        if let Some(end) = bytes.get(at + length) {
            out.push(*end);
        }
        at += length + 1;
    }
    // Only ASCII bytes were decoded or replaced, by ASCII bytes, and each
    // run keeps its length, so `out` is UTF-8 of the same length as `text`.
    (!runs.is_empty()).then(|| (String::from_utf8(out).unwrap_or_default(), runs))
}

/// A copy of a text with each `\uXXXX` escape whose backslash is itself
/// escaped, once or more, written with one backslash, and where each byte
/// of the copy came from in the text.
#[derive(Debug)]
pub(crate) struct Halved {
    /// The copy that gitleaks scans.
    pub(crate) text: String,
    /// Each escape written with one backslash: where it starts in the copy,
    /// where it starts in the text, and how many bytes it takes there.
    escapes: Vec<(usize, usize, usize)>,
}

impl Halved {
    /// The byte range of the text that the copy's bytes `start..end` came
    /// from, each escape whole.
    pub(crate) fn source(&self, (start, end): (usize, usize)) -> (usize, usize) {
        let first = self.from(start).0;
        let last = self.from(end.saturating_sub(1).max(start)).1;
        (first, last)
    }

    /// The byte range of the text that the copy's byte at `at` came from:
    /// the whole escape when it is part of one, else the one byte.
    fn from(&self, at: usize) -> (usize, usize) {
        let before = self.escapes.partition_point(|(copy, _, _)| *copy <= at);
        let Some((copy, source, length)) = before.checked_sub(1).map(|index| self.escapes[index])
        else {
            return (at, at + 1);
        };
        if at < copy + ESCAPE {
            (source, source + length)
        } else {
            let moved = source + length + (at - copy - ESCAPE);
            (moved, moved + 1)
        }
    }
}

/// The bytes of a `\uXXXX` escape with one backslash.
const ESCAPE: usize = 6;

/// `text` with each `\uXXXX` escape whose backslash is itself escaped,
/// once or more, written with one backslash, wherever it sits; `None` when
/// it holds none. A JSON string holds the value `\u0067` as `\\u0067`, and
/// a refusal that quotes that JSON doubles each backslash again; gitleaks
/// decodes `\u` escapes behind one or two backslashes but not four. The
/// copy keeps every other byte, and no padding, so a token with only some
/// characters escaped reads as one word; [`Halved::source`] gives the
/// bytes of `text` that a span found in the copy came from.
pub(crate) fn halved_escapes(text: &str) -> Option<Halved> {
    let bytes = text.as_bytes();
    // The length of the escape at `at`: an even number of backslashes,
    // two or more, then `u` and four hex digits.
    let unit = |at: usize| -> Option<usize> {
        let slashes = (bytes[at..].iter())
            .take_while(|byte| **byte == b'\\')
            .count();
        let escape = bytes.get(at + slashes..at + slashes + 5)?;
        (slashes >= 2
            && slashes % 2 == 0
            && escape[0] == b'u'
            && escape[1..].iter().all(u8::is_ascii_hexdigit))
        .then_some(slashes + 5)
    };
    let mut out = Vec::with_capacity(bytes.len());
    let mut escapes = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'\\' {
            out.push(bytes[at]);
            at += 1;
            continue;
        }
        let Some(length) = unit(at) else {
            // A run of backslashes that starts no escape passes whole, so
            // no escape starts partway through it.
            while bytes.get(at) == Some(&b'\\') {
                out.push(b'\\');
                at += 1;
            }
            continue;
        };
        escapes.push((out.len(), at, length));
        out.push(b'\\');
        out.extend_from_slice(&bytes[at + length - 5..at + length]);
        at += length;
    }
    // Only ASCII bytes were dropped, so `out` is UTF-8.
    (!escapes.is_empty()).then(|| Halved {
        text: String::from_utf8(out).unwrap_or_default(),
        escapes,
    })
}

impl Gitleaks {
    /// Shows as `*` each span of `texts` that gitleaks finds a credential
    /// in, with one gitleaks process, and returns whether any changed.
    /// A second scan checks the result, and a text in which gitleaks still
    /// finds one is shown as `*` whole.
    ///
    /// The texts go in the same windows as every scan, so a span is found
    /// wherever it sits in a long text. gitleaks 8.30.1 gives byte columns
    /// from 1 on a fragment's first line and from 2 on every later line,
    /// and a window can start a fragment; a decoded match, such as one in
    /// `U+` escapes, can end before it starts. The span shown starts one
    /// byte early and runs one byte past its end, so it covers the match
    /// whether a line counts from 1 or 2, and to the end of its last line
    /// when its end comes first.
    ///
    /// When gitleaks skips the texts read together ([`Unscanned::Skipped`]),
    /// each is redacted alone, and one it still skips is shown as `*` whole,
    /// since nothing proves what it holds.
    pub fn redact(&self, texts: &mut [String]) -> Result<bool, Unscanned> {
        self.redacted(texts, true)
    }

    /// [`Gitleaks::redact`] without the second scan that checks the
    /// result, for a caller that scans the result again in its next scan,
    /// so one refusal runs gitleaks no more often than it must.
    pub fn redact_unchecked(&self, texts: &mut [String]) -> Result<bool, Unscanned> {
        self.redacted(texts, false)
    }

    fn redacted(&self, texts: &mut [String], checked: bool) -> Result<bool, Unscanned> {
        let before = texts.to_vec();
        match self.redact_together(texts, checked) {
            Err(Unscanned::Skipped) => {
                for text in texts.iter_mut() {
                    let mut alone = [std::mem::take(text)];
                    let redacted = self.redact_together(&mut alone, checked);
                    let [shown] = alone;
                    *text = match redacted {
                        Err(Unscanned::Skipped) => REDACTED.to_owned(),
                        Err(other) => {
                            *text = shown;
                            return Err(other);
                        }
                        Ok(_) => shown,
                    };
                }
            }
            redacted => {
                redacted?;
            }
        }
        Ok(texts != before.as_slice())
    }
}

mod spans;

#[cfg(test)]
mod tests;
