//! The lists of codes and paths in a board's configuration: `refuse` and
//! `leave_out` (docs/architecture/writes.md; docs/architecture.md, Commands).

use board_model::Code;
use serde::Deserialize;

/// One entry of a `refuse` or `leave_out` list: a code, and the patterns of
/// the physical paths it applies at, or for `refuse` every path if none.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refuse {
    pub code: Named,
    #[serde(default)]
    pub paths: Option<Vec<board_model::Glob>>,
}

/// A code as a list names it, which must be one of Board's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Named(pub Code);

impl TryFrom<String> for Named {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        Code::parse(&text)
            .map(Self)
            .ok_or_else(|| format!("{text:?} is not one of Board's codes"))
    }
}

/// Whether `list` names `code` at the physical `path`. A pattern that
/// starts with `/` is read from the board's root, as a logical path is
/// written.
pub(crate) fn listed(list: &[Refuse], code: Code, path: &str) -> bool {
    let rooted = format!("/{path}");
    let matches = |glob: &board_model::Glob| {
        let path = if glob.as_str().starts_with('/') {
            rooted.as_str()
        } else {
            path
        };
        glob.matches(path)
    };
    list.iter().any(|entry| {
        entry.code.0 == code && (entry.paths.as_ref()).is_none_or(|paths| paths.iter().any(matches))
    })
}
