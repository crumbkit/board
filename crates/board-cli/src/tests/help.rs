//! Help tests for Board's root page and plugin `-h` pages.

use super::*;

mod short;

/// The `board` binary cargo built for this test binary's profile, found in
/// the nearest directory above the test binary that holds one.
pub(super) fn binary() -> String {
    let test = std::env::current_exe().unwrap();
    let path = test
        .ancestors()
        .skip(1)
        .map(|dir| dir.join("board"))
        .find(|path| path.is_file())
        .unwrap();
    path.to_str().unwrap().to_owned()
}

/// The bytes the root page may take, on any board.
const ROOT_BUDGET: u64 = 3_200;

/// Built-in plugins whose first six names, in the order the root page lists
/// them, are the six longest names that can come first, with four more after
/// them: the longest line naming plugins that the root page can print.
const LONGEST_PLUGINS: [&str; 10] = [
    "artifacts",
    "autosync",
    "boundary",
    "handoff",
    "projects",
    "prompts",
    "review",
    "rules",
    "tasks",
    "workflow",
];

/// The root page is measured on a board whose plugin line is longest.
#[test]
fn the_root_page_fits_its_budget_on_a_board_whose_plugin_line_is_longest() {
    let board = Scenario::new();
    let config = json!({"$type": "board/config/v1", "plugins": LONGEST_PLUGINS});
    board.write(".board/board.json", Item::File(&config.to_string()));
    let context = Context {
        built_in: board_plugins::BUILT_IN,
        ..context_in(board.workdir())
    };
    let arguments = ["board", "-h"].map(std::ffi::OsString::from);
    let help = run(arguments, &context, &mut &b""[..], &mut Ran::default());
    assert_eq!(help.code, 0, "{}", text(&help.stderr));
    let page = text(&help.stdout);
    let line = "Plugins: artifacts, autosync, boundary, handoff, projects, prompts and 4 more;";
    assert!(page.contains(line), "{page}");
    let bytes = u64::try_from(page.len()).unwrap();
    assert!(
        bytes <= ROOT_BUDGET,
        "the root page takes {bytes} bytes, over {ROOT_BUDGET}:\n{page}"
    );
}
