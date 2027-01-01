//! `board refs --field`, and the budget of a `refs` run.

use board_model::{Code, Fields, LogicalPath};
use board_ops::{Absent, CheckError, RefsError, RefsReport};
use board_scenario::{Item, Scenario};
use board_tree::{GitError, ResolveError};

use super::{answers, board, board_in, json, text};
use board_cli::render::{self, Printer};
use board_cli::report::Output;

/// A board whose /hub refers to a project through a link, a markdown file,
/// nothing, and a task its schema refuses.
fn hub() -> Scenario {
    let scenario = board();
    scenario
        .write(
            ".board/types/x/hub/v1.schema.json",
            Item::File(
                r#"{"type": "object", "properties": {"see": {"type": "array", "items": {"type": "string", "format": "board-ref"}}}}"#,
            ),
        )
        .write(
            "links/l.json",
            Item::File(r#"{"$type": "board/mount/v1", "path": "/projects/p"}"#),
        )
        .write("notes.md", Item::File("# n\n"))
        .write(
            "tasks/bad.json",
            Item::File(r#"{"$type": "lr/task/v1", "status": "done"}"#),
        )
        .write(
            "hub.json",
            Item::File(
                r#"{"$type": "x/hub/v1", "see": ["/links/l", "/notes.md", "/zz", "/tasks/bad"]}"#,
            ),
        );
    scenario
}

#[test]
fn refs_fields_print_each_targets_values_or_its_code_on_every_from_line() {
    let ran = board_in(
        hub().workdir(),
        &["refs", "/hub", "--field", "/status", "--field", "/$type"],
    );
    assert_eq!((ran.code, ran.error), (0, None));
    assert_eq!(
        text(&ran.stdout),
        "from /see/0 /links/l ok target=- \"/status\"=absent \"/$type\"=\"lr/project/v1\"\n\
         from /see/1 /notes.md ok target=board::record::not_a_record\n\
         from /see/2 /zz degraded board::ref::dangling\n\
         from /see/3 /tasks/bad ok target=board::record::invalid \"/status\"=\"done\" \"/$type\"=\"lr/task/v1\"\n"
    );
    let without = board_in(hub().workdir(), &["refs", "/hub"]);
    assert!(
        text(&without.stdout).starts_with("from /see/0 /links/l ok\nfrom /see/1"),
        "no fields, no values"
    );
}

#[test]
fn refs_fields_json_matches_its_golden_bytes() {
    let scenario = hub();
    let ran = board_in(
        scenario.workdir(),
        &[
            "refs", "/hub", "--field", "/status", "--field", "/$type", "--limit", "4", "--json",
        ],
    );
    assert_eq!((ran.code, ran.error), (0, None));
    let root = std::fs::canonicalize(scenario.workdir()).unwrap();
    let printed = text(&ran.stdout).replace(&root.display().to_string(), "<root>");
    assert_eq!(printed, GOLDEN_FIELDS);
}

/// `board refs /hub --field /status --field /$type --limit 4 --json`, with
/// the board's root as `<root>`.
const GOLDEN_FIELDS: &str = r#"{"schema":"board/refs-report/v2","data":[{"from":[{"link":false,"location":{"display":"/projects/p","path":"projects/p.json","pointers":[{"path":"links/l.json","repository":"<root>","source":"worktree"}],"repository":"<root>","source":"worktree"},"pointer":"/see/0","status":"ok","target":"/links/l","values":[{"absent":true,"pointer":"/status"},{"pointer":"/$type","value":"lr/project/v1"}]},{"link":false,"location":{"display":"/notes.md","path":"notes.md","pointers":[],"repository":"<root>","source":"worktree"},"pointer":"/see/1","status":"ok","target":"/notes.md","target_code":"board::record::not_a_record"},{"code":"board::ref::dangling","link":false,"location":null,"pointer":"/see/2","status":"degraded","target":"/zz"},{"link":false,"location":{"display":"/tasks/bad","path":"tasks/bad.json","pointers":[],"repository":"<root>","source":"worktree"},"pointer":"/see/3","status":"ok","target":"/tasks/bad","target_code":"board::record::invalid","values":[{"pointer":"/status","value":"done"},{"pointer":"/$type","value":"lr/task/v1"}]}],"location":{"display":"/hub","path":"hub.json","pointers":[],"repository":"<root>","source":"worktree"},"missing":null,"to":[],"total":4,"truncated":false}],"failures":[]}
"#;

#[test]
fn a_field_that_is_not_a_json_pointer_refuses_the_run_and_its_twin_that_is_one_is_admitted() {
    let scenario = hub();
    let run = |field: &str| {
        let arguments = ["refs", "/hub", "--field", field, "--limit", "1"];
        board_in(scenario.workdir(), &arguments)
    };
    for (refused, admitted) in [("status", "/status"), ("/a~2", "/a~1"), ("/a~", "/a~0")] {
        let ran = run(refused);
        assert_eq!(
            (ran.code, ran.error.as_deref()),
            (2, Some("board::cli::usage")),
            "{refused}"
        );
        assert_eq!(
            text(&ran.stderr),
            format!(
                "error: invalid value '{refused}' for '--field <POINTER>': \
                 must be a JSON pointer, such as /status, or /a~1b for the key a/b: empty or \
                 starting with /, with ~ only as ~0 or ~1\n\
                 \x20 help:  run `board refs -h`\n\
                 \x20 code:  board::cli::usage\n"
            )
        );
        let ran = run(admitted);
        assert_eq!((ran.code, ran.error), (0, None), "{admitted}");
        assert_eq!(
            text(&ran.stdout),
            format!("from /see/0 /links/l ok target=- \"{admitted}\"=absent\n")
        );
    }
    let ran = run("");
    assert_eq!((ran.code, ran.error), (0, None), "the empty pointer");
    assert!(text(&ran.stdout).contains(r#" target=- ""={"$type":"lr/project/v1""#));
}

#[test]
fn refs_refuses_the_view_flag_fields_and_its_twin_field_is_read_as_a_pointer() {
    let scenario = hub();
    let refused = board_in(
        scenario.workdir(),
        &["refs", "/hub", "--json", "--fields", "text"],
    );
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (2, Some("board::cli::usage")),
        "{}",
        text(&refused.stderr)
    );
    assert!(
        text(&refused.stdout).contains(
            "--fields selects the columns of a table, and this command's rows have no columns"
        ),
        "{}",
        text(&refused.stdout)
    );

    let admitted = board_in(
        scenario.workdir(),
        &["refs", "/hub", "--json", "--field", "/status"],
    );
    assert_eq!((admitted.code, admitted.error), (0, None));
    let root = std::fs::canonicalize(scenario.workdir()).unwrap();
    let printed = text(&admitted.stdout).replace(&root.display().to_string(), "<root>");
    assert_eq!(printed, GOLDEN_STATUS);
}

/// `board refs /hub --json --field /status`, with the board's root as
/// `<root>`, as Board printed it on crumbkit 0.3.1.
const GOLDEN_STATUS: &str = r#"{"schema":"board/refs-report/v2","data":[{"from":[{"link":false,"location":{"display":"/projects/p","path":"projects/p.json","pointers":[{"path":"links/l.json","repository":"<root>","source":"worktree"}],"repository":"<root>","source":"worktree"},"pointer":"/see/0","status":"ok","target":"/links/l","values":[{"absent":true,"pointer":"/status"}]},{"link":false,"location":{"display":"/notes.md","path":"notes.md","pointers":[],"repository":"<root>","source":"worktree"},"pointer":"/see/1","status":"ok","target":"/notes.md","target_code":"board::record::not_a_record"},{"code":"board::ref::dangling","link":false,"location":null,"pointer":"/see/2","status":"degraded","target":"/zz"},{"link":false,"location":{"display":"/tasks/bad","path":"tasks/bad.json","pointers":[],"repository":"<root>","source":"worktree"},"pointer":"/see/3","status":"ok","target":"/tasks/bad","target_code":"board::record::invalid","values":[{"pointer":"/status","value":"done"}]}],"location":{"display":"/hub","path":"hub.json","pointers":[],"repository":"<root>","source":"worktree"},"missing":null,"to":[],"total":4,"truncated":false}],"failures":[]}
"#;

/// A `from` line's fields read back: its target's code, then each pointer
/// with its value, or `None` where it is absent.
fn read_fields(line: &str) -> (String, Vec<(String, Option<serde_json::Value>)>) {
    let rest = &line[line.find(" target=").unwrap() + " target=".len()..];
    let (code, mut rest) = rest.split_once(' ').unwrap_or((rest, ""));
    let mut values = Vec::new();
    while !rest.is_empty() {
        let mut pointers = serde_json::Deserializer::from_str(rest).into_iter::<String>();
        let pointer = pointers.next().unwrap().unwrap();
        rest = rest[pointers.byte_offset()..].strip_prefix('=').unwrap();
        let value = if let Some(after) = rest.strip_prefix("absent") {
            rest = after;
            None
        } else {
            let mut found = serde_json::Deserializer::from_str(rest).into_iter();
            let value = found.next().unwrap().unwrap();
            rest = &rest[found.byte_offset()..];
            Some(value)
        };
        rest = rest.strip_prefix(' ').unwrap_or(rest);
        values.push((pointer, value));
    }
    (code.to_owned(), values)
}

#[test]
fn a_from_line_reads_back_when_a_pointer_holds_a_space_and_an_equals_and_a_value_holds_target() {
    let scenario = board();
    scenario
        .write(
            ".board/types/x/note/v1.schema.json",
            Item::File(
                r#"{"type": "object", "properties": {"see": {"type": "string", "format": "board-ref"}}}"#,
            ),
        )
        .write(
            "n.json",
            Item::File(r#"{"$type": "x/note/v1", "a b=c": "x target=y", "see": "/m"}"#),
        )
        .write(
            "m.json",
            Item::File(r#"{"$type": "x/note/v1", "a b=c": "a b target=x", "see": "/n"}"#),
        );
    let ran = board_in(
        scenario.workdir(),
        &["refs", "/n", "--field", "/a b=c", "--field", "/none"],
    );
    let stdout = text(&ran.stdout);
    let from = stdout.lines().next().unwrap();
    assert_eq!(
        from,
        r#"from /see /m ok target=- "/a b=c"="a b target=x" "/none"=absent"#
    );
    let read = (
        "-".to_owned(),
        vec![
            ("/a b=c".to_owned(), Some(serde_json::json!("a b target=x"))),
            ("/none".to_owned(), None),
        ],
    );
    assert_eq!(read_fields(from), read);
}

#[test]
fn refs_help_names_the_path_limit_the_cli_uses() {
    let paths = format!("At most {} paths", board_ops::MAX_LIMIT);
    assert!(render::REFS_HELP.contains(&paths), "{paths}");
}

fn paths(texts: &[&str]) -> Vec<LogicalPath> {
    texts.iter().map(|path| path.parse().unwrap()).collect()
}

#[test]
fn a_check_that_cannot_run_refuses_the_whole_run_and_a_path_refused_alone_does_not() {
    let paths = paths(&["/a", "/b"]);
    let failed = || {
        let source = ResolveError::Git(GitError::NoWorkingTree {
            repository: "/board".into(),
        });
        RefsError::Check {
            source: CheckError::Scope { source },
        }
    };
    let alone = || RefsError::Read {
        source: board_ops::ReadError::NotARecord {
            path: "/b".parse().unwrap(),
        },
    };
    let answers =
        |second: RefsError| -> [Result<RefsReport, RefsError>; 2] { [Err(alone()), Err(second)] };
    let refused = render::refs(
        Printer::of(true, &[]),
        &paths,
        answers(failed()).into_iter(),
        None,
        &std::convert::identity,
    );
    let refused = json(&refused);
    assert_eq!(refused["schema"], "board/failure/v1");
    assert_eq!(refused["code"], failed().code().as_str());
    let admitted = render::refs(
        Printer::of(true, &[]),
        &paths,
        answers(alone()).into_iter(),
        None,
        &std::convert::identity,
    );
    assert_eq!(json(&admitted)["schema"], "board/refs-report/v2");
    assert_eq!(
        super::answers(&admitted)[1]["code"],
        "board::record::not_a_record"
    );
}

/// Whether /projects/p, the target of /hub's first reference, changes after
/// the first answer and so after the check.
#[derive(Clone, Copy, PartialEq)]
enum Target {
    Changed,
    Unchanged,
}

/// `board refs /projects/p /hub --field /status` in `format`, with
/// /projects/p changed after the check when `target` says so. With the
/// board's trace of the run.
fn changed_between(target: Target, format: bool) -> (Output, board_ops::Trace) {
    let scenario = hub();
    let board = board_ops::Board::open(scenario.workdir(), None).unwrap();
    let paths = paths(&["/projects/p", "/hub"]);
    let fields = ["/status".to_owned()];
    let mut answered = 0;
    let answers = board
        .refs(&paths, Absent::Refuse, &fields, Some(1), None)
        .unwrap()
        .inspect(|_| {
            answered += 1;
            if target == Target::Changed && answered == 1 {
                scenario.write(
                    "projects/p.json",
                    Item::File(r#"{"$type": "lr/project/v1", "status": "new"}"#),
                );
            }
        });
    let output = render::refs(
        Printer::of(format, &["refs"]),
        &paths,
        answers,
        Some(1),
        &std::convert::identity,
    );
    (output, board.take_trace())
}

#[test]
fn a_target_changed_after_the_check_prints_target_changed_without_values_and_its_twin_its_values() {
    let from = |fields: &str| format!("\n==> /hub <==\nfrom /see/0 /links/l ok {fields}\n");
    let (changed, record) = changed_between(Target::Changed, false);
    assert_eq!(
        (changed.code, text(&changed.stdout)),
        (
            0,
            format!(
                "==> /projects/p <==\nto /hub /see/0\n{}",
                from("target=board::refs::target_changed")
            )
        )
    );
    assert_eq!(record.work.get("target_changed"), Some(&1));
    let (unchanged, record) = changed_between(Target::Unchanged, false);
    assert_eq!(
        (unchanged.code, text(&unchanged.stdout)),
        (
            0,
            format!(
                "==> /projects/p <==\nto /hub /see/0\n{}",
                from("target=- \"/status\"=absent")
            )
        )
    );
    assert_eq!(record.work.get("target_changed"), None);
    assert_eq!(
        Code::RefsTargetChanged.hint(&Fields::default()),
        "the target's file changed during this run, so its values were not read; \
         run the same board refs again. If every run refuses it, delete the board's \
         directory under `$XDG_CACHE_HOME/board/` or `~/.cache/board/` so the index \
         is rebuilt from the tree, and if it persists, report it"
    );
}

#[test]
fn a_target_changed_after_the_check_has_its_code_and_no_values_in_json_and_its_twin_has_values() {
    let first = |target| {
        let answers = answers(&changed_between(target, true).0);
        answers[1]["from"][0].clone()
    };
    let changed = first(Target::Changed);
    assert_eq!(changed["target_code"], "board::refs::target_changed");
    assert_eq!(changed.get("values"), None);
    let unchanged = first(Target::Unchanged);
    assert_eq!(unchanged.get("target_code"), None);
    assert_eq!(
        unchanged["values"],
        serde_json::json!([{"pointer": "/status", "absent": true}])
    );
}

#[test]
fn a_mount_pointer_in_a_location_names_the_ref_it_follows_and_a_link_pointer_names_none() {
    let library = Scenario::new();
    let commit = library.commit(&[("README.md", "L.\n")]);
    let scenario = board();
    scenario
        .write(
            "repos/lib.json",
            Item::File(&board_scenario::seed::mount_of(&library.path(), commit)),
        )
        .write(
            "links/l.json",
            Item::File(r#"{"$type": "board/mount/v1", "path": "/repos/lib"}"#),
        );
    let pointers = |path: &str| {
        let output = board_in(scenario.workdir(), &["--json", "refs", path]);
        json(&output)["data"][0]["location"]["pointers"].clone()
    };
    let mounted = pointers("/repos/lib");
    assert_eq!(mounted[0]["path"], "repos/lib.json");
    assert_eq!(mounted[0]["follow"], "main");
    let linked = pointers("/links/l");
    assert_eq!(linked[0]["path"], "links/l.json");
    assert!(linked[0].get("follow").is_none(), "{linked}");
    assert_eq!(linked[1]["follow"], "main");
}
