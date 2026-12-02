//! The Board versions a board's `min_board` compares
//! (docs/architecture/writes/minimum.md).

use std::fmt;
use std::str::FromStr;
use std::sync::OnceLock;

/// A release number, `major.minor.patch`, and whether it is a pre-release.
/// A `-` suffix, such as `-rc1`, marks a pre-release, which is older than
/// the release it precedes; a `+` suffix, such as the `+<commit>` that
/// `board --version` appends, is read and ignored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    numbers: [u64; 3],
    /// False for a pre-release, which sorts it below the release.
    release: bool,
}

impl FromStr for Version {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let before_build = text.split('+').next().unwrap_or_default();
        let (numbers, pre) = match before_build.split_once('-') {
            Some((numbers, _)) => (numbers, true),
            None => (before_build, false),
        };
        let parts: Vec<&str> = numbers.split('.').collect();
        let number = |part: &str| {
            let plain = !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
            plain.then(|| part.parse().ok()).flatten()
        };
        match parts[..] {
            [major, minor, patch] => match (number(major), number(minor), number(patch)) {
                (Some(major), Some(minor), Some(patch)) => Ok(Self {
                    numbers: [major, minor, patch],
                    release: !pre,
                }),
                _ => Err(not_a_version(text)),
            },
            _ => Err(not_a_version(text)),
        }
    }
}

/// The step that installs the newest release built with Homebrew, which a
/// refusal of a release build names.
pub(crate) const BREW_STEP: &str = "brew upgrade crumbkit/tap/board && board skills install";

/// The first release whose Board runs a call against a schema stamped by a
/// newer release instead of refusing it. Board stamps a schema only once a
/// board's `min_board` is at or above it, since an older writer refuses a
/// stamped schema (docs/architecture/released/upgrading.md).
pub(crate) const STAMPS_FROM: Version = Version {
    numbers: [0, 1, 10],
    release: true,
};

impl Version {
    /// Whether this is a release, not a pre-release.
    pub fn is_release(&self) -> bool {
        self.release
    }
}

fn not_a_version(text: &str) -> String {
    format!("{text:?} is not a version: a version is major.minor.patch, such as 0.4.0")
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.numbers;
        let pre = if self.release { "" } else { "-pre" };
        write!(f, "{major}.{minor}.{patch}{pre}")
    }
}

/// When a build's source was committed, in whole seconds since the Unix
/// epoch. In a config it is an RFC 3339 timestamp such as
/// `2026-11-13T10:00:00Z`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Built(i64);

impl Built {
    pub(crate) fn from_seconds(seconds: i64) -> Self {
        Self(seconds)
    }
}

impl FromStr for Built {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let at: jiff::Timestamp = text
            .parse()
            .map_err(|_| format!("{text:?} is not an RFC 3339 timestamp"))?;
        Ok(Self(at.as_second()))
    }
}

impl fmt::Display for Built {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match jiff::Timestamp::from_second(self.0) {
            Ok(at) => write!(f, "{at}"),
            Err(_) => write!(f, "{}", self.0),
        }
    }
}

/// The Board that is running: its version, the `+<commit>` of the source it
/// was built from when it was built from one, and the date of that commit
/// when the build embedded one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Running {
    pub(crate) version: Version,
    /// What follows the `+` of the build text, such as `45aafa9`.
    pub(crate) source: Option<String>,
    pub(crate) built: Option<Built>,
}

impl Running {
    /// The build `text` names, such as `0.0.0+45aafa9`, built at `built`
    /// seconds since the Unix epoch.
    pub(crate) fn parse(text: &str, built: Option<i64>) -> Result<Self, String> {
        Ok(Self {
            version: text.parse()?,
            source: text.split_once('+').map(|(_, source)| source.to_owned()),
            built: built.map(Built::from_seconds),
        })
    }

    /// Whether this is a build from a source checkout, which no release
    /// replaces. A published release is numbered above 0.0.0 and prints
    /// `+<commit>` as well, so the number decides: a source checkout is
    /// numbered 0.0.0 until a release is cut.
    pub(crate) fn is_source(&self) -> bool {
        self.version.numbers == [0, 0, 0]
    }
}

impl fmt::Display for Running {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Board {}", self.version)?;
        if let Some(source) = &self.source {
            write!(f, "+{source}")?;
        }
        match self.built {
            Some(built) => write!(f, " (built {built})"),
            None => write!(f, " (no build date)"),
        }
    }
}

/// Takes the notes of the writes this thread made, to any board, without
/// checking the build date that the board's `min_board` names because this
/// build has none, since the last call.
pub fn take_undated_gate_notes() -> Vec<String> {
    board_tree::take_unchecked_notes()
}

/// The build a binary declared with [`declare_build`].
static DECLARED: OnceLock<Running> = OnceLock::new();

/// Names the Board this process is, once: its build text, such as
/// `0.0.0+45aafa9`, and the commit date of its source in seconds since the
/// Unix epoch when the build embedded one. Every board opened after this
/// gates its writes as that build, whichever code opens it, so a binary
/// declares itself in one place and no caller carries the build to a board it
/// opens. Later declarations and text that is no version change nothing; a
/// process that never declares runs as this crate's version with no date.
pub fn declare_build(text: &str, committed: Option<i64>) {
    if let Ok(running) = Running::parse(text, committed) {
        let _ = DECLARED.set(running);
    }
}

/// The build boards are opened as: the declared one, or else this crate's
/// version with no date.
pub(crate) fn declared() -> Running {
    DECLARED.get().cloned().unwrap_or_else(|| Running {
        version: Version::from_str(env!("CARGO_PKG_VERSION")).unwrap_or_default(),
        source: None,
        built: None,
    })
}

/// The release number of the Board this process runs as, such as `0.1.1`:
/// the declared build's `major.minor.patch`, without a pre-release or build
/// suffix.
pub fn running_release() -> String {
    let [major, minor, patch] = declared().version.numbers;
    format!("{major}.{minor}.{patch}")
}

/// What to install so that `running` satisfies the counts `min_board` names
/// that it is older on.
pub(crate) fn install(running: &Running, version: Option<Version>, built: Option<Built>) -> String {
    if running.is_source() {
        let mut steps = Vec::new();
        if let Some(version) = version {
            steps.push(format!("check out tag v{version} or a later commit"));
        }
        if let Some(built) = built {
            steps.push(format!(
                "check out a commit dated {built} or later (`git pull` on an older branch is not enough)"
            ));
        }
        format!(
            "{}, then build and install it with `cargo install --path crates/board-cli --locked`",
            steps.join(", and ")
        )
    } else {
        let mut steps = Vec::new();
        if let Some(version) = version {
            steps.push(format!(
                "install a release of version {version} or newer (README.md, \"Installing a release\"): `{BREW_STEP}`"
            ));
        }
        if let Some(built) = built {
            steps.push(format!(
                "install a release built from source committed {built} or later"
            ));
        }
        steps.join(", and ")
    }
}

mod min_board;
pub use min_board::MinBoard;

#[cfg(test)]
mod tests;
