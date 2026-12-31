//! A git error or an unexpected exit while autosync checks whether the
//! outer checkout ignores an inner board refuses the inner board as
//! nested, pushes none of it, and still syncs the outer board. Each
//! command and exit has a test of its own, so each stays well under the
//! slow lane's one-minute limit for a test.

use super::*;

/// With a `git` first on the plugin's PATH that exits `code` for
/// `command`, a round refuses the inner board of a nest the outer checkout
/// ignores as nested, leaves its remote where it was and syncs the outer
/// board.
fn a_failing_check_refuses_the_inner_board_as_nested(command: &str, code: u8) {
    let nest = Nest::new("inner/\n");
    nest.failing_git(command, code);
    nest.commit_inside("a.json");
    let before = nest.inner_remote.head().unwrap().id;
    let (ok, boards) = nest.mac.round();
    assert!(!ok, "{command} {code}");
    assert_eq!(
        boards["inner"]["code"], "autosync::board::nested",
        "{command} {code}: {boards:?}"
    );
    assert_eq!(boards["outer"]["outcome"], "synced", "{command} {code}");
    assert_eq!(nest.inner_remote.head().unwrap().id, before);
}

#[test]
fn a_git_error_from_check_ignore_on_the_outer_checkout_refuses_the_board_as_nested() {
    a_failing_check_refuses_the_inner_board_as_nested("check-ignore", 128);
}

#[test]
fn an_unexpected_exit_of_check_ignore_on_the_outer_checkout_refuses_the_board_as_nested() {
    a_failing_check_refuses_the_inner_board_as_nested("check-ignore", 2);
}

#[test]
fn a_git_error_from_ls_files_on_the_outer_checkout_refuses_the_board_as_nested() {
    a_failing_check_refuses_the_inner_board_as_nested("ls-files", 128);
}

#[test]
fn an_unexpected_exit_of_ls_files_on_the_outer_checkout_refuses_the_board_as_nested() {
    a_failing_check_refuses_the_inner_board_as_nested("ls-files", 1);
}
