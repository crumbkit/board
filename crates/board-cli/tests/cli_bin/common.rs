//! Shared isolated-environment helpers for subprocess tests that run the
//! built `board` binary.

use std::path::Path;
use std::process::Command;

/// Path to the built `board` binary for this test run.
pub(super) fn board_bin() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_board"))
}

/// Directory containing the built `board` binary.
pub(super) fn board_bin_dir() -> &'static Path {
    board_bin().parent().unwrap()
}

/// `PATH` putting the built `board` binary ahead of `/usr/bin:/bin`.
pub(super) fn board_path() -> String {
    format!("{}:/usr/bin:/bin", board_bin_dir().display())
}

/// `program` running in `cwd` with a cleared environment isolated to `home`'s
/// XDG and git config directories and `PATH` putting the built `board` first.
pub(super) fn isolated_home_command(program: &str, cwd: &Path, home: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .current_dir(cwd)
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("PATH", board_path());
    command
}

/// The built `board` binary running in `cwd` with a cleared environment and
/// scratch XDG directories under `xdg_root`.
pub(super) fn isolated_board_in(cwd: &Path, xdg_root: &Path) -> Command {
    let mut command = Command::new(board_bin());
    command
        .current_dir(cwd)
        .env_clear()
        .env("PATH", board_path())
        .env("XDG_DATA_HOME", xdg_root)
        .env("XDG_CACHE_HOME", xdg_root.join("cache"))
        .env("XDG_CONFIG_HOME", xdg_root.join("config"))
        .env("XDG_STATE_HOME", xdg_root.join("state"))
        .env("GIT_CONFIG_NOSYSTEM", "1");
    command
}

/// Reads a repository file relative to the workspace root.
pub(super) fn repo_file(relative: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(relative))
        .unwrap_or_else(|error| panic!("{relative}: {error}"))
}

/// The number of `#` that open a Markdown heading line, if it is one.
pub(super) fn heading_level(line: &str) -> Option<usize> {
    let level = line.chars().take_while(|c| *c == '#').count();
    (level > 0 && line[level..].starts_with(' ')).then_some(level)
}
