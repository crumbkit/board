//! The build this binary names, which `--version`, skill markers and the
//! index's decisions read.

/// This build: the package version and, when the build knows its commit,
/// that commit.
pub(crate) const BUILD: &str = concat!(env!("CARGO_PKG_VERSION"), env!("BOARD_BUILD"));

/// What keys the decisions an index keeps: [`BUILD`], or nothing, which
/// keeps none, for a build that does not know its commit.
pub(crate) const DECIDER: &str = if env!("BOARD_BUILD").is_empty() {
    ""
} else {
    BUILD
};
