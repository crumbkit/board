//! How a record a mounted repository holds names files from the mount's
//! root, read as the board that mounts it reads them. The rules plugin and
//! the changes plugin both read a repository's own rules this way.

/// `pattern`, a GLOB pattern on a path without its leading `/` from the
/// root of the repository mounted at `mount`, as a pattern from the board's
/// root, such as `repos/app/src/*` for `src/*` under `/repos/app`.
#[must_use]
pub fn pattern(mount: &str, pattern: &str) -> String {
    format!("{}/{pattern}", mount.trim_matches('/'))
}

/// `path`, a logical path from the root of the repository mounted at
/// `mount`, as a logical path in the board, such as `/repos/app/src/a.rs`
/// for `/src/a.rs` under `/repos/app`.
#[must_use]
pub fn path(mount: &str, path: &str) -> String {
    format!("{}{path}", mount.trim_end_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_and_a_path_from_the_mount_s_root_run_from_the_board_s() {
        assert_eq!(pattern("/repos/app", "src/*"), "repos/app/src/*");
        assert_eq!(pattern("/repos/app/", "src/*"), "repos/app/src/*");
        assert_eq!(path("/repos/app", "/src/a.rs"), "/repos/app/src/a.rs");
        assert_eq!(path("/repos/app/", "/suites/s"), "/repos/app/suites/s");
    }
}
