//! The shipped workflow and rules code run beside a test capability that
//! reaches inside it: `race`, which moves a change between another
//! `workflow.next`'s read and its write, and `table`, which matches GLOB
//! patterns with the rules plugin's matcher so SQLite can judge it.

use board_ops::{BuiltIn, Folder, Plugin, Shipped};

use super::*;

/// The workflow plugin's code, with `race`: it reads the change as
/// `workflow.next` does, lets a nested `workflow.next` move it first, then
/// writes its own move from the stale read.
static RACER_CODE: Shipped = Shipped {
    plugin: "workflow",
    source: concat!(
        include_str!("../../../../plugins/workflow/main.star"),
        "
def race(input):
    stale = _read_change(input['change'], 'next')
    out, err = board.call('workflow.next', {'change': input['change']})
    if err != None:
        refuse('workflow::race::first', err['message'])
    return _move(stale, input)
"
    ),
    modules: &[],
    summary: "The workflow plugin, with a racing capability.",
    capabilities: &["start", "brief", "next", "list", "race"],
    types: &["workflow/workflow/v1", "changes/change/v3"],
    programs: &[],
};

/// `table`, which gives each pattern and text pair that the rules plugin's
/// matcher matches.
static GLOBBER_CODE: Shipped = Shipped {
    plugin: "globber",
    source: "\
load('glob.star', 'glob')

def table(input):
    return {'matched': [pair for pair in input['pairs'] if glob(pair[0], pair[1])]}
",
    modules: &[(
        "glob.star",
        include_str!("../../../../plugins/rules/glob.star"),
    )],
    summary: "The rules plugin's matcher.",
    capabilities: &["table"],
    types: &[],
    programs: &[],
};

const GLOBBER_MANIFEST: &str = r#"{
  "$type": "board/plugin-manifest/v1",
  "name": "globber",
  "version": "0.1.0",
  "description": "Matches GLOB patterns.",
  "capabilities": [
    {"name": "table", "description": "Match pairs.", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object"}, "timeout": 30, "annotations": {"readOnlyHint": true}}
  ]
}"#;

static GLOBBER: Folder = Folder {
    manifest: GLOBBER_MANIFEST,
    schemas: &[],
    code: Some(&GLOBBER_CODE),
};

/// The workflow plugin's manifest with only the types the race writes and
/// reads, and the `race` capability added.
fn racer_manifest() -> &'static str {
    let mut manifest: Value =
        serde_json::from_str(include_str!("../../../../plugins/workflow/plugin.json")).unwrap();
    manifest["types"] = json!(["workflow/workflow/v1", "changes/change/v3"]);
    // start, brief, next and list; the approval capabilities write a type
    // the racer does not ship.
    manifest["capabilities"].as_array_mut().unwrap().truncate(4);
    let mut race = manifest["capabilities"][2].clone();
    race["name"] = json!("race");
    manifest["capabilities"].as_array_mut().unwrap().push(race);
    Box::leak(manifest.to_string().into_boxed_str())
}

/// Every plugin the tests run: the racing workflow plugin, the globber, and
/// the tasks plugin Board ships.
fn plugins() -> BuiltIn {
    let racer: &'static Folder = Box::leak(Box::new(Folder {
        manifest: racer_manifest(),
        schemas: &[
            (
                "workflow/workflow/v1",
                include_str!("../../../../plugins/workflow/types/workflow/workflow/v1.schema.json"),
            ),
            (
                "changes/change/v3",
                include_str!("../../../../plugins/workflow/types/changes/change/v3.schema.json"),
            ),
        ],
        code: Some(&RACER_CODE),
    }));
    let tasks = (board_plugins::BUILT_IN.0.iter())
        .find(|plugin| plugin.manifest().name.as_str() == "tasks")
        .copied()
        .unwrap();
    let plugins: Vec<&'static dyn Plugin> = vec![racer, &GLOBBER, tasks];
    BuiltIn(Box::leak(plugins.into_boxed_slice()))
}

/// A board that does not commit, enabling `enabled`, and an index cache.
struct Racing {
    board: Scenario,
    cache: tempfile::TempDir,
    built_in: BuiltIn,
}

impl Racing {
    fn new(enabled: &[&str]) -> Self {
        let racing = Self {
            board: Scenario::new(),
            cache: tempfile::tempdir().unwrap(),
            built_in: plugins(),
        };
        let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
        racing.board.write(".board/board.json", Item::File(config));
        for plugin in enabled {
            let output = racing.run(&["plugin", "enable", plugin]);
            assert_eq!(output.code, 0, "{}", text(&output.stderr));
        }
        racing
    }

    fn run(&self, arguments: &[&str]) -> Output {
        self.run_in(arguments, "")
    }

    /// `board <arguments>` with `stdin` on its standard input.
    fn run_in(&self, arguments: &[&str], stdin: &str) -> Output {
        let context = Context {
            start: self.board.workdir().to_path_buf(),
            home: None,
            cache: Some(self.cache.path().to_path_buf()),
            plugins: None,
            boards: None,
            environment: board_plugin::Environment {
                path: Some("/usr/bin:/bin".into()),
                ..board_plugin::Environment::default()
            },
            terminal: false,
            shows_person: false,
            built_in: self.built_in,
        };
        let arguments = std::iter::once(BINARY_NAME)
            .chain(arguments.iter().copied())
            .map(OsString::from);
        run(
            arguments,
            &context,
            &mut stdin.as_bytes(),
            &mut Ran::default(),
        )
    }

    /// `board --json <arguments>`'s document.
    fn json(&self, arguments: &[&str]) -> (u8, Value) {
        self.json_in(arguments, "")
    }

    /// `board --json <arguments>`'s document, with `stdin` on its input.
    fn json_in(&self, arguments: &[&str], stdin: &str) -> (u8, Value) {
        let arguments: Vec<&str> = std::iter::once("--json")
            .chain(arguments.iter().copied())
            .collect();
        let output = self.run_in(&arguments, stdin);
        (output.code, json(&output))
    }
}

#[test]
fn a_next_whose_change_moved_after_its_read_is_refused_and_the_first_move_stands() {
    let racing = Racing::new(&["tasks", "workflow"]);
    racing.board.write(
        "workflows/w.json",
        Item::File(
            r#"{"$type": "workflow/workflow/v1", "title": "W", "steps": [
                {"name": "plan", "actor": "agent", "brief": "Plan."},
                {"name": "build", "actor": "agent", "brief": "Build."},
                {"name": "review", "actor": "agent", "brief": "Review."}]}"#,
        ),
    );
    racing.board.write(
        "tasks/t.md",
        Item::File("---\n$type: \"tasks/task/v3\"\ntitle: \"T\"\nstatus: \"open\"\n---\n"),
    );
    let (code, started) = racing.json(&[
        "call",
        "workflow.start",
        "--task",
        "/tasks/t.md",
        "--workflow",
        "/workflows/w",
    ]);
    assert_eq!(code, 0, "{started}");
    let (code, refused) = racing.json(&["call", "workflow.race", "--change", "/changes/t"]);
    assert_ne!(code, 0, "{refused}");
    let change: Value = serde_json::from_str(
        &std::fs::read_to_string(racing.board.workdir().join("changes/t.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(change["step"], "build", "{refused}");
    // Its twin: a next that reads the change after the first move admits.
    let (code, moved) = racing.json(&["call", "workflow.next", "--change", "/changes/t"]);
    assert_eq!(code, 0, "{moved}");
    assert_eq!(moved["data"]["output"]["step"], "review");
}

/// Patterns and texts for SQLite's quirks: sets, negated sets, ranges, a
/// `]` first in a set, a set with no `]`, `*` across `/`, and characters
/// past ASCII.
const PATTERNS: [&str; 34] = [
    "",
    "*",
    "**",
    "?",
    "a",
    "a*",
    "*a",
    "*a*",
    "a?c",
    "a*c",
    "a**c",
    "*?",
    "?*",
    "*?*c",
    "[ab]x",
    "[^ab]x",
    "[a-c]x",
    "[c-a]x",
    "[-a]x",
    "[a-]x",
    "[]]x",
    "[^]]x",
    "[]a]x",
    "[x",
    "*[x",
    "a*[bc]",
    "*[b]*",
    "a[*]c",
    "a[?]c",
    "src/*.rs",
    "src/*/f?.rs",
    "*/d0[0-1]/f09[^0-8].txt",
    "é*",
    "*ü?",
];

const TEXTS: [&str; 24] = [
    "",
    "a",
    "ab",
    "abc",
    "ac",
    "abbc",
    "ax",
    "bx",
    "cx",
    "dx",
    "-x",
    "]x",
    "[x",
    "a*c",
    "a?c",
    "src/a.rs",
    "src/b/f1.rs",
    "src/b/c/f1.rs",
    "x/d01/f099.txt",
    "x/d02/f099.txt",
    "x/d00/f098.txt",
    "éa",
    "aüb",
    "aü",
];

/// Every string of at most `length` characters drawn from `alphabet`.
fn strings(alphabet: &[char], length: usize) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut last = vec![String::new()];
    for _ in 0..length {
        last = (last.iter())
            .flat_map(|stem| alphabet.iter().map(move |c| format!("{stem}{c}")))
            .collect();
        all.extend(last.iter().cloned());
    }
    all
}

/// The SQL literal of `text`.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

#[test]
fn the_rules_plugins_glob_matches_what_sqlite_matches_for_every_pattern_and_text() {
    let racing = Racing::new(&["globber"]);
    let mut patterns: Vec<String> = PATTERNS.iter().map(|each| (*each).to_owned()).collect();
    patterns.extend(strings(&['a', 'b', '*', '?', '[', ']', '^', '-'], 3));
    let mut texts: Vec<String> = TEXTS.iter().map(|each| (*each).to_owned()).collect();
    texts.extend(strings(&['a', 'b', ']', '-', '^'], 2));
    let table = |each: &[String]| {
        let rows: Vec<String> = each
            .iter()
            .map(|text| format!("({})", quoted(text)))
            .collect();
        rows.join(", ")
    };
    let sql = format!(
        "SELECT p.column1, t.column1 FROM (VALUES {}) p, (VALUES {}) t \
         WHERE t.column1 GLOB p.column1",
        table(&patterns),
        table(&texts)
    );
    let (code, queried) = racing.json(&["query", "--all", &sql]);
    assert_eq!(code, 0, "{queried}");
    let pairs = |rows: &Value| -> BTreeSet<(String, String)> {
        (rows.as_array().unwrap().iter())
            .map(|row| {
                (
                    row[0].as_str().unwrap().to_owned(),
                    row[1].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };
    let sqlite = pairs(&queried["data"]);
    assert!(!sqlite.is_empty());
    let every: Vec<Value> = (patterns.iter())
        .flat_map(|pattern| texts.iter().map(move |text| json!([pattern, text])))
        .collect();
    let input = json!({"pairs": every}).to_string();
    let (code, matched) = racing.json_in(&["call", "globber.table"], &input);
    assert_eq!(code, 0, "{matched}");
    let starlark = pairs(&matched["data"]["output"]["matched"]);
    let only_sqlite: Vec<_> = sqlite.difference(&starlark).take(10).collect();
    let only_starlark: Vec<_> = starlark.difference(&sqlite).take(10).collect();
    assert!(
        only_sqlite.is_empty() && only_starlark.is_empty(),
        "(pattern, text) pairs SQLite matches and Starlark does not: {only_sqlite:?}; \
         that Starlark matches and SQLite does not: {only_starlark:?}"
    );
}
