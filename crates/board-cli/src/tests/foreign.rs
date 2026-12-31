//! `board foreign` through the binary: the foreign ref a record in a mount
//! stores for a target outside it, the state of each target, marking one
//! seen, and the `from` line of `refs` that reaches one.

use board_model::{BoardUri, slug};
use board_scenario::seed::mount_of;
use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

use super::json as document;

use super::{board, board_in, text};
use board_cli::report::Output;

const ID: &str = "05h8xgjwbwbkphmq0aqfj1kzy6";

/// The library's task type: a title and a context that may name any
/// record.
const LIBRARY_TASK: &str = r#"{
  "type": "object",
  "required": ["title"],
  "properties": {
    "title": {"type": "string"},
    "context": {"type": "string", "format": "board-ref"}
  }
}"#;

/// A board holding the id `ID` and a project at /projects/p, mounting at
/// /vendor a library on its branch that holds a project at /projects/q.
struct Boards {
    board: Scenario,
    library: Scenario,
}

impl Boards {
    fn new() -> Self {
        let board = board();
        board.identified();
        board.write(
            ".board/board.json",
            Item::File(&format!(
                r#"{{"$type": "board/config/v1", "min_board": {{"version": "0.0.0", "board_id": "{ID}"}}}}"#
            )),
        );
        let library = Scenario::new();
        let files = [
            (".board/board.json", r#"{"$type": "board/config/v1"}"#),
            (".board/types/lr/task/v1.schema.json", LIBRARY_TASK),
            (
                ".board/types/lr/project/v1.schema.json",
                r#"{"type": "object"}"#,
            ),
            ("projects/q.json", r#"{"$type": "lr/project/v1"}"#),
        ];
        for (at, text) in files {
            library.write(at, Item::File(text));
        }
        let commit = library.commit(&files);
        library.track(commit).identified();
        board.write(
            "vendor.json",
            Item::File(&mount_of(&library.path(), commit)),
        );
        Self { board, library }
    }

    fn run(&self, arguments: &[&str]) -> Output {
        board_in(self.board.workdir(), arguments)
    }

    /// `board --json <arguments>`'s data, after it exited 0.
    fn data(&self, arguments: &[&str]) -> Value {
        let arguments: Vec<&str> = std::iter::once("--json")
            .chain(arguments.iter().copied())
            .collect();
        let output = self.run(&arguments);
        assert_eq!(output.code, 0, "{}", text(&output.stderr));
        document(&output)["data"].clone()
    }

    /// The library's file at `physical`, as JSON.
    fn library_file(&self, physical: &str) -> Option<Value> {
        let bytes = std::fs::read(self.library.workdir().join(physical)).ok()?;
        Some(serde_json::from_slice(&bytes).unwrap())
    }
}

/// The URI of /projects/p in the board, and the foreign ref's slug.
fn project() -> (String, String) {
    let uri: BoardUri = format!("board://~{ID}/projects/p").parse().unwrap();
    (uri.to_string(), slug(&uri))
}

/// Asserts that `output` was refused with `code`.
fn refused(output: &Output, code: &str) {
    let stderr = text(&output.stderr);
    assert_eq!(output.code, 1, "{stderr}");
    assert!(stderr.contains(&format!("\n  code:  {code}\n")), "{stderr}");
}

#[test]
fn foreign_add_from_a_mount_writes_one_ref_in_the_mounts_tree_and_a_second_add_writes_nothing() {
    let boards = Boards::new();
    let (uri, slug) = project();
    let added = boards.run(&["foreign", "add", "/projects/p", "--into", "/vendor/tasks/t"]);
    assert_eq!(added.code, 0, "{}", text(&added.stderr));
    let head = boards.board.head().unwrap();
    assert_eq!(
        text(&added.stdout),
        format!(
            "store /foreign/{slug}\nwrote /vendor/foreign/{slug}\ncommit {}\n",
            head.id
        )
    );
    let record = boards
        .library_file(&format!("foreign/{slug}.json"))
        .unwrap();
    assert_eq!(record["$type"], "board/foreign/v1");
    assert_eq!(record["target"], json!(uri));
    let again = boards.run(&[
        "--json",
        "foreign",
        "add",
        "/projects/p",
        "--into",
        "/vendor/tasks/t",
    ]);
    let again = document(&again);
    assert_eq!(again["schema"], "board/foreign-add-report/v2");
    assert_eq!(
        again["data"],
        json!({
            "path": format!("/foreign/{slug}"),
            "foreign": true,
            "at": format!("/vendor/foreign/{slug}"),
            "wrote": false,
            "commit": null,
        })
    );
    assert_eq!(boards.board.head().unwrap().id, head.id);
}

#[test]
fn foreign_add_within_one_tree_stores_the_targets_path_there_and_writes_nothing() {
    let boards = Boards::new();
    let library_head = boards.library.head().unwrap().id;
    let mounted = boards.run(&[
        "foreign",
        "add",
        "/vendor/projects/q",
        "--into",
        "/vendor/tasks/t",
    ]);
    assert_eq!(mounted.code, 0, "{}", text(&mounted.stderr));
    assert_eq!(
        text(&mounted.stdout),
        "store /projects/q\nno foreign ref: the target is in the tree that holds /vendor/tasks/t\n"
    );
    let own = boards.data(&["foreign", "add", "/projects/p", "--into", "/tasks/t"]);
    assert_eq!(
        own,
        json!({"path": "/projects/p", "foreign": false, "at": null, "wrote": false, "commit": null})
    );
    assert_eq!(boards.library.head().unwrap().id, library_head);
    assert!(boards.board.head().is_none());
}

#[test]
fn foreign_add_of_nothing_or_a_folder_is_refused_and_writes_nothing_and_its_record_twin_writes() {
    let boards = Boards::new();
    let head = boards.library.head().unwrap().id;
    let nothing = boards.run(&[
        "foreign",
        "add",
        "/projects/zz",
        "--into",
        "/vendor/tasks/t",
    ]);
    refused(&nothing, "board::foreign::not_found");
    let folder = boards.run(&["foreign", "add", "/projects", "--into", "/vendor/tasks/t"]);
    refused(&folder, "board::foreign::folder");
    assert_eq!(boards.library.head().unwrap().id, head);
    let twin = boards.run(&["foreign", "add", "/projects/p", "--into", "/vendor/tasks/t"]);
    assert_eq!(twin.code, 0, "{}", text(&twin.stderr));
    assert_ne!(boards.library.head().unwrap().id, head);
}

#[test]
fn foreign_list_gives_each_targets_state_changed_lists_only_changed_ones_and_seen_restores_same() {
    let boards = Boards::new();
    let (uri, slug) = project();
    let at = format!("/vendor/foreign/{slug}");
    boards.data(&["foreign", "add", "/projects/p", "--into", "/vendor/tasks/t"]);
    let listed = boards.data(&["foreign", "list"]);
    let row = &listed[0];
    assert_eq!(listed.as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(
        (&row["path"], &row["target"], &row["state"], &row["at"]),
        (
            &json!(at),
            &json!(uri),
            &json!("same"),
            &json!("/projects/p")
        )
    );
    assert!(row["seen"].as_str().unwrap().ends_with('Z'), "{row}");
    assert_eq!(boards.data(&["foreign", "list", "--changed"]), json!([]));
    let quiet = boards.run(&["foreign", "list", "--changed"]);
    assert_eq!(text(&quiet.stdout), "", "{}", text(&quiet.stderr));
    boards.board.write(
        "projects/p.json",
        Item::File(r#"{"$type": "lr/project/v1", "title": "renamed"}"#),
    );
    let lines = boards.run(&["foreign", "list"]);
    assert_eq!(
        text(&lines.stdout),
        format!(
            "changed {at} {uri} at /projects/p seen {}\n",
            row["seen"].as_str().unwrap()
        )
    );
    let changed = boards.data(&["foreign", "list", "/vendor", "--changed"]);
    assert_eq!(changed[0]["state"], "changed", "{changed}");
    assert_eq!(boards.data(&["foreign", "list", "/projects"]), json!([]));
    let seen = boards.run(&["foreign", "seen", &at]);
    assert_eq!(seen.code, 0, "{}", text(&seen.stderr));
    let printed = text(&seen.stdout);
    let commit = (printed.strip_prefix(&format!("wrote {at}\ncommit ")))
        .and_then(|rest| rest.strip_suffix('\n'))
        .unwrap_or_else(|| panic!("{printed}"));
    assert_eq!(commit, boards.board.head().unwrap().id.to_string());
    assert_eq!(boards.data(&["foreign", "list"])[0]["state"], "same");
    let again = boards.data(&["foreign", "seen", &at]);
    assert_eq!(
        again,
        json!({"refs": [{"path": at, "wrote": false}], "commit": null})
    );
}

#[test]
fn foreign_seen_of_a_path_that_is_no_foreign_ref_refuses_every_path_and_without_it_writes_the_ref()
{
    let boards = Boards::new();
    let (_, slug) = project();
    let at = format!("/vendor/foreign/{slug}");
    boards.data(&["foreign", "add", "/projects/p", "--into", "/vendor/tasks/t"]);
    boards.board.write(
        "projects/p.json",
        Item::File(r#"{"$type": "lr/project/v1", "title": "renamed"}"#),
    );
    let head = boards.board.head().unwrap().id;
    let seen = boards.run(&["--json", "foreign", "seen", &at, "/projects/p"]);
    assert_ne!(seen.code, 0, "{}", text(&seen.stdout));
    assert_eq!(document(&seen)["code"], "board::ref::wrong_type");
    assert_eq!(boards.board.head().unwrap().id, head);
    assert_eq!(boards.data(&["foreign", "list"])[0]["state"], "changed");
    let twin = boards.data(&["foreign", "seen", &at]);
    assert_eq!(twin["refs"], json!([{"path": at, "wrote": true}]));
    assert_eq!(
        twin["commit"],
        json!(boards.board.head().unwrap().id.to_string())
    );
    assert_eq!(boards.data(&["foreign", "list"])[0]["state"], "same");
}

#[test]
fn foreign_list_puts_a_ref_whose_target_is_missing_first_and_exits_1_and_exits_0_when_every_target_is_there()
 {
    let boards = Boards::new();
    boards.board.write("notes/plan.md", Item::File("# Plan\n"));
    boards.data(&["foreign", "add", "/projects/p", "--into", "/vendor/tasks/t"]);
    boards.data(&[
        "foreign",
        "add",
        "/notes/plan.md",
        "--into",
        "/vendor/tasks/t",
    ]);
    let there = boards.data(&["foreign", "list"]);
    let states: Vec<&Value> = (there.as_array().unwrap().iter())
        .map(|row| &row["state"])
        .collect();
    assert_eq!(states, [&json!("same"), &json!("same")], "{there}");
    assert!(there[0]["path"].as_str().unwrap() < there[1]["path"].as_str().unwrap());
    let removed = boards.run(&["rm", "/notes/plan.md"]);
    assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
    let listed = boards.run(&["--json", "foreign", "list"]);
    assert_eq!(listed.code, 1, "{}", text(&listed.stderr));
    let rows = &document(&listed)["data"];
    assert_eq!(
        (&rows[0]["state"], &rows[0]["target"]),
        (&json!("missing"), &there[1]["target"]),
        "{rows}"
    );
    assert_eq!(rows[1]["state"], "same", "{rows}");
}

#[test]
fn refs_adds_the_targets_state_to_a_from_line_that_reaches_a_foreign_ref_and_no_other() {
    let boards = Boards::new();
    let (_, slug) = project();
    boards.data(&["foreign", "add", "/projects/p", "--into", "/vendor/tasks/t"]);
    let task = format!(r#"{{"$type": "lr/task/v1", "title": "T", "context": "/foreign/{slug}"}}"#);
    let other = r#"{"$type": "lr/task/v1", "title": "U", "context": "/projects/q"}"#;
    let wrote = super::board_with(
        boards.board.workdir(),
        None,
        &["put", "/vendor/tasks/t"],
        task.as_bytes(),
    );
    assert_eq!(wrote.code, 0, "{}", text(&wrote.stderr));
    let wrote = super::board_with(
        boards.board.workdir(),
        None,
        &["put", "/vendor/tasks/u"],
        other.as_bytes(),
    );
    assert_eq!(wrote.code, 0, "{}", text(&wrote.stderr));
    let refs = boards.run(&["refs", "/vendor/tasks/t", "/vendor/tasks/u"]);
    let printed = text(&refs.stdout);
    assert!(
        printed.contains(&format!("from /context /foreign/{slug} ok foreign=same\n")),
        "{printed}"
    );
    assert!(
        printed.contains("from /context /projects/q ok\n"),
        "{printed}"
    );
    let answered = boards.data(&["refs", "/vendor/tasks/t"]);
    let from = &answered[0]["from"][0]["foreign"];
    assert_eq!(
        (&from["state"], &from["at"]),
        (&json!("same"), &json!("/projects/p")),
        "{answered}"
    );
}

#[test]
fn the_starlark_builtins_make_the_ref_foreign_add_makes_and_read_the_states_foreign_list_gives() {
    let boards = Boards::new();
    let (_, slug) = project();
    let at = format!("/vendor/foreign/{slug}");
    let manifest = json!({
        "$type": "board/plugin/v1",
        "summary": "Probe foreign refs.",
        "capabilities": [{
            "name": "probe",
            "description": "Probe.",
            "input": {"type": "object"},
            "output": {"type": "object"},
            "read_only": false,
        }],
        "writes": [],
    });
    let source = "\
def probe(input):
    out = {}
    if 'target' in input:
        out['made'] = board.foreign(input['target'], input['into'])
    if 'ref' in input:
        out['state'] = board.get(input['ref'])['foreign']['state']
        out['refs'] = [row['foreign']['state'] for row in board.refs(input['task'])['from'] if row['foreign']]
    return out
";
    boards
        .board
        .write(
            "plugins/probe/plugin.json",
            Item::File(&manifest.to_string()),
        )
        .write("plugins/probe/main.star", Item::File(source));
    let probe = |input: Value| {
        let input = input.to_string();
        boards.data(&[
            "plugin",
            "run",
            "--name",
            "probe",
            "--capability",
            "probe",
            "--input",
            &input,
        ])
    };
    let made = probe(json!({"target": "/projects/p", "into": "/vendor/tasks/t"}));
    assert_eq!(
        made["output"]["made"],
        json!({"path": format!("/foreign/{slug}"), "foreign": true, "written": true})
    );
    assert_eq!(boards.data(&["foreign", "list"])[0]["path"], json!(at));
    let task = format!(r#"{{"$type": "lr/task/v1", "title": "T", "context": "/foreign/{slug}"}}"#);
    let wrote = super::board_with(
        boards.board.workdir(),
        None,
        &["put", "/vendor/tasks/t"],
        task.as_bytes(),
    );
    assert_eq!(wrote.code, 0, "{}", text(&wrote.stderr));
    let read = json!({"ref": at, "task": "/vendor/tasks/t"});
    for change in [
        None,
        Some(r#"{"$type": "lr/project/v1", "title": "renamed"}"#),
    ] {
        if let Some(changed) = change {
            boards.board.write("projects/p.json", Item::File(changed));
        }
        let listed = boards.data(&["foreign", "list"]);
        let state = listed[0]["state"].clone();
        let probed = probe(read.clone());
        assert_eq!(probed["output"]["state"], state, "{probed}");
        assert_eq!(probed["output"]["refs"], json!([state]), "{probed}");
    }
}

#[test]
fn foreign_list_cut_by_limit_ends_its_rows_with_the_count_line_naming_all() {
    let boards = Boards::new();
    (boards.board).write(
        "projects/r.json",
        Item::File(r#"{"$type": "lr/project/v1"}"#),
    );
    boards.data(&["foreign", "add", "/projects/p", "--into", "/vendor/tasks/t"]);
    boards.data(&["foreign", "add", "/projects/r", "--into", "/vendor/tasks/u"]);
    let cut = boards.run(&["foreign", "list", "--limit", "1"]);
    assert_eq!(cut.code, 0, "{}", text(&cut.stderr));
    assert_eq!(
        text(&cut.stdout).lines().count(),
        1,
        "{}",
        text(&cut.stdout)
    );
    assert_eq!(
        text(&cut.stderr).lines().next(),
        Some("1 of 2 foreign refs; `board foreign list --all` prints every one"),
        "{}",
        text(&cut.stderr)
    );
}
