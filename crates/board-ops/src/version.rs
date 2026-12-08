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

/// The step that installs the newest release with Homebrew, which the refusal
/// of a Board that is too old names.
const BREW_STEP: &str = "brew upgrade crumbkit/tap/board && board skills install";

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

/// The Board that is running: its version, and the `+<commit>` of the source
/// it was built from when it was built from one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Running {
    pub(crate) version: Version,
    /// What follows the `+` of the build text, such as `45aafa9`.
    pub(crate) source: Option<String>,
}

impl FromStr for Running {
    type Err = String;

    /// The build `text` names, such as `0.1.12+45aafa9`.
    fn from_str(text: &str) -> Result<Self, String> {
        Ok(Self {
            version: text.parse()?,
            source: text.split_once('+').map(|(_, source)| source.to_owned()),
        })
    }
}

impl fmt::Display for Running {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Board {}", self.version)?;
        match &self.source {
            Some(source) => write!(f, "+{source}"),
            None => Ok(()),
        }
    }
}

/// The build a binary declared with [`declare_build`].
static DECLARED: OnceLock<Running> = OnceLock::new();

/// Names the Board this process is, once, by its build text, such as
/// `0.1.12+45aafa9`. Every board opened after this gates its writes as that
/// build, whichever code opens it, so a binary declares itself in one place
/// and no caller carries the build to a board it opens. Later declarations
/// and text that is no version change nothing; a process that never declares
/// runs as this crate's version.
pub fn declare_build(text: &str) {
    if let Ok(running) = text.parse() {
        let _ = DECLARED.set(running);
    }
}

/// The build boards are opened as: the declared one, or else this crate's
/// version.
pub(crate) fn declared() -> Running {
    (DECLARED.get().cloned())
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").parse().unwrap_or_default())
}

/// The release number of the Board this process runs as, such as `0.1.1`:
/// the declared build's `major.minor.patch`, without a pre-release or build
/// suffix.
pub fn running_release() -> String {
    let [major, minor, patch] = declared().version.numbers;
    format!("{major}.{minor}.{patch}")
}

mod min_board;
pub use min_board::MinBoard;

#[cfg(test)]
pub(crate) mod tests;
