//! Logical paths: the addresses agents and records use, read against the root
//! of the board that holds them (docs/architecture/paths.md, Logical paths).

use std::borrow::Cow;
use std::fmt::{self, Write as _};
use std::ops::RangeInclusive;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use unicode_general_category::{GeneralCategory, get_general_category};

use crate::code::Code;

/// The longest logical path, in bytes.
pub const MAX_PATH_BYTES: usize = 4096;

/// The longest segment, in bytes. Most file systems refuse longer names.
pub const MAX_SEGMENT_BYTES: usize = 255;

/// The most symlinks one read follows: the fewest that an operating system
/// Board runs on follows (macOS), so that a working-tree read through the
/// file system reaches every file the tree's rule admits.
pub const MAX_SYMLINKS: usize = 32;

/// An absolute logical path: `/` alone (the board root), or `/` followed by
/// segments separated by `/`. A segment is non-empty, at most
/// [`MAX_SEGMENT_BYTES`], holds no character that [`is_hidden`] names and is
/// not `.` or `..`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct LogicalPath(String);

impl LogicalPath {
    /// `/`, the root of a board.
    pub fn root() -> Self {
        Self("/".to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The segments in order; the root has none.
    pub fn segments(&self) -> impl Iterator<Item = &str> {
        self.0
            .split('/')
            .skip(1)
            .filter(|segment| !segment.is_empty())
    }

    /// `text` read from this path, as `Path::join` reads it: an absolute
    /// `text` replaces it, `.`, `./` or `./.` is this path, and `x` or `./x`
    /// is `x` beneath it. One trailing `/` is dropped, as a shell adds it to a
    /// directory, unless it is `/` itself or the second of two. Any other `.`
    /// or `..` segment stays malformed.
    pub fn join(&self, text: &str) -> Result<Self, PathError> {
        let rest = text.strip_prefix("./").unwrap_or(text);
        let rest = match rest.strip_suffix('/') {
            Some(kept) if !kept.is_empty() && !kept.ends_with('/') => kept,
            _ => rest,
        };
        match rest {
            _ if text.is_empty() || text.starts_with('/') => rest.parse(),
            "." | "" => Ok(self.clone()),
            rest => format!("{}/{rest}", self.0.trim_end_matches('/')).parse(),
        }
    }

    /// The logical path of `physical`, a path from the board's root: `/`,
    /// then `physical` without a final `.json`.
    pub fn of_physical(physical: &str) -> Result<Self, PathError> {
        format!("/{}", physical.strip_suffix(".json").unwrap_or(physical)).parse()
    }

    /// `inside`, a path from the root of a board mounted at this path, as a
    /// path from this path's root.
    pub fn beneath(&self, inside: &Self) -> Result<Self, PathError> {
        match (self.as_str(), inside.as_str()) {
            ("/", _) => Ok(inside.clone()),
            (_, "/") => Ok(self.clone()),
            // Both paths are valid, so only the joined length can break a rule.
            (route, inside) => match format!("{route}{inside}") {
                path if path.len() > MAX_PATH_BYTES => Err(PathError::Malformed {
                    reason: Malformation::TooLong { bytes: path.len() },
                    path,
                }),
                path => Ok(Self(path)),
            },
        }
    }

    /// The directory that holds this path; the root's parent is the root.
    #[must_use]
    pub fn parent(&self) -> Self {
        match self.0.rsplit_once('/') {
            Some(("", _)) | None => Self::root(),
            Some((parent, _)) => Self(parent.to_owned()),
        }
    }

    /// The path of the first `depth` segments: the root for 0, the whole
    /// path for `depth` past its last segment.
    #[must_use]
    pub fn prefix(&self, depth: usize) -> Self {
        match self.0.match_indices('/').nth(depth) {
            Some((0, _)) => Self::root(),
            Some((end, _)) => Self(self.0[..end].to_owned()),
            None => self.clone(),
        }
    }
}

impl TryFrom<String> for LogicalPath {
    type Error = PathError;

    fn try_from(path: String) -> Result<Self, PathError> {
        match malformation(&path) {
            None => Ok(Self(path)),
            Some(reason) => Err(PathError::Malformed { path, reason }),
        }
    }
}

impl FromStr for LogicalPath {
    type Err = PathError;

    fn from_str(path: &str) -> Result<Self, PathError> {
        Self::try_from(path.to_owned())
    }
}

impl From<LogicalPath> for String {
    fn from(path: LogicalPath) -> Self {
        path.0
    }
}

impl fmt::Display for LogicalPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// The first rule `path` breaks, if any. The whole-path length is checked
/// first, so a huge input is refused before its segments are scanned.
fn malformation(path: &str) -> Option<Malformation> {
    if path.len() > MAX_PATH_BYTES {
        return Some(Malformation::TooLong { bytes: path.len() });
    }
    let Some(rest) = path.strip_prefix('/') else {
        return Some(Malformation::NotAbsolute);
    };
    if rest.is_empty() {
        return None;
    }
    rest.split('/').find_map(|segment| {
        if segment.is_empty() {
            Some(Malformation::EmptySegment)
        } else if segment == "." || segment == ".." {
            Some(Malformation::DotSegment)
        } else if segment.len() > MAX_SEGMENT_BYTES {
            Some(Malformation::SegmentTooLong {
                bytes: segment.len(),
            })
        } else {
            let char = segment.chars().find(|char| is_hidden(*char))?;
            Some(Malformation::HiddenCharacter { char })
        }
    })
}

/// Whether `char` can change how a text reads without showing as itself: a
/// control character, a Unicode format character such as a bidi control
/// (U+202E) or a zero-width space (U+200B), a line or paragraph separator
/// (U+2028, U+2029), or a Hangul filler. The zero-width joiner and
/// non-joiner (U+200D, U+200C) are admitted, because emoji sequences and
/// scripts such as Persian and Hindi need them in real names.
pub fn is_hidden(char: char) -> bool {
    match char {
        '\u{200c}' | '\u{200d}' => false,
        '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}' => true,
        // No ASCII character is a format character or a separator, so ASCII skips the
        // lookup, which copies a 41 KB const table per call in a debug build. Optimising
        // the Unicode crate does not help: the lookup is compiled into this crate.
        _ if char.is_ascii() => char.is_ascii_control(),
        _ => {
            char.is_control()
                || matches!(
                    get_general_category(char),
                    GeneralCategory::Format
                        | GeneralCategory::LineSeparator
                        | GeneralCategory::ParagraphSeparator
                )
        }
    }
}

/// Whether an agent name refuses `char`: each character [`is_hidden`]
/// names, and each character that Unicode lists as
/// `Default_Ignorable_Code_Point`, such as the zero-width joiner (U+200D) or
/// a variation selector (U+FE0F).
pub fn is_refused_in_a_name(char: char) -> bool {
    is_hidden(char) || is_default_ignorable(char)
}

fn is_default_ignorable(char: char) -> bool {
    !char.is_ascii() && DEFAULT_IGNORABLE.iter().any(|range| range.contains(&char))
}

/// Unicode's `Default_Ignorable_Code_Point` property, as ranges.
const DEFAULT_IGNORABLE: [RangeInclusive<char>; 17] = [
    '\u{ad}'..='\u{ad}',
    '\u{34f}'..='\u{34f}',
    '\u{61c}'..='\u{61c}',
    '\u{115f}'..='\u{1160}',
    '\u{17b4}'..='\u{17b5}',
    '\u{180b}'..='\u{180f}',
    '\u{200b}'..='\u{200f}',
    '\u{202a}'..='\u{202e}',
    '\u{2060}'..='\u{206f}',
    '\u{3164}'..='\u{3164}',
    '\u{fe00}'..='\u{fe0f}',
    '\u{feff}'..='\u{feff}',
    '\u{ffa0}'..='\u{ffa0}',
    '\u{fff0}'..='\u{fff8}',
    '\u{1bca0}'..='\u{1bca3}',
    '\u{1d173}'..='\u{1d17a}',
    '\u{e0000}'..='\u{e0fff}',
];

/// `text` with each character that [`is_hidden`] names escaped, as
/// `\u{202e}`, so that printing it cannot hide or reorder what it says.
pub fn escaped(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for char in text.chars() {
        if is_hidden(char) {
            shown.extend(char.escape_default());
        } else {
            shown.push(char);
        }
    }
    shown
}

/// `json`, a JSON text, with each character that [`is_hidden`] names other
/// than tab, line feed and carriage return, and the zero-width joiner and
/// non-joiner (U+200D, U+200C), written as a `\uXXXX` escape, a surrogate
/// pair above U+FFFF. Outside a string JSON allows only those three and the
/// space, so every other such character sits inside a string, where the
/// escape reads back to the same value. Text with none of them is borrowed
/// unchanged.
pub fn json_shown(json: &str) -> Cow<'_, str> {
    let hides = |char: char| {
        matches!(char, '\u{200c}' | '\u{200d}')
            || (is_hidden(char) && !matches!(char, '\t' | '\n' | '\r'))
    };
    if !json.chars().any(hides) {
        return Cow::Borrowed(json);
    }
    let mut shown = String::with_capacity(json.len() + 16);
    for char in json.chars() {
        if hides(char) {
            let mut units = [0; 2];
            for unit in char.encode_utf16(&mut units) {
                let _ = write!(shown, "\\u{unit:04x}");
            }
        } else {
            shown.push(char);
        }
    }
    Cow::Owned(shown)
}

/// Why a logical path is malformed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Malformation {
    NotAbsolute,
    TooLong { bytes: usize },
    EmptySegment,
    DotSegment,
    SegmentTooLong { bytes: usize },
    HiddenCharacter { char: char },
    NotUtf8,
}

impl fmt::Display for Malformation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAbsolute => formatter.write_str("it does not start with /"),
            Self::TooLong { bytes } => {
                write!(formatter, "it is {bytes} bytes, over {MAX_PATH_BYTES}")
            }
            Self::EmptySegment => formatter.write_str("it has an empty segment"),
            Self::DotSegment => formatter.write_str("it has a . or .. segment"),
            Self::SegmentTooLong { bytes } => write!(
                formatter,
                "it has a segment of {bytes} bytes, over {MAX_SEGMENT_BYTES}"
            ),
            Self::HiddenCharacter { char } => write!(
                formatter,
                "it holds U+{:04X}, a character that can make a path look like another",
                u32::from(*char)
            ),
            Self::NotUtf8 => formatter.write_str("it is not UTF-8"),
        }
    }
}

/// A refused logical path.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    #[error("logical path {path:?} is malformed: {reason}")]
    Malformed { path: String, reason: Malformation },
}

impl PathError {
    pub fn code(&self) -> Code {
        match self {
            Self::Malformed { .. } => Code::PathMalformed,
        }
    }
}

#[cfg(test)]
mod tests;
