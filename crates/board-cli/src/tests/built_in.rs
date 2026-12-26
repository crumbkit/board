//! The plugins built into the binary, run in-process: boundary, rules,
//! plans, prompts, requests, evals, review, runs and share, beside installed
//! plugins.

use std::collections::BTreeMap;

use super::plugins::{TASKS, installed};
use super::*;

/// Runs `board` in `directory` with the binary's built-in plugins and those
/// installed in `data`, if any, and returns what the run recorded.
pub(super) fn built_in(
    directory: &Path,
    data: Option<&Scenario>,
    arguments: &[&str],
) -> (Output, Ran) {
    cached(directory, data, None, arguments)
}

/// Runs `board` as [`built_in`] does, keeping its index in `cache`, or in
/// memory without one.
fn cached(
    directory: &Path,
    data: Option<&Scenario>,
    cache: Option<&Path>,
    arguments: &[&str],
) -> (Output, Ran) {
    cached_with(directory, data, cache, PATH, &[], arguments, b"")
}

/// The `PATH` the built-in plugins' processes see.
const PATH: &str = "/usr/bin:/bin";

/// [`cached`] with `path` as the `PATH`, `inherited` as the variables Board
/// inherited, and `stdin` as the standard input.
fn cached_with(
    directory: &Path,
    data: Option<&Scenario>,
    cache: Option<&Path>,
    path: &str,
    inherited: &[(&str, &str)],
    arguments: &[&str],
    stdin: &[u8],
) -> (Output, Ran) {
    let environment = environment(path, inherited);
    ran_in(directory, data, cache, environment, arguments, stdin)
}

/// The environment of a Board whose `PATH` is `path` and that inherited
/// `inherited`.
fn environment(path: &str, inherited: &[(&str, &str)]) -> board_plugin::Environment {
    board_plugin::Environment {
        path: Some(path.into()),
        inherited: (inherited.iter())
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect(),
        ..board_plugin::Environment::default()
    }
}

/// `environment` with the built `board` as the Board a plugin runs, which
/// reads its config, keeps its index and writes its usage log under `home`,
/// never in the developer's.
fn running_board(environment: board_plugin::Environment, home: &Path) -> board_plugin::Environment {
    let mut inherited = environment.inherited.clone();
    inherited.or_insert("XDG_STATE_HOME", home.into());
    board_plugin::Environment {
        binary: Some(super::help::binary().into()),
        inherited,
        cache: Some(home.into()),
        config: Some(home.into()),
        ..environment
    }
}

/// [`cached_with`] with the whole `environment` Board runs with.
pub(super) fn ran_in(
    directory: &Path,
    data: Option<&Scenario>,
    cache: Option<&Path>,
    environment: board_plugin::Environment,
    arguments: &[&str],
    stdin: &[u8],
) -> (Output, Ran) {
    let built_in = board_plugins::BUILT_IN;
    ran_in_built(
        directory,
        data,
        cache,
        environment,
        arguments,
        stdin,
        built_in,
    )
}

/// [`ran_in`] with `built_in` as the plugins built into Board.
pub(super) fn ran_in_built(
    directory: &Path,
    data: Option<&Scenario>,
    cache: Option<&Path>,
    environment: board_plugin::Environment,
    arguments: &[&str],
    stdin: &[u8],
    built_in: board_ops::BuiltIn,
) -> (Output, Ran) {
    let context = Context {
        start: directory.to_path_buf(),
        home: None,
        cache: cache.map(Path::to_path_buf),
        plugins: data.map(|data| data.workdir().join("plugins")),
        boards: None,
        environment,
        terminal: false,
        shows_person: false,
        built_in,
    };
    let arguments = std::iter::once(BINARY_NAME)
        .chain(arguments.iter().copied())
        .map(OsString::from);
    let mut ran = Ran::default();
    let output = run(arguments, &context, &mut &stdin[..], &mut ran);
    (output, ran)
}

/// `plugin list --json`'s row for `name`.
fn listed(board: &Scenario, data: &Scenario, name: &str) -> Value {
    let (output, _) = built_in(board.workdir(), Some(data), &["plugin", "list", "--json"]);
    let rows = json(&output)["data"].as_array().unwrap().clone();
    (rows.into_iter()).find(|row| row["name"] == name).unwrap()
}

#[test]
fn a_built_in_plugin_is_listed_without_a_program_to_run_and_an_installed_one_keeps_its_own() {
    let (board, data) = installed();
    let chores = TASKS.replace(r#""tasks""#, r#""chores""#);
    data.write("plugins/chores/plugin.json", Item::File(&chores));
    assert_eq!(listed(&board, &data, "plans").get("run"), None);
    assert_eq!(listed(&board, &data, "chores")["run"], json!(["./run"]));
}

#[test]
fn an_installed_copy_of_a_built_in_plugin_is_listed_with_its_directory_and_one_under_another_name_is_not()
 {
    for (name, shadowed) in [("plans", true), ("tusks", false)] {
        let (board, data) = installed();
        let manifest = TASKS.replace(r#""tasks""#, &format!("{name:?}"));
        data.write(
            &format!("plugins/{name}/plugin.json"),
            Item::File(&manifest),
        );
        let directory = data.workdir().join("plugins").join(name);
        let row = listed(&board, &data, "plans");
        let (output, _) = built_in(board.workdir(), Some(&data), &["plugin", "list"]);
        let line = (text(&output.stdout).lines())
            .find(|line| line.contains(" plans "))
            .unwrap()
            .to_owned();
        if shadowed {
            assert_eq!(row["code"], "board::plugin::duplicate");
            assert_eq!(row["shadows"], json!(directory.display().to_string()));
            let expected = format!(
                "degraded board::plugin::duplicate plans 0.3.0 disabled: installed again at {} offers open, answer, withdraw, waiting, sweep, ask, decide, decisions-without-why",
                directory.display()
            );
            assert_eq!(line, expected);
        } else {
            assert_eq!((row.get("code"), row.get("shadows")), (None, None));
            assert_eq!(
                line,
                "ok plans 0.3.0 disabled offers open, answer, withdraw, waiting, sweep, ask, decide, decisions-without-why"
            );
        }
    }
}

/// Board no longer ships the map, service-map, places, schedules and
/// foreign plugins, so no build has them built in and no skill of theirs
/// ships; a plugin Board still ships, such as tasks, is built in.
#[test]
fn no_build_has_the_removed_plugins_and_one_still_shipped_is_built_in() {
    let names: Vec<String> = (board_plugins::BUILT_IN.0.iter())
        .map(|plugin| plugin.manifest().name.as_str().to_owned())
        .collect();
    for removed in ["map", "service-map", "places", "schedules", "foreign"] {
        assert!(
            !names.iter().any(|name| name == removed),
            "{removed} is built in"
        );
        let skill = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../plugins/{removed}"));
        assert!(!skill.exists(), "{} ships", skill.display());
    }
    assert!(names.iter().any(|name| name == "tasks"), "{names:?}");
}

/// MCP's defaults make a capability destructive, not idempotent and
/// open-world unless it says otherwise, so every built-in capability states
/// whether it only reads, whether it may overwrite what is there, whether a
/// repeat changes nothing more, and whether it reaches beyond the boards
/// and the checkout.
#[test]
fn every_built_in_capability_states_all_four_effect_hints() {
    let unstated: Vec<String> = (board_plugins::BUILT_IN.0.iter())
        .map(|plugin| plugin.manifest())
        .flat_map(|manifest| {
            (manifest.capabilities.into_iter())
                .filter(|capability| {
                    capability.annotations.as_ref().is_none_or(|hints| {
                        [
                            hints.read_only_hint,
                            hints.destructive_hint,
                            hints.idempotent_hint,
                            hints.open_world_hint,
                        ]
                        .contains(&None)
                    })
                })
                .map(move |capability| format!("{}.{}", manifest.name, capability.name))
        })
        .collect();
    assert_eq!(unstated, Vec::<String>::new());
}

/// A board that enables plans, holding an open question under
/// `projects/a` and another under `projects/b`.
fn questions() -> Scenario {
    let board = Scenario::new();
    let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
    board.write(".board/board.json", Item::File(config));
    let (output, _) = built_in(board.workdir(), None, &["plugin", "enable", "plans"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    for project in ["a", "b"] {
        let question = json!({
            "$type": "plans/question/v1",
            "question": "Which way?",
            "by": {"session": "local_0a1b"},
            "asked": "2026-10-01T09:00:00Z",
            "status": "open",
        });
        let path = format!("projects/{project}/questions/q.json");
        board.write(&path, Item::File(&question.to_string()));
    }
    board
}

#[test]
fn call_plans_open_reads_its_context_flag_from_the_current_directory_and_starts_no_process() {
    let board = questions();
    let projects = board.workdir().join("projects");
    for (path, expected) in [
        ("a", "/projects/a/questions/q"),
        ("b", "/projects/b/questions/q"),
    ] {
        let arguments = ["--json", "call", "plans.open", "--context", path];
        let (output, ran) = built_in(&projects, None, &arguments);
        assert_eq!(output.code, 0, "{}", text(&output.stdout));
        let questions = &json(&output)["data"]["output"]["questions"];
        assert_eq!(questions.as_array().unwrap().len(), 1, "{questions}");
        assert_eq!(questions[0]["path"], expected);
        assert_eq!(ran.trace.work.get("started"), Some(&0));
    }
}

/// A question of plans in `status`, as its schema admits it.
fn question(status: &str) -> String {
    let question = json!({
        "$type": "plans/question/v1",
        "question": "Which way?",
        "by": {"session": "local_0a1b"},
        "asked": "2026-10-01T09:00:00Z",
        "status": status,
    });
    question.to_string()
}

#[test]
fn call_plans_open_answers_from_a_warm_index_as_from_a_cold_one_after_the_mount_moves() {
    let board = questions();
    let library = Scenario::new();
    let first = library.commit(&[("questions/l.json", &question("open"))]);
    let second = library.commit(&[("notes.md", "No questions.")]);
    let mount = |commit| {
        let repo = library.path();
        let mount =
            json!({"$type": "board/mount/v1", "repo": repo, "follow": "main", "commit": commit});
        mount.to_string()
    };
    board.write("vendor.json", Item::File(&mount(first.to_string())));
    let cache = tempfile::tempdir().unwrap();
    let answer = |cache: Option<&Path>| {
        let arguments = ["--json", "call", "plans.open", "--limit", "20"];
        let (output, _) = cached(board.workdir(), None, cache, &arguments);
        assert_eq!(output.code, 0, "{}", text(&output.stdout));
        json(&output)["data"]["output"].clone()
    };
    let before = answer(Some(cache.path()));
    board
        .write("vendor.json", Item::File(&mount(second.to_string())))
        .write("projects/c/questions/q.json", Item::File(&question("open")))
        .write("projects/a/questions/q.json", Item::Deleted);
    let warm = answer(Some(cache.path()));
    assert_ne!(warm, before, "the change is seen");
    assert_eq!(warm, answer(None));
}

#[test]
fn call_plans_open_help_lists_its_input_as_flags() {
    let board = questions();
    let (output, _) = built_in(board.workdir(), None, &["call", "plans.open", "--help"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let help = text(&output.stdout);
    for flag in [
        "--context",
        "--limit",
        "The questions of a context whose status is open",
    ] {
        assert!(help.contains(flag), "{flag}: {help}");
    }
}

#[test]
fn call_plans_answer_help_lists_its_input_as_flags() {
    let board = questions();
    let (output, _) = built_in(board.workdir(), None, &["call", "plans.answer", "--help"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let help = text(&output.stdout);
    for flag in [
        "--path",
        "--option",
        "--words",
        "--session",
        "--program",
        "--person",
        "--written_by",
        "Record the owner's answer to an open question",
    ] {
        assert!(help.contains(flag), "{flag}: {help}");
    }
}

/// An eval about gix in `status`, as its schema admits it.
fn eval(status: &str) -> String {
    let eval = json!({
        "$type": "evals/eval/v1",
        "question": "Is gix faster?",
        "subjects": ["GitoxideLabs/gitoxide"],
        "status": status,
    });
    eval.to_string()
}

/// A board that enables evals, holding a planned eval at `/evals/a`.
fn evals() -> Scenario {
    let board = Scenario::new();
    let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
    board.write(".board/board.json", Item::File(config));
    let (output, _) = built_in(board.workdir(), None, &["plugin", "enable", "evals"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    board.write("evals/a.json", Item::File(&eval("planned")));
    board
}

#[test]
fn call_evals_about_and_open_answer_from_a_warm_index_as_from_a_cold_one_after_evals_change() {
    let board = evals();
    let cache = tempfile::tempdir().unwrap();
    let answer = |cache: Option<&Path>, arguments: &[&str]| {
        let (output, ran) = cached(board.workdir(), None, cache, arguments);
        assert_eq!(output.code, 0, "{}", text(&output.stdout));
        assert_eq!(ran.trace.work.get("started"), Some(&0));
        json(&output)["data"]["output"].clone()
    };
    let calls: [&[&str]; 2] = [
        &[
            "--json",
            "call",
            "evals.about",
            "--subject",
            "GITOXIDELABS/GITOXIDE",
        ],
        &["--json", "call", "evals.open"],
    ];
    let before = calls.map(|arguments| answer(Some(cache.path()), arguments));
    board
        .write("evals/a.json", Item::File(&eval("abandoned")))
        .write("evals/b.json", Item::File(&eval("running")));
    for (arguments, before) in calls.iter().zip(before) {
        let warm = answer(Some(cache.path()), arguments);
        assert_ne!(warm, before, "the change is seen");
        assert_eq!(warm, answer(None, arguments));
    }
}

#[test]
fn call_evals_about_help_lists_its_input_as_flags() {
    let board = evals();
    let (output, _) = built_in(board.workdir(), None, &["call", "evals.about", "--help"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let help = text(&output.stdout);
    for flag in ["--limit", "--mount", "--subject", "whatever their status"] {
        assert!(help.contains(flag), "{flag}: {help}");
    }
}

/// A rule at `/rules/docs` on `docs/*.md` that says `requirement`.
fn docs_rule(requirement: &str) -> String {
    let rule = json!({
        "$type": "rules/rule/v2",
        "requirement": requirement,
        "purpose": "A test.",
        "paths": ["docs/*.md"],
    });
    rule.to_string()
}

/// The rules plugin's former name, as a board that has not migrated calls
/// it.
#[test]
fn call_controls_for_path_answers_from_a_warm_index_as_from_a_cold_one_after_a_rule_changes() {
    let board = Scenario::new();
    let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
    board.write(".board/board.json", Item::File(config));
    let (output, _) = built_in(board.workdir(), None, &["plugin", "enable", "controls"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    board
        .write("docs/a.md", Item::File("one two three"))
        .write("rules/docs.json", Item::File(&docs_rule("Short docs.")));
    let (cache, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let answer = |cache: Option<&Path>| {
        let arguments = [
            "--json",
            "call",
            "controls.for-path",
            "--path",
            "/docs/a.md",
        ];
        let environment = running_board(environment(PATH, &[]), home.path());
        let (output, ran) = ran_in(board.workdir(), None, cache, environment, &arguments, b"");
        assert_eq!(output.code, 0, "{}", text(&output.stdout));
        assert_eq!(ran.trace.work.get("started"), Some(&0));
        json(&output)["data"]["output"].clone()
    };
    let before = answer(Some(cache.path()));
    assert_eq!(before["rules"][0]["requirement"], "Short docs.");
    board.write("rules/docs.json", Item::File(&docs_rule("Shorter docs.")));
    let warm = answer(Some(cache.path()));
    assert_ne!(warm, before, "the change is seen");
    assert_eq!(warm["rules"][0]["requirement"], "Shorter docs.");
    assert_eq!(warm, answer(None));
}

/// A full run of a clean revision of `/suites/a`, started on day `day` of
/// October 2026, whose `wall_s` is `wall_s`.
fn suite_run(day: u8, wall_s: f64) -> String {
    let run = json!({
        "$type": "runs/run/v1",
        "suite": "/suites/a",
        "by": "claude",
        "started": format!("2026-10-0{day}T09:00:00Z"),
        "scope": "full",
        "dirty": false,
        "results": [],
        "measures": {"wall_s": wall_s},
    });
    run.to_string()
}

#[test]
fn call_runs_latest_and_trend_answer_from_a_warm_index_as_from_a_cold_one_after_a_run_lands() {
    let board = Scenario::new();
    let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
    board.write(".board/board.json", Item::File(config));
    let (output, _) = built_in(board.workdir(), None, &["plugin", "enable", "runs"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let suite = r#"{"$type": "runs/suite/v1", "subjects": ["board"], "method": "Run it."}"#;
    board
        .write("suites/a.json", Item::File(suite))
        .write("suites/a/runs/1.json", Item::File(&suite_run(1, 50.0)));
    let cache = tempfile::tempdir().unwrap();
    let answer = |cache: Option<&Path>, arguments: &[&str]| {
        let (output, ran) = cached(board.workdir(), None, cache, arguments);
        assert_eq!(output.code, 0, "{}", text(&output.stdout));
        assert_eq!(ran.trace.work.get("started"), Some(&0));
        let mut output = json(&output)["data"]["output"].clone();
        // The age runs with the clock, so a later call may give a larger one.
        if let Some(run) = output.get_mut("run").and_then(Value::as_object_mut) {
            run.remove("age_s");
        }
        output
    };
    let calls: [&[&str]; 2] = [
        &["--json", "call", "runs.latest", "--suite", "/suites/a"],
        &[
            "--json",
            "call",
            "runs.trend",
            "--suite",
            "/suites/a",
            "--measure",
            "wall_s",
        ],
    ];
    let before = calls.map(|arguments| answer(Some(cache.path()), arguments));
    board.write("suites/a/runs/2.json", Item::File(&suite_run(2, 42.5)));
    for (arguments, before) in calls.iter().zip(before) {
        let warm = answer(Some(cache.path()), arguments);
        assert_ne!(warm, before, "the change is seen");
        assert_eq!(warm, answer(None, arguments));
    }
}

/// A board that does not commit, with built-in plugins enabled and an index
/// cache of its own. The parity modules below run the commands each plugin's
/// former pytest suite ran through the binary. The plugins' processes see
/// `path` as their `PATH`.
struct Fixture {
    board: Scenario,
    cache: tempfile::TempDir,
    path: String,
    /// Whether a plugin may run the built `board`.
    runs_board: bool,
}

impl Fixture {
    /// A board that enables each of `plugins` with `board plugin enable`.
    fn enabling(plugins: &[&str]) -> Self {
        let board = Scenario::new();
        let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
        board.write(".board/board.json", Item::File(config));
        let fixture = Self {
            board,
            cache: tempfile::tempdir().unwrap(),
            path: PATH.to_owned(),
            runs_board: false,
        };
        for plugin in plugins {
            let enabled = fixture.run(&["plugin", "enable", plugin]);
            assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
        }
        fixture
    }

    fn write(&self, path: &str, text: &str) -> &Self {
        self.board.write(path, Item::File(text));
        self
    }

    /// Makes the board commit each write, and commits every file it holds,
    /// so a test can read the commit a migration writes.
    #[expect(
        clippy::disallowed_methods,
        reason = "the test commits the fixture with git so that a migration's commit is the next one"
    )]
    fn committing(&self) {
        let mut config: Value = serde_json::from_str(&self.read(".board/board.json")).unwrap();
        config["commit_on_put"] = json!(true);
        self.write(".board/board.json", &config.to_string());
        for arguments in [
            ["config", "user.name", "t"].as_slice(),
            &["config", "user.email", "t@t"],
            &["add", "-A"],
            &["commit", "-qm", "fixture"],
        ] {
            let done = std::process::Command::new("git")
                .args(arguments)
                .current_dir(self.board.workdir())
                .output()
                .unwrap();
            assert!(done.status.success(), "{done:?}");
        }
    }

    /// Replaces the board's history with one commit of the tree `HEAD`
    /// names, with no parent, as a rewritten history leaves every file.
    #[expect(
        clippy::disallowed_methods,
        reason = "the test rewrites the fixture's history with git"
    )]
    fn squash(&self) {
        let git = |arguments: &[&str]| {
            let done = std::process::Command::new("git")
                .args(arguments)
                .current_dir(self.board.workdir())
                .output()
                .unwrap();
            assert!(done.status.success(), "{done:?}");
            String::from_utf8(done.stdout).unwrap().trim().to_owned()
        };
        let commit = git(&["commit-tree", "HEAD^{tree}", "-m", "squashed"]);
        git(&["reset", "-q", "--soft", &commit]);
    }

    /// What `git status --porcelain --ignored` says of the board's files.
    #[expect(
        clippy::disallowed_methods,
        reason = "the test reads the fixture's working tree with git status"
    )]
    fn status(&self) -> String {
        let done = std::process::Command::new("git")
            .args(["status", "--porcelain", "--ignored"])
            .current_dir(self.board.workdir())
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
        String::from_utf8(done.stdout).unwrap()
    }

    /// The bytes of every file under the board's root outside `.git`, by
    /// its path from the root.
    fn files(&self) -> BTreeMap<std::path::PathBuf, Vec<u8>> {
        fn walk(root: &Path, directory: &Path, files: &mut BTreeMap<std::path::PathBuf, Vec<u8>>) {
            for entry in std::fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if path == root.join(".git") {
                    continue;
                }
                if path.is_dir() {
                    walk(root, &path, files);
                } else {
                    let bytes = std::fs::read(&path).unwrap();
                    files.insert(path.strip_prefix(root).unwrap().to_owned(), bytes);
                }
            }
        }
        let root = self.board.workdir();
        let mut files = BTreeMap::new();
        walk(root, root, &mut files);
        files
    }

    /// The subject lines of the last `count` commits, newest first.
    #[expect(
        clippy::disallowed_methods,
        reason = "the test reads the board's history with git log"
    )]
    fn subjects(&self, count: usize) -> Vec<String> {
        let done = std::process::Command::new("git")
            .args(["log", "--format=%s", &format!("-{count}")])
            .current_dir(self.board.workdir())
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
        (String::from_utf8(done.stdout).unwrap().lines())
            .map(str::to_owned)
            .collect()
    }

    /// The id of the commit the board stands on.
    fn head(&self) -> ObjectId {
        self.board.head().unwrap().id
    }

    /// The message of the commit the board stands on.
    fn message(&self) -> String {
        self.board.head().unwrap().message
    }

    fn delete(&self, path: &str) {
        self.board.write(path, Item::Deleted);
    }

    /// The text of the file at `path` from the board's root.
    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.board.workdir().join(path)).unwrap()
    }

    /// The board's copy of a schema at `path`, without the release stamp
    /// a refresh adds, and whether it carried one.
    fn unstamped(&self, path: &str) -> (Value, bool) {
        let mut schema: Value = serde_json::from_str(&self.read(path)).unwrap();
        let stamped = (schema.as_object_mut().unwrap())
            .remove("x-board-release")
            .is_some();
        (schema, stamped)
    }

    /// The environment the fixture's Board runs with.
    fn environment(&self, inherited: &[(&str, &str)]) -> board_plugin::Environment {
        let environment = environment(&self.path, inherited);
        if self.runs_board {
            running_board(environment, &self.cache.path().join("home"))
        } else {
            environment
        }
    }

    /// Runs `board` in the board's root with its cache.
    fn run(&self, arguments: &[&str]) -> Output {
        self.run_with(arguments, "")
    }

    /// Runs `board` in the board's root with its cache and `stdin` as its
    /// standard input.
    fn run_with(&self, arguments: &[&str], stdin: &str) -> Output {
        self.run_inheriting(arguments, stdin, &[])
    }

    /// [`Self::run_with`] with `inherited` among the variables Board
    /// inherited, which a capability's `env` may pass on.
    fn run_inheriting(
        &self,
        arguments: &[&str],
        stdin: &str,
        inherited: &[(&str, &str)],
    ) -> Output {
        ran_in(
            self.board.workdir(),
            None,
            Some(self.cache.path()),
            self.environment(inherited),
            arguments,
            stdin.as_bytes(),
        )
        .0
    }

    /// Runs `board --json` and reads its one document.
    fn json(&self, arguments: &[&str]) -> Value {
        let arguments: Vec<&str> = std::iter::once("--json")
            .chain(arguments.iter().copied())
            .collect();
        json(&self.run(&arguments))
    }

    /// The output of `board call <target>` with `flags`, which starts no
    /// plugin process; `started` does not count a process a built-in runs
    /// through `Host::run`. With `cold`, the call keeps its index in memory, as after
    /// the cache is deleted.
    fn answer(&self, target: &str, flags: &[&str], cold: bool) -> Value {
        let arguments: Vec<&str> = ["--json", "call", target]
            .into_iter()
            .chain(flags.iter().copied())
            .collect();
        let cache = (!cold).then(|| self.cache.path());
        let (output, ran) = ran_in(
            self.board.workdir(),
            None,
            cache,
            self.environment(&[]),
            &arguments,
            b"",
        );
        assert_eq!(
            output.code,
            0,
            "{target} {flags:?}: {}",
            text(&output.stdout)
        );
        assert_eq!(ran.trace.work.get("started"), Some(&0));
        let report = json(&output);
        assert_eq!(report["schema"], "board/call-report/v2", "{report}");
        report["data"]["output"].clone()
    }

    fn call(&self, target: &str, flags: &[&str]) -> Value {
        self.answer(target, flags, false)
    }

    /// The failure `board call <target>` prints when it is refused.
    fn refusal(&self, target: &str, flags: &[&str]) -> Value {
        let arguments: Vec<&str> = ["--json", "call", target]
            .into_iter()
            .chain(flags.iter().copied())
            .collect();
        let output = self.run(&arguments);
        assert_ne!(output.code, 0, "{}", text(&output.stdout));
        json(&output)
    }

    /// Each entry's code from `board check --healthy --all` whose path starts with
    /// `prefix`; `None` when it is whole.
    fn checked(&self, prefix: &str) -> BTreeMap<String, Option<String>> {
        let report = self.json(&["check", "--healthy", "--all"]);
        (report["data"].as_array().unwrap().iter())
            .filter_map(|entry| {
                let logical = entry["logical"].as_str()?;
                let code = entry["code"].as_str().map(str::to_owned);
                logical
                    .starts_with(prefix)
                    .then(|| (logical.to_owned(), code))
            })
            .collect()
    }
}

/// Whether `path` names a Markdown file, by its `.md` extension.
fn is_markdown(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|extension| extension == "md")
}

/// `base` with each of `fields` added or replacing its own, as JSON text.
fn record(mut base: Value, fields: &Value) -> String {
    for (name, value) in fields.as_object().unwrap() {
        base[name] = value.clone();
    }
    base.to_string()
}

/// `entries` by path, each with `code`, as [`Fixture::checked`] gives them.
fn codes(entries: &[(&str, Option<&str>)]) -> BTreeMap<String, Option<String>> {
    (entries.iter())
        .map(|(path, code)| ((*path).to_owned(), code.map(str::to_owned)))
        .collect()
}

/// The schemas the built-in `plugin` ships, by their path in a board.
/// `text`, a schema `plugin enable` wrote, without the release it stamped
/// in `x-board-release`, in canonical form, as `shipped` gives a schema.
fn unstamped(text: &str) -> String {
    let mut schema: serde_json::Value = serde_json::from_str(text).unwrap();
    schema.as_object_mut().unwrap().remove("x-board-release");
    board_model::canonical_json(&schema).as_str().to_owned()
}

fn shipped(plugin: &str) -> Vec<(String, String)> {
    let plugin = (board_plugins::BUILT_IN.0.iter())
        .find(|built| built.manifest().name.as_str() == plugin)
        .unwrap();
    (plugin.schemas().into_iter())
        .map(|(name, schema)| {
            let path = format!(".board/types/{}.schema.json", name.as_str());
            (
                path,
                board_model::canonical_json(&schema).as_str().to_owned(),
            )
        })
        .collect()
}

/// A new repository holding one commit of a board that enables each of
/// `plugins`, with the schemas they ship and `files` by path, and the
/// commit.
fn repository(plugins: &[&str], files: &[(&str, String)]) -> (Scenario, ObjectId) {
    let repository = Scenario::new();
    let config = json!({"$type": "board/config/v1", "plugins": plugins}).to_string();
    let schemas: Vec<(String, String)> =
        plugins.iter().flat_map(|plugin| shipped(plugin)).collect();
    let mut tree: Vec<(&str, &str)> = vec![(".board/board.json", &config)];
    tree.extend(
        schemas
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    tree.extend(files.iter().map(|(path, text)| (*path, text.as_str())));
    let commit = repository.commit(&tree);
    (repository, commit)
}

/// Mounts `repository` at `commit` at `path` in `fixture`.
fn mount(fixture: &Fixture, path: &str, repository: &Scenario, commit: ObjectId) {
    fixture.write(path, &mount_of(&repository.path(), commit));
}

/// The owner's personal board, which does not commit, named in a known
/// boards file, and an index cache. The boundary and artifacts modules use
/// it.
struct Personal {
    board: Scenario,
    xdg: Scenario,
    /// The index cache.
    cache: tempfile::TempDir,
}

impl Personal {
    /// The personal board, enabling each of `plugins`.
    fn enabling(plugins: &[&str]) -> Self {
        let personal = Self {
            board: uncommitted(),
            xdg: Scenario::new(),
            cache: tempfile::tempdir().unwrap(),
        };
        let known = json!({"personal": personal.board.path()}).to_string();
        personal.xdg.write("board/config.json", Item::File(&known));
        personal.enable(personal.board.workdir(), plugins);
        personal
    }

    /// Enables each of `plugins` in the board at `directory`.
    fn enable(&self, directory: &Path, plugins: &[&str]) {
        for plugin in plugins {
            let enabled = self.run_in(directory, &["plugin", "enable", plugin], "");
            assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
        }
    }

    /// Runs `board` in `directory` with the known boards file, and `stdin`
    /// as its standard input.
    fn run_in(&self, directory: &Path, arguments: &[&str], stdin: &str) -> Output {
        self.run_as(None, directory, arguments, stdin)
    }

    /// [`Personal::run_in`] with `BOARD_PLUGIN` set to `plugin`, as a
    /// plugin's own process runs `board`.
    fn run_as(
        &self,
        plugin: Option<&str>,
        directory: &Path,
        arguments: &[&str],
        stdin: &str,
    ) -> Output {
        self.run_adjusted(plugin, directory, arguments, stdin, &|_| {})
    }

    /// [`Personal::run_as`] with the context `adjust` changes, as a caller
    /// who sets `HOME`, an XDG variable or another cache runs it.
    fn run_adjusted(
        &self,
        plugin: Option<&str>,
        directory: &Path,
        arguments: &[&str],
        stdin: &str,
        adjust: &dyn Fn(&mut Context),
    ) -> Output {
        let mut context = Context {
            start: directory.to_path_buf(),
            home: None,
            cache: Some(self.cache.path().to_path_buf()),
            plugins: None,
            boards: Some(self.xdg.workdir().join("board/config.json")),
            environment: board_plugin::Environment {
                path: Some("/usr/bin:/bin".into()),
                plugin: plugin.map(OsString::from),
                ..board_plugin::Environment::default()
            },
            terminal: false,
            shows_person: false,
            built_in: board_plugins::BUILT_IN,
        };
        adjust(&mut context);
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

    /// Runs `board` in the personal board's root.
    fn run(&self, arguments: &[&str]) -> Output {
        self.run_in(self.board.workdir(), arguments, "")
    }

    fn write(&self, path: &str, text: &str) -> &Self {
        self.board.write(path, Item::File(text));
        self
    }

    /// The record at `path`, read from the working tree, or `None`.
    fn record(&self, path: &str) -> Option<Value> {
        let file = (self.board.workdir()).join(format!("{}.json", path.trim_start_matches('/')));
        let text = std::fs::read_to_string(file).ok()?;
        Some(serde_json::from_str(&text).unwrap())
    }
}

/// A board that does not commit.
fn uncommitted() -> Scenario {
    let board = Scenario::new();
    let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
    board.write(".board/board.json", Item::File(config));
    board
}

mod artifacts;
mod autosync;
mod boundary;
mod copies;
mod evals;
mod handoff;
mod init;
mod journeys;
mod lint;
mod loops;
mod not_enabled;
mod plans;
mod projects;
mod prompts;
mod review;
mod rules;
mod runs;
mod tasks;
mod workflow;

/// A board that enables `plans` through `board plugin enable` when `enabled`.
fn planning(enabled: bool) -> Scenario {
    let board = Scenario::new();
    let config = json!({"$type": "board/config/v1", "plugins": []}).to_string();
    board.write(".board/board.json", Item::File(&config));
    board.write(
        ".git/config",
        Item::Appended("[user]\n\tname = T\n\temail = t@example.com\n"),
    );
    if enabled {
        let (output, _) = built_in(board.workdir(), None, &["plugin", "enable", "plans"]);
        assert_eq!(output.code, 0, "{}", text(&output.stderr));
    }
    board
}

#[test]
fn a_built_in_plugins_name_the_board_does_not_enable_reports_what_board_call_does() {
    for (enabled, expected) in [(false, 1), (true, 0)] {
        let board = planning(enabled);
        let (short, _) = built_in(board.workdir(), None, &["--json", "plans", "open"]);
        let (call, _) = built_in(board.workdir(), None, &["--json", "call", "plans.open"]);
        assert_eq!(short.code, expected, "{enabled}: {}", text(&short.stdout));
        assert_eq!(short.code, call.code, "{enabled}");
        assert_eq!(text(&short.stdout), text(&call.stdout), "{enabled}");
        if expected == 1 {
            assert_eq!(json(&short)["code"], "board::plugin::not_enabled");
        }
    }
}

#[test]
fn a_built_in_plugins_name_outside_any_board_reports_that_no_board_is_there() {
    let outside = tempfile::tempdir().unwrap();
    let board = planning(true);
    for (directory, expected) in [(outside.path(), 1), (board.workdir(), 0)] {
        let (short, _) = built_in(directory, None, &["--json", "plans", "open"]);
        assert_eq!(
            short.code,
            expected,
            "{directory:?}: {}",
            text(&short.stdout)
        );
        if expected == 1 {
            assert_eq!(json(&short)["code"], "board::config::not_found");
        }
    }
}

#[test]
fn a_built_in_plugins_help_outside_any_board_lists_its_capabilities_and_says_no_board_opens() {
    let outside = tempfile::tempdir().unwrap();
    let line =
        "No board opens here; run this inside a board that enables tasks, or add --personal.";
    for arguments in [
        &["tasks", "--help"][..],
        &["tasks", "-h"],
        &["help", "tasks"],
    ] {
        let (output, _) = built_in(outside.path(), None, arguments);
        assert_eq!(output.code, 0, "{arguments:?}: {}", text(&output.stderr));
        let help = text(&output.stdout);
        let capabilities: Vec<&str> = (help.lines())
            .filter_map(|line| line.split_whitespace().next())
            .collect();
        assert!(capabilities.contains(&"add"), "{arguments:?}: {help}");
        assert!(capabilities.contains(&"tree"), "{arguments:?}: {help}");
        assert!(help.contains(line), "{arguments:?}: {help}");
    }
    let (output, _) = built_in(outside.path(), None, &["--json", "nosuch", "--help"]);
    assert_eq!(output.code, 2, "{}", text(&output.stdout));
    assert_eq!(json(&output)["code"], "board::cli::usage");
    let (root, _) = built_in(outside.path(), None, &["--help"]);
    assert!(
        !text(&root.stdout).contains("Plugins:"),
        "{}",
        text(&root.stdout)
    );
}

#[test]
fn a_built_in_plugins_help_in_a_board_that_enables_it_does_not_say_no_board_opens() {
    let board = planning(true);
    let (output, _) = built_in(board.workdir(), None, &["plans", "--help"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert!(!text(&output.stdout).contains("No board opens here"));
}

#[test]
fn a_built_in_plugins_help_in_a_board_whose_config_is_invalid_is_refused_as_before() {
    let board = Scenario::new();
    board.write(".board/board.json", Item::File("{not json"));
    let (output, _) = built_in(board.workdir(), None, &["--json", "tasks", "--help"]);
    assert_eq!(output.code, 2, "{}", text(&output.stdout));
    assert_eq!(json(&output)["code"], "board::cli::usage");
    assert!(!text(&output.stdout).contains("No board opens here"));
}

/// Runs `board` with the binary's built-in plugins in a directory outside
/// any board, with a known boards file naming as the personal board a
/// repository that holds no board.
fn personal_without_a_board(arguments: &[&str]) -> Output {
    let (outside, personal, xdg) = (
        tempfile::tempdir().unwrap(),
        Scenario::new(),
        Scenario::new(),
    );
    let known = json!({"personal": personal.workdir()}).to_string();
    xdg.write("board/config.json", Item::File(&known));
    let context = Context {
        start: outside.path().to_path_buf(),
        home: None,
        cache: None,
        plugins: None,
        boards: Some(xdg.workdir().join("board/config.json")),
        environment: board_plugin::Environment::default(),
        terminal: false,
        shows_person: false,
        built_in: board_plugins::BUILT_IN,
    };
    let arguments = std::iter::once(BINARY_NAME)
        .chain(arguments.iter().copied())
        .map(OsString::from);
    run(arguments, &context, &mut &b""[..], &mut Ran::default())
}

/// `--personal` naming a repository that holds no board is refused before
/// any board opens, with the known boards file's own advice, so neither the
/// help nor the listing tells the person to add the `--personal` they gave.
#[test]
fn with_personal_naming_no_board_the_refusal_does_not_say_to_add_personal() {
    let help = personal_without_a_board(&["--json", "--personal", "tasks", "--help"]);
    assert_eq!(help.code, 2, "{}", text(&help.stdout));
    assert_eq!(json(&help)["code"], "board::cli::usage");
    let listed = personal_without_a_board(&["--json", "--personal", "plugin", "list"]);
    assert_eq!(listed.code, 1, "{}", text(&listed.stdout));
    assert_eq!(json(&listed)["code"], "board::config::not_found");
    for output in [&help, &listed] {
        let printed = format!("{}{}", text(&output.stdout), text(&output.stderr));
        assert!(!printed.contains("add --personal"), "{printed}");
        assert!(
            !printed.contains("board --personal plugin list"),
            "{printed}"
        );
    }
    let hint = json(&listed)["recovery"]["text"].to_string();
    assert!(hint.contains("config.json"), "{hint}");
}

/// Each shipped `plugins/<name>/plugin.json` of this repository, by its
/// path in a board.
fn shipped_manifests() -> Vec<(String, String)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let mut manifests: Vec<(String, String)> = (std::fs::read_dir(folder).unwrap())
        .map(|entry| entry.unwrap().path().join("plugin.json"))
        .filter(|path| path.is_file())
        .map(|path| {
            let name = path.parent().unwrap().file_name().unwrap();
            let at = format!("plugins/{}/plugin.json", name.to_str().unwrap());
            (at, std::fs::read_to_string(path).unwrap())
        })
        .collect();
    manifests.sort();
    manifests
}

#[test]
fn check_and_put_admit_every_shipped_plugin_manifest_with_the_plugins_built_in() {
    let manifests = shipped_manifests();
    assert!(manifests.len() > 5, "{manifests:?}");
    let held = board();
    for (at, bytes) in &manifests {
        held.write(at, Item::File(bytes));
    }
    let arguments = ["--json", "check", "--healthy", "--all"];
    let (checked, _) = built_in(held.workdir(), None, &arguments);
    let report = json(&checked);
    for (at, _) in &manifests {
        let entry = (report["data"].as_array().unwrap().iter())
            .find(|entry| entry["path"] == at.as_str())
            .unwrap_or_else(|| panic!("{at} is not checked: {report}"));
        assert_eq!(entry["code"], Value::Null, "{entry}");
    }
    let written = committing();
    for (at, bytes) in &manifests {
        let logical = format!("/{}", at.trim_end_matches(".json"));
        let arguments = ["--json", "put", &logical];
        let (output, _) = cached_with(
            written.workdir(),
            None,
            None,
            PATH,
            &[],
            &arguments,
            bytes.as_bytes(),
        );
        assert_eq!(output.code, 0, "{at}: {}", text(&output.stdout));
        let warned = text(&output.stderr);
        assert!(!warned.contains("bad_manifest"), "{at}: {warned}");
    }
}
