//! The plugins built into the binary, run in-process: boundary, rules,
//! plans, prompts, requests, evals, review, runs and share, beside installed
//! plugins.

use std::collections::BTreeMap;

use board_scenario::signer::Signer;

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
    let context = Context {
        start: directory.to_path_buf(),
        home: None,
        cache: cache.map(Path::to_path_buf),
        plugins: data.map(|data| data.workdir().join("plugins")),
        boards: None,
        signer: None,
        allowed_signers: None,
        attention_allowed_signers: None,
        signed_rounds: None,
        environment: board_plugin::Environment {
            path: Some(path.into()),
            inherited: (inherited.iter())
                .map(|(name, value)| (OsString::from(name), OsString::from(value)))
                .collect(),
            ..board_plugin::Environment::default()
        },
        complete: None,
        terminal: false,
        browser: None,
        binary: None,
        cursor: None,
        built_in: board_plugins::BUILT_IN,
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
                "degraded board::plugin::duplicate plans 0.1.0 disabled: installed again at {} offers open, answer, withdraw, migrate, waiting, sweep, ask, stale, decide",
                directory.display()
            );
            assert_eq!(line, expected);
        } else {
            assert_eq!((row.get("code"), row.get("shadows")), (None, None));
            assert_eq!(
                line,
                "ok plans 0.1.0 disabled offers open, answer, withdraw, migrate, waiting, sweep, ask, stale, decide"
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
fn call_plans_open_reads_its_path_flag_from_the_current_directory_and_starts_no_process() {
    let board = questions();
    let projects = board.workdir().join("projects");
    for (path, expected) in [
        ("a", "/projects/a/questions/q"),
        ("b", "/projects/b/questions/q"),
    ] {
        let arguments = ["--json", "call", "plans.open", "--path", path];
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
    let (output, _) = built_in(board.workdir(), None, &["call", "plans.open", "-h"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let help = text(&output.stdout);
    for flag in [
        "--path",
        "--limit",
        "The questions under a path whose status is open",
    ] {
        assert!(help.contains(flag), "{flag}: {help}");
    }
}

#[test]
fn call_plans_answer_help_lists_its_input_as_flags() {
    let board = questions();
    let (output, _) = built_in(board.workdir(), None, &["call", "plans.answer", "-h"]);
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

/// A board that enables requests, holding a pending effect at `/x` asked at
/// `asked`, showing `text`; returns its id.
fn request(board: &Scenario, text: &str, asked: &str) -> String {
    let mut effect = board_model::Effect::new(
        "/b".to_owned(),
        "review".parse().unwrap(),
        "review.comment".to_owned(),
        "/x".to_owned(),
    )
    .showing(None, Some(text.to_owned()));
    effect.asked = Some(asked.to_owned());
    let id = effect.id();
    let effect = serde_json::to_string(&effect).unwrap();
    board.write(&format!("effects/pending/{id}.json"), Item::File(&effect));
    id
}

#[test]
fn call_requests_thread_answers_from_a_warm_index_as_from_a_cold_one_after_a_new_version_and_reply()
{
    let board = Scenario::new();
    let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
    board.write(".board/board.json", Item::File(config));
    let (output, _) = built_in(board.workdir(), None, &["plugin", "enable", "requests"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let first = request(&board, "one\n", "2026-10-30T09:00:00.000000Z");
    let cache = tempfile::tempdir().unwrap();
    let answer = |cache: Option<&Path>| {
        let arguments = ["--json", "call", "requests.thread", "--effect", &first];
        let (output, ran) = cached(board.workdir(), None, cache, &arguments);
        assert_eq!(output.code, 0, "{}", text(&output.stdout));
        assert_eq!(ran.trace.work.get("started"), Some(&0));
        json(&output)["data"]["output"].clone()
    };
    let before = answer(Some(cache.path()));
    let second = request(&board, "two\n", "2026-10-30T10:00:00.000000Z");
    let reply = json!({"$type": "requests/reply/v1", "effect": format!("sha256:{first}"), "text": "Shorter."});
    let path = format!("requests/replies/{first}/20261030T093000Z.json");
    board.write(&path, Item::File(&reply.to_string()));
    let warm = answer(Some(cache.path()));
    assert_ne!(warm, before, "the change is seen");
    assert_eq!(warm["versions"][1]["id"], json!(second));
    assert_eq!(warm["replies"][0]["text"], "Shorter.");
    assert_eq!(warm, answer(None));
}

#[test]
fn call_requests_thread_and_threads_read_an_effect_and_its_reply_alike_when_they_hold_ids() {
    let board = Fixture::enabling(&["requests"]);
    let first = request(&board.board, "one\n", "2026-10-30T09:00:00.000000Z");
    let reply = json!({"$type": "requests/reply/v1", "effect": format!("sha256:{first}"), "text": "Shorter."});
    let replied = format!("requests/replies/{first}/20261030T093000Z.json");
    board.write(&replied, &reply.to_string());
    let effect = format!("effects/pending/{first}.json");
    let answer = || {
        json!([
            board.call("requests.thread", &["--effect", &first]),
            board.call("requests.threads", &[]),
        ])
    };
    alike_with_ids(
        &[&effect, &replied],
        |file| board.read(file),
        |file, text| {
            board.write(file, text);
        },
        answer,
    );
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
    let (output, _) = built_in(board.workdir(), None, &["call", "evals.about", "-h"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let help = text(&output.stdout);
    for flag in ["--limit", "--mount", "--subject", "whatever their status"] {
        assert!(help.contains(flag), "{flag}: {help}");
    }
}

/// A control in `/controls/docs` that limits `docs/*.md` to `max` words.
fn docs_budget(max: u64) -> String {
    let control = json!({
        "$type": "controls/control/v1",
        "requirement": "Short docs.",
        "purpose": "A test.",
        "paths": ["docs/*.md"],
        "rule": {"check": "budget", "unit": "words", "max": max},
    });
    control.to_string()
}

/// The rules plugin's former name and an old record, as a board that has not
/// migrated holds and calls them.
#[test]
fn call_controls_check_answers_from_a_warm_index_as_from_a_cold_one_after_a_control_changes() {
    let board = Scenario::new();
    let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
    board.write(".board/board.json", Item::File(config));
    let (output, _) = built_in(board.workdir(), None, &["plugin", "enable", "controls"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    board
        .write("docs/a.md", Item::File("one two three"))
        .write("controls/docs.json", Item::File(&docs_budget(9)));
    let cache = tempfile::tempdir().unwrap();
    let answer = |cache: Option<&Path>| {
        let arguments = ["--json", "call", "controls.check", "--path", "/docs"];
        let (output, ran) = cached(board.workdir(), None, cache, &arguments);
        assert_eq!(output.code, 0, "{}", text(&output.stdout));
        assert_eq!(ran.trace.work.get("started"), Some(&0));
        json(&output)["data"]["output"].clone()
    };
    let before = answer(Some(cache.path()));
    assert_eq!(before["measured"][0]["used"], 3);
    board
        .write("docs/b.md", Item::File("four"))
        .write("controls/docs.json", Item::File(&docs_budget(8)));
    let warm = answer(Some(cache.path()));
    assert_ne!(warm, before, "the change is seen");
    assert_eq!(warm["measured"][0]["max"], 8);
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
        cached_with(
            self.board.workdir(),
            None,
            Some(self.cache.path()),
            &self.path,
            inherited,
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
        let (output, ran) = cached_with(
            self.board.workdir(),
            None,
            cache,
            &self.path,
            &[],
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

    /// Asserts that `board call <target>` with `flags` answers the same
    /// after each record at `files`, by physical path, gains an `$id` as a
    /// board whose ids are on gives one: at the top of a JSON record, and
    /// first in a Markdown record's frontmatter.
    fn reads_alike_with_ids(&self, files: &[&str], target: &str, flags: &[&str]) {
        alike_with_ids(
            files,
            |file| self.read(file),
            |file, text| {
                self.write(file, text);
            },
            || self.call(target, flags),
        );
    }
}

/// Asserts that `answer` gives the same after each record at `files`, by
/// physical path, gains an `$id` as a board whose ids are on gives one: at
/// the top of a JSON record, and first in a Markdown record's frontmatter.
/// `read` and `write` read and write a file of the board.
fn alike_with_ids(
    files: &[&str],
    read: impl Fn(&str) -> String,
    write: impl Fn(&str, &str),
    answer: impl Fn() -> Value,
) {
    let before = answer();
    for (at, file) in files.iter().enumerate() {
        let id = format!("{at:026}");
        let text = read(file);
        let held = if Path::new(file).extension() == Some("md".as_ref()) {
            text.replacen("---\n", &format!("---\n$id: \"{id}\"\n"), 1)
        } else {
            let mut record: Value = serde_json::from_str(&text).unwrap();
            record["$id"] = json!(id);
            record.to_string()
        };
        let classified = board_model::classify(file, Some(held.as_bytes()));
        assert_eq!(
            classified.id().map(board_model::RecordId::as_str),
            Some(id.as_str()),
            "{file} holds the id"
        );
        write(file, &held);
    }
    assert_eq!(answer(), before, "{files:?}");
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
/// boards file, with the test signer, whose key the allowed signers file
/// holds, and an index cache. The boundary and artifacts modules use it.
struct Personal {
    board: Scenario,
    xdg: Scenario,
    signer: Signer,
    /// The index cache, where the signer also keeps its statements.
    cache: tempfile::TempDir,
}

impl Personal {
    /// The personal board, enabling each of `plugins`.
    fn enabling(plugins: &[&str]) -> Self {
        let personal = Self {
            board: uncommitted(),
            xdg: Scenario::new(),
            signer: Signer::new(),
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

    /// Runs `board` in `directory` with the known boards file, the signer
    /// and the allowed signers file, and `stdin` as its standard input.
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
            signer: Some(self.signer.program().into_os_string()),
            allowed_signers: Some(self.signer.allowed()),
            attention_allowed_signers: Some(self.signer.allowed()),
            signed_rounds: Some(signed_rounds_file(&self.signer)),
            environment: board_plugin::Environment {
                path: Some("/usr/bin:/bin".into()),
                plugin: plugin.map(OsString::from),
                ..board_plugin::Environment::default()
            },
            complete: None,
            terminal: false,
            browser: None,
            binary: None,
            cursor: None,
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

    /// The ids of the pending effects, sorted.
    fn pending(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.board.workdir().join("effects/pending")) else {
            return Vec::new();
        };
        let mut ids: Vec<String> = (entries.map(|entry| entry.unwrap().path()))
            .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
            .collect();
        ids.sort();
        ids
    }

    /// `board answer <effect> <answer>`, as the owner, whose approval the
    /// test signer signs.
    fn answer(&self, effect: &str, answer: &str) {
        let answered = self.run(&["answer", effect, answer]);
        assert_eq!(answered.code, 0, "{}", text(&answered.stderr));
    }

    /// Lists the personal board in the owner's signed-rounds file, so its
    /// owner checks need signed rounds.
    fn rounds_on(&self) -> &Self {
        list_boards(&self.signer, &[self.board.workdir()]);
        self
    }

    /// Asks the owner to sign a round of `records` with `changes.round`,
    /// and approves it as the owner: the round's effect id, or none when
    /// the records' board is off, so the round asks nothing.
    fn sign(&self, records: &[&str]) -> Option<String> {
        // The `=` form, which the plans pane passes for each answer.
        let flags: Vec<String> = records
            .iter()
            .map(|each| format!("--records={each}"))
            .collect();
        let mut arguments = vec!["--json", "call", "changes.round"];
        arguments.extend(flags.iter().map(String::as_str));
        let asked = self.run(&arguments);
        let document = json(&asked);
        assert_eq!(asked.code, 0, "{document}");
        let output = &document["data"]["output"];
        // A board whose signed rounds are off needs no round: owner checks
        // count its records by their labels.
        let Some(effect) = output["effect"].as_str().map(str::to_owned) else {
            assert!(output["not_required"].is_array(), "{output}");
            return None;
        };
        self.answer(&effect, "approve");
        Some(effect)
    }
}

/// Where a test's owner's signed-rounds file sits in its signer's folder:
/// in an owner's home there, three folders down as in the passwd home, so
/// Board's walk from the folder above the home stays on one device.
const SIGNED_ROUNDS: &str = "owner/.config/board/signed-rounds.json";

/// The owner's signed-rounds file a test with `signer` reads.
fn signed_rounds_file(signer: &Signer) -> std::path::PathBuf {
    signer.directory().join(SIGNED_ROUNDS)
}

/// Writes the owner's signed-rounds file beside `signer`'s allowed signers
/// file, listing each board at `roots` by its canonical path, device and
/// inode, as the line `board changes signed-rounds` prints.
fn list_boards(signer: &Signer, roots: &[&Path]) {
    let boards: Vec<Value> = (roots.iter())
        .map(|root| {
            let canonical = root.canonicalize().unwrap();
            let found = board_plugin::descriptor::identity(&canonical).unwrap();
            json!({"path": canonical, "device": found.device, "inode": found.inode})
        })
        .collect();
    let file = json!({"$type": "changes/signed-rounds/v1", "boards": boards});
    signer.write(SIGNED_ROUNDS, Item::File(&file.to_string()));
}

/// A board that does not commit.
fn uncommitted() -> Scenario {
    let board = Scenario::new();
    let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
    board.write(".board/board.json", Item::File(config));
    board
}

mod artifacts;
mod attention;
mod autosync;
mod boundary;
mod changes;
mod evals;
mod github;
mod handoff;
mod init;
mod jira;
mod not_enabled;
mod notes;
mod params;
mod plans;
mod preferences;
mod priorities;
mod projects;
mod prompts;
mod review;
mod rules;
mod runs;
mod share;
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
        signer: None,
        allowed_signers: None,
        attention_allowed_signers: None,
        signed_rounds: None,
        environment: board_plugin::Environment::default(),
        complete: None,
        terminal: false,
        browser: None,
        binary: None,
        cursor: None,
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
