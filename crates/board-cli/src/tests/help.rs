//! Board's help, run as written: each example in a command's help runs on a
//! fixture board and prints its golden output, and each `-h` page fits a
//! byte budget (STANDARDS.md 24).

use clap::{Command, CommandFactory};
use crumbkit::Tool;
use crumbkit::help::{Leaf, RuntimeLeaf};
use crumbkit_test::{Allow, Budget, Budgets, Check, Examples, Suite};

use super::cli::{after_help, examples, words};
use super::*;
use board_cli::run::Cli;

mod short;

/// The `board` binary cargo built for this test binary's profile, found in
/// the nearest directory above the test binary that holds one. Before Cargo
/// 1.100 the test binary sat at `target/debug/deps/board-<hash>`, and from
/// 1.100 it sits at `target/debug/build/board-cli/<hash>/out/board-<hash>`.
/// cargo sets `CARGO_BIN_EXE_board` only for integration tests, and an
/// integration test cannot reach `Cli`.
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

/// Board's command tree with a tool record whose leaves hold the examples
/// each command's own help ends with. crumbkit runs no shell: an example's
/// `< file` becomes its golden's `.stdin` file, and of a pipe each command
/// belongs to its own leaf.
pub(super) fn build() -> (Command, Tool) {
    fn walk(path: &[String], command: &Command, leaves: &mut Vec<RuntimeLeaf>) {
        for sub in command
            .get_subcommands()
            .filter(|sub| sub.get_name() != "help")
        {
            let mut below = path.to_vec();
            below.push(sub.get_name().to_owned());
            if sub.has_subcommands() {
                walk(&below, sub, leaves);
                continue;
            }
            let prefix = format!("board {} ", below.join(" "));
            let help = after_help(&below.join(" "), sub);
            let mut leaf = RuntimeLeaf::new(below.clone());
            for line in examples(&help) {
                if format!("{line} ").starts_with(&prefix) {
                    let rest = words(&line).split_off(below.len() + 1);
                    leaf = leaf.example(rest, "an example from board's help".to_owned());
                }
            }
            leaves.push(leaf);
        }
    }
    let command = Cli::command();
    let mut leaves = Vec::new();
    walk(&[], &command, &mut leaves);
    (command, Tool::new().with_runtime_leaves(leaves))
}

/// Board's command tree with Board's own tool record, whose leaves keep
/// their documents and take the examples of their help from `build`. The
/// screen check needs both: the document tells it which commands list
/// rows, and the examples are what it runs. A leaf that only the help has
/// keeps its examples alone.
fn documented() -> (Command, Tool) {
    let (command, helped) = build();
    let given = helped.get_help().get_leaves();
    let examples_of = |path: &[&str]| given.iter().find(|leaf| leaf.path() == path);
    let tool = board_cli::render::TOOL;
    let mut leaves: Vec<Leaf> = (tool.get_help().get_leaves().iter())
        .map(|leaf| match examples_of(leaf.path()) {
            Some(help) if !help.get_examples().is_empty() => leaf.examples(help.get_examples()),
            _ => *leaf,
        })
        .collect();
    let own: Vec<&[&str]> = leaves.iter().map(Leaf::path).collect();
    let only_help = given.iter().filter(|leaf| !own.contains(&leaf.path()));
    leaves.extend(only_help.copied().collect::<Vec<_>>());
    let help = tool.get_help().leaves(leaves.leak());
    (command, tool.help(help))
}

/// The fixture board does not enable tasks, whose sweep needs notes repos
/// the fixture does not hold.
const NO_CALL: &str = "the fixture board does not enable the tasks plugin";
/// The fixture board has no commit of its own, so that `sync` has a commit
/// to check out and each `put` makes the first.
const NO_COMMIT: &str = "the fixture board has no commit of its own, so its sync example checks one out; history.rs in these tests pins log's output on a board with history";
/// `mount add`'s examples name a clone in the home directory, and the runs
/// have no HOME, which would put a temporary path in completion's goldens.
/// The `mount add` tests in tests.rs run the example with a home.
const NO_HOME: &str = "the example names a clone in the home directory, and the example runs have no HOME; tests.rs runs it with one";
/// tests/repo.rs runs `repo add --from` in a clone with a hosted origin.
const LOCAL_ORIGIN: &str = "the fixture board's clone has a local path as its origin, which names no repository; tests/repo.rs runs `repo add --from` on a clone with a hosted one";
/// A foreign ref holds the time it was written, so the commit that writes
/// it differs on each run; tests/foreign.rs runs these on a board with a
/// mount.
const STAMPED: &str = "a foreign ref holds the time it was written, so the commit the run prints differs on each run and no golden output can pin it; tests/foreign.rs runs it on a board with a mount";
/// The summary of a `self` listing names the first day it reads, a week
/// or a day before today, and `tests/usage_log.rs` reads each command back.
const DATED: &str = "the summary names the day the window starts, which moves each day, so no golden output can pin it; tests/usage_log.rs runs each self command against a log it wrote";
/// The fixture board enables no installed plugin with a check, so `plugin
/// findings` has no row to leave out; `check_warning.rs` reads its count line.
const NO_FINDING: &str = "the fixture board enables no installed plugin with a check, so the run has no finding and no row to leave out; tests/check_warning.rs reads the count line on a board with two findings";
/// The fixture board holds no foreign ref; `foreign.rs` reads the count line.
const NO_REF: &str = "the fixture board holds no foreign ref, so the run has no row to leave out; tests/foreign.rs reads the count line on a board with two refs";
const ALLOW: &[Allow] = &[
    Allow::example("plugin findings", &[], NO_FINDING),
    Allow::example("plugin findings", &["/tasks", "--json"], NO_FINDING),
    Allow::example("foreign list", &[], NO_REF),
    Allow::example("foreign list", &["/notes", "--changed", "--json"], NO_REF),
    Allow::example("self usage", &[], DATED),
    Allow::example("self usage", &["--since", "1d"], DATED),
    Allow::example("self figures list", &[], DATED),
    Allow::example("self runs list", &[], DATED),
    Allow::example("self runs list", &["--since", "1d", "--all"], DATED),
    Allow::example(
        "foreign add",
        &["/projects/board", "--into", "/notes/tasks/fix"],
        STAMPED,
    ),
    Allow::example(
        "foreign add",
        &["/notes/plan.md", "--into", "/notes/tasks/fix", "--json"],
        STAMPED,
    ),
    Allow::example("foreign seen", &["/notes/foreign/board-1a2b3c4d"], STAMPED),
    Allow::example(
        "foreign seen",
        &[
            "/notes/foreign/board-1a2b3c4d",
            "/notes/foreign/plan-9f8e7d6c",
            "--json",
        ],
        STAMPED,
    ),
    Allow::example("repo add", &["--from", "."], LOCAL_ORIGIN),
    Allow::example("mount add", &["/team", "~/team-board"], NO_HOME),
    Allow::example(
        "mount add",
        &["/team", "~/team-board", "--follow", "main"],
        NO_HOME,
    ),
    Allow::example("log", &["/tasks/a"], NO_COMMIT),
    Allow::example("log", &["/tasks/a", "--limit", "1", "--json"], NO_COMMIT),
    Allow::example("call", &["tasks.available"], NO_CALL),
    Allow::example("call", &["tasks.add"], NO_CALL),
    Allow::example("call", &["--capability", "available"], NO_CALL),
    Allow::example(
        "put",
        &["--new", "/tasks/"],
        "the name holds the put's minute and a random suffix, so no golden output can pin it",
    ),
    Allow::example(
        "put",
        &["--new", "--var", "suite=lint"],
        "the name holds the put's minute and a random suffix, so no golden output can pin it",
    ),
    Allow::example(
        "put",
        &["/tasks/a", "--expect", "none"],
        "the get and refs examples read /tasks/a, so the fixture board holds it",
    ),
];

/// Each run commits with a fixed time, so the commit ids `put` prints stay
/// the same.
const ENV: &[(&str, &str)] = &[
    ("PATH", "/usr/bin:/bin"),
    ("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z"),
    ("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z"),
];

#[test]
fn every_help_example_runs_on_a_fixture_board_prints_its_golden_output_and_fits_one_screen() {
    // The mount sits one commit behind `main`, so `mount update` moves it.
    let library = Scenario::new();
    let old = library.commit(&[("a.md", "one")]);
    library.commit(&[("a.md", "two")]);
    let scenario = board();
    let task = |title: &str| {
        format!(r#"{{"$type": "lr/task/v1", "title": "{title}", "project": "/projects/p"}}"#)
    };
    scenario
        .write("tasks/a.json", Item::File(&task("a")))
        .write("tasks/b.json", Item::File(&task("b")))
        .write("tasks/c.json", Item::File(&task("c")))
        .write("README.md", Item::File("# A fixture board\n"))
        .write(
            "notes/plan.md",
            Item::File("Do [a](../tasks/a.json), then [b](/tasks/b#title).\n"),
        )
        .write(
            "vendor/lib.json",
            Item::File(&mount_of(&library.path(), old)),
        )
        // A board's own plugin, so `plugin check` and `plugin run` have
        // starlark code to read.
        .write("plugins/count/plugin.json", Item::File(COUNT))
        .write("plugins/count/main.star", Item::File(COUNT_SOURCE))
        .identified();
    // The board follows a remote that holds its files in one commit, which
    // `sync` checks out; the mount pointer names a directory of this run,
    // so it stays out of the commit and the commit id stays the same.
    let remote = Scenario::new();
    let held: Vec<(String, String)> = files_of(scenario.workdir())
        .into_iter()
        .filter(|(path, _)| path != "vendor/lib.json")
        .collect();
    let held: Vec<(&str, &str)> = held
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    remote.commit(&held);
    scenario.write(
        ".git/config",
        Item::Appended(&format!(
            "[remote \"origin\"]\n\turl = {}\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n\
             [branch \"main\"]\n\tremote = origin\n\tmerge = refs/heads/main\n",
            remote.path()
        )),
    );
    // tasks is built in, so the plugins directory holds no plugin.
    let plugins = Scenario::new();
    plugins.write("xdg/data/board/.keep", Item::File(""));
    let (binary, fixture) = (binary(), scenario.path());
    let xdg = format!("{}/xdg", plugins.path());
    let goldens = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/help/examples");
    let examples = Examples::new(&binary, goldens)
        .env(ENV)
        .fresh_dir(&fixture)
        .xdg(&xdg)
        .allow(ALLOW);
    Suite::new(build).examples(examples).run(Check::Examples);
    Suite::new(documented).examples(examples).run(Check::Screen);
}

/// The record of the fixture board's own plugin `count`, which counts the
/// board's tasks.
const COUNT: &str = r#"{"$type": "board/plugin/v1", "summary": "Count the board's tasks.", "capabilities": [{"name": "count", "description": "Count the tasks, plus n.", "input": {"type": "object", "properties": {"n": {"type": "integer"}}, "additionalProperties": false}, "output": {"type": "object", "required": ["count"]}, "read_only": true}]}"#;

/// The starlark source of `count`.
const COUNT_SOURCE: &str = "\
def count(input):
    return {'count': len(board.records(type = 'lr/task/v1')) + input.get('n', 0)}
";

/// Every text file below `root` but git's own, by `/`-separated path.
fn files_of(root: &Path) -> Vec<(String, String)> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name != ".git") {
                    pending.push(path);
                }
                continue;
            }
            let relative = path.strip_prefix(root).unwrap().to_str().unwrap();
            files.push((relative.to_owned(), std::fs::read_to_string(&path).unwrap()));
        }
    }
    files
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

/// The suite's pages come from a fixture board with no plugins, so the
/// root page is measured again on a board whose plugin line is longest.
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

/// crumbkit's defaults are 1,500 bytes for the root page, 800 for a group
/// such as `plugin` and 1,200 for each other command.
pub(super) const BUDGETS: Budgets = Budgets::new()
    .root(
        ROOT_BUDGET,
        "The root page lists all twenty-eight commands under the goal each serves, the commands a newcomer runs first, and what a logical path and a record are, which STANDARDS.md 24 requires on one page. It also lists the global flags -C and --personal, which choose the board a run uses, and one line naming at most six of the plugins the board enables, which run as `board <plugin> <capability>`.",
    )
    .nodes(&[
        Budget::new(
            "get",
            1_700,
            "get has two output formats, --fetch and --at, and a reader needs to know on one page that without --fetch get prints an attachment record and never reaches the store, that --at reads every path in one commit, and that beside an open question a line on stderr names its answer while the stored status stays open.",
        ),
        Budget::new(
            "put",
            1_750,
            "put has nine options of its own (--new, --var, --expect, --batch, --bulk, --file, --wait, --strict and --as-is), and a reader needs to know on one page that with a store --file may write an attachment record in place of the bytes. Its page also ends with the Effects: line and a global flags line that names --no-input.",
        ),
        Budget::new(
            "refs",
            2_000,
            "refs has five options and two output formats, and a reader needs the from/to line format and the --field encoding on one page to parse its text output. Its page also ends with the Effects: line and a global flags line that names --no-input.",
        ),
        Budget::new(
            "search",
            1_750,
            "search shows on one page each part of the query syntax with an example, the ten short type names, what from:me reads, that words match by substring and the order results come in, so a reader can write a query without opening docs/commands/search.md. crumbkit's --limit help, which says how many rows text prints, added 36 bytes, and the page repeats no sentence that could go.",
        ),
        Budget::new(
            "log",
            1_250,
            "log says on one page what its walk follows, what it does through a mount and when its summary is incomplete. crumbkit's --limit help, which says how many rows text prints, added 36 bytes, and the page repeats no sentence that could go.",
        ),
        Budget::new(
            "query",
            1_250,
            "query names its tables and views and its 64 MiB limit on one page, so a reader can write a statement without opening the docs. crumbkit's --limit help, which says how many rows text prints, added 36 bytes, and the page repeats no sentence that could go.",
        ),
        Budget::new(
            "plugin findings",
            1_250,
            "plugin findings says on one page that board check runs no installed check and when the findings it keeps go stale. crumbkit's --limit help, which says how many rows text prints, added 36 bytes, and the page repeats no sentence that could go.",
        ),
        Budget::new(
            "plugin",
            1_150,
            "plugin has six commands, three for installed plugins (list, find, enable) and three for a plugin's starlark code (copy, check, run), and the group's help must show an example of each, which every_command_group_ends_its_help_in_examples_of_its_commands_that_parse checks.",
        ),
        Budget::new(
            "skills install",
            1_400,
            "install says on one page which folders it replaces, removes, keeps and refuses, and shows --plugins, which an installer passes to write only the enabled plugins' skills, in an example of its own.",
        ),
        Budget::new(
            "skills list",
            1_400,
            "list names each of its six states on one page, and shows --plugins, which an installer passes to list only the enabled plugins' skills, in an example of its own.",
        ),
    ]);
