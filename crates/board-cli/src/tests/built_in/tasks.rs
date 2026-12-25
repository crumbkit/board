//! The tasks plugin through the binary, against real git repositories: a
//! board enabling tasks, notes repos it mounts with bare remotes beside
//! them, and phones that clone those remotes. The plugin runs the built
//! `board` to find the clone of a path and to sync it.

use std::cell::RefCell;
use std::path::PathBuf;

use super::*;

mod added;
mod available;
mod context;
mod credential;
mod dated;
mod dates;
mod edit;
mod lines;
mod migrate;
mod next;
mod owner;
mod refs;
mod schema;
mod sync;
mod trees;
mod unread;
mod write;

/// The schemas the tasks plugin ships, which a notes repo holds so its
/// tasks read as valid there.
const SCHEMA: &str = include_str!("../../../../../plugins/tasks/types/tasks/task/v2.schema.json");
const SCHEMA_V3: &str =
    include_str!("../../../../../plugins/tasks/types/tasks/task/v3.schema.json");

/// The id of the board under test, which a foreign ref to it names.
const ID: &str = "05h8xgjwbwbkphmq0aqfj1kzy6";

/// The file in the board's own tree that a test's new task is about.
const GARDEN: &str = "/projects/garden.md";

/// Runs git in `directory` and returns what it printed, trimmed.
#[expect(
    clippy::disallowed_methods,
    reason = "the fixture's other writers, the phones and the remotes, commit and push with git"
)]
fn git(directory: &Path, arguments: &[&str]) -> String {
    let ran = std::process::Command::new("git")
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
        ])
        .args(arguments)
        .current_dir(directory)
        .env("LC_ALL", "C")
        .output()
        .unwrap();
    assert!(
        ran.status.success(),
        "git {arguments:?} in {}: {}{}",
        directory.display(),
        text(&ran.stdout),
        text(&ran.stderr)
    );
    text(&ran.stdout).trim().to_owned()
}

/// Writes `text` at `file` in a clone no scenario holds, such as a
/// phone's, as its app does.
#[expect(
    clippy::disallowed_methods,
    reason = "the phone's clone is git's, which the fixture writes as the phone's app would"
)]
fn write_file(file: &Path, text: &str) {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

/// A `tasks/task/v2` Markdown task, each value written as JSON, which is
/// YAML, then `body`.
fn task(title: &str, status: &str, fields: &Value, body: &str) -> String {
    let mut lines = vec![
        "$type: \"tasks/task/v2\"".to_owned(),
        format!("title: {}", json!(title)),
        format!("status: {}", json!(status)),
    ];
    for (key, value) in fields.as_object().unwrap() {
        let shown = match value {
            Value::Array(items) => {
                let items: Vec<String> = items.iter().map(Value::to_string).collect();
                format!("[{}]", items.join(", "))
            }
            other => other.to_string(),
        };
        lines.push(format!("{key}: {shown}"));
    }
    format!("---\n{}\n---\n{body}", lines.join("\n"))
}

/// An open task with `fields`.
#[expect(
    clippy::needless_pass_by_value,
    reason = "a caller builds the fields with json! in place"
)]
fn open(title: &str, fields: Value) -> String {
    task(title, "open", &fields, "")
}

/// The date `days` from today in UTC, the zone each call runs in unless a
/// test names another, as YYYY-MM-DD.
fn day(days: i64) -> String {
    let today = jiff::Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::UTC)
        .date();
    today
        .checked_add(jiff::Span::new().days(days))
        .unwrap()
        .to_string()
}

/// The seconds east of UTC of a zone whose local time is now between
/// 01:00 and 01:59, and its local date.
fn one_in_the_morning() -> (i32, String) {
    let now = jiff::Timestamp::now();
    let hour = i32::from(now.to_zoned(jiff::tz::TimeZone::UTC).hour());
    let mut offset = (1 - hour).rem_euclid(24);
    if offset > 14 {
        offset -= 24;
    }
    let zone = jiff::tz::Offset::from_seconds(offset * 3600).unwrap();
    (
        offset * 3600,
        now.to_zoned(zone.to_time_zone()).date().to_string(),
    )
}

/// A board that enables tasks and leaves its puts uncommitted, the notes
/// repos it mounts, and their bare remotes and phones beside it.
struct Tasks {
    board: Scenario,
    /// The bare remotes, the phones and the callers' checkouts.
    beside: tempfile::TempDir,
    /// A directory in no git repository, where a call runs by default.
    outside: tempfile::TempDir,
    /// `$XDG_CONFIG_HOME`, holding `board/config.json`.
    config: Scenario,
    /// `$XDG_CACHE_HOME`, holding the index.
    cache: tempfile::TempDir,
    /// The clones of the notes repos, by name.
    clones: RefCell<Vec<(String, Scenario)>>,
    /// The gitleaks each run scans its writes with, when a test sets one.
    gitleaks: RefCell<Option<OsString>>,
}

impl Tasks {
    fn new() -> Self {
        let tasks = Self {
            board: Scenario::new(),
            beside: tempfile::tempdir().unwrap(),
            outside: tempfile::tempdir().unwrap(),
            config: Scenario::new(),
            cache: tempfile::tempdir().unwrap(),
            clones: RefCell::default(),
            gitleaks: RefCell::default(),
        };
        tasks.config.write("board/config.json", Item::File("{}"));
        tasks.write("projects/garden.md", "The garden.\n");
        tasks.configure(false);
        let enabled = tasks.run(&["plugin", "enable", "tasks"], 0, None, "");
        assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
        tasks
    }

    /// Writes `.board/board.json`, keeping the plugins it enables and
    /// committing puts when `commit` says so, and gives the board's
    /// repository an identity to commit with.
    fn configure(&self, commit: bool) {
        let path = self.board.workdir().join(".board/board.json");
        let mut config: Value = std::fs::read_to_string(path).map_or_else(
            |_| {
                json!({
                    "$type": "board/config/v1",
                    "min_board": {"version": "0.0.0", "board_id": ID},
                    "plugins": [],
                })
            },
            |text| serde_json::from_str(&text).unwrap(),
        );
        config["commit_on_put"] = json!(commit);
        self.write(".board/board.json", &config.to_string());
        git(self.board.workdir(), &["config", "user.name", "t"]);
        git(self.board.workdir(), &["config", "user.email", "t@t"]);
    }

    /// Writes a file of the board's own tree, uncommitted.
    fn write(&self, path: &str, text: &str) {
        self.board.write(path, Item::Fresh(text));
    }

    /// The file at `path` in the board's own tree.
    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.board.workdir().join(path)).unwrap()
    }

    /// A notes repo pushed to a bare remote beside the board, holding
    /// `tasks` by slug and `record` as its `notes-repo.json`, mounted at
    /// `/repos/<name>`: its clone. Without `record` it
    /// is a mount that is not a notes repo.
    fn notes_repo(&self, name: &str, record: Option<Value>, tasks: &[(&str, &str)]) -> PathBuf {
        let remote = self.beside.path().join(format!("{name}.git"));
        git(
            self.beside.path(),
            &[
                "init",
                "-q",
                "--bare",
                "-b",
                "main",
                remote.to_str().unwrap(),
            ],
        );
        let clone = Scenario::new();
        let root = clone.workdir().to_path_buf();
        git(&root, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        git(&root, &["config", "user.name", "t"]);
        git(&root, &["config", "user.email", "t@t"]);
        clone
            .write(
                ".board/board.json",
                Item::Fresh(r#"{"$type": "board/config/v1"}"#),
            )
            .write("repo.txt", Item::Fresh(name));
        // The clone holds the schemas of its tasks and its notes-repo.json
        // because enabling tasks wrote and committed them, as on a person's
        // notes repo.
        let enabled = self.run_typed(
            &[BINARY_NAME, "plugin", "enable", "tasks"],
            0,
            root.clone(),
            "",
        );
        assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
        if let Some(mut record) = record {
            record["$type"] = json!("notes/repo/v1");
            clone.write("notes-repo.json", Item::Fresh(&record.to_string()));
        }
        for (slug, text) in tasks {
            clone.write(&format!("tasks/{slug}.md"), Item::Fresh(text));
        }
        git(&root, &["add", "."]);
        git(&root, &["commit", "-qm", "fixture"]);
        git(
            &root,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        git(&root, &["push", "-qu", "origin", "main"]);
        self.mount(name, &root);
        self.clones.borrow_mut().push((name.to_owned(), clone));
        root
    }

    /// Mounts the repository at `root` at `/repos/<name>`, pinned to its
    /// HEAD, in the board's working tree.
    fn mount(&self, name: &str, root: &Path) {
        let head = git(root, &["rev-parse", "HEAD"]);
        let pointer = json!({
            "$type": "board/mount/v1", "repo": root, "follow": "main", "commit": head,
        });
        self.write(&format!("repos/{name}.json"), &pointer.to_string());
    }

    /// The board committing puts, with a personal notes repo and a work one
    /// covering example-org/*, which holds one task: the work clone.
    fn mounted(&self) -> PathBuf {
        self.configure(true);
        self.notes_repo(
            "personal",
            Some(json!({"covers": [], "personal": true})),
            &[],
        );
        let report = open("Report", json!({"reviewed": day(-30)}));
        self.notes_repo(
            "work",
            Some(json!({"covers": ["example-org/*"]})),
            &[("report", &report)],
        )
    }

    /// A second clone of the notes repo `name`'s remote, as a phone holds
    /// it.
    fn phone(&self, name: &str) -> PathBuf {
        let clone = self.beside.path().join(format!("{name}-phone"));
        let remote = self.beside.path().join(format!("{name}.git"));
        git(
            self.beside.path(),
            &[
                "clone",
                "-q",
                remote.to_str().unwrap(),
                clone.to_str().unwrap(),
            ],
        );
        clone
    }

    /// A caller's checkout, beside the board, with no origin.
    fn checkout(&self) -> PathBuf {
        let root = self.beside.path().join("checkout");
        git(self.beside.path(), &["init", "-q", root.to_str().unwrap()]);
        root
    }

    /// Sets the known boards file's `day_start`, or leaves it out.
    fn day_start(&self, start: Option<&str>) {
        let config = start.map_or_else(|| json!({}), |start| json!({"day_start": start}));
        (self.config).write("board/config.json", Item::Fresh(&config.to_string()));
    }

    /// Runs `board` in the time zone `offset` seconds east of UTC. From
    /// `caller` it runs `board -C <board>`; otherwise in the board.
    fn run(&self, arguments: &[&str], offset: i32, caller: Option<&Path>, stdin: &str) -> Output {
        let board = self.board.workdir().to_path_buf();
        let start = caller.unwrap_or(&board).to_path_buf();
        let root = board.to_str().unwrap().to_owned();
        let mut every: Vec<&str> = vec![BINARY_NAME];
        if caller.is_some() {
            every.extend(["-C", root.as_str()]);
        }
        every.extend(arguments);
        self.run_typed(&every, offset, start, stdin)
    }

    /// Runs `every`, a whole command line from its program name on, in
    /// `start`, as a person types it, with nothing added.
    fn run_typed(&self, every: &[&str], offset: i32, start: PathBuf, stdin: &str) -> Output {
        let context = Context {
            start: start.clone(),
            home: None,
            cache: Some(self.cache.path().to_path_buf()),
            plugins: None,
            boards: Some(self.config.workdir().join("board/config.json")),
            environment: board_plugin::Environment {
                caller: Some(start.into_os_string()),
                utc_offset: offset,
                gitleaks: self.gitleaks.borrow().clone(),
                ..running_board(environment(PATH, &[]), &self.cache.path().join("home"))
            },
            terminal: false,
            shows_person: false,
            built_in: board_plugins::BUILT_IN,
        };
        let mut ran = Ran::default();
        let output = run(
            every.iter().map(OsString::from),
            &context,
            &mut stdin.as_bytes(),
            &mut ran,
        );
        assert_eq!(ran.trace.work.get("started").copied().unwrap_or(0), 0);
        output
    }

    /// `board --json call tasks.<capability> <flags>` from `caller`, in the
    /// zone `offset` seconds east of UTC, with `stdin`: its output, or its
    /// failure. An `add` whose flags name no context is about [`GARDEN`],
    /// since `add` refuses a task about nothing.
    fn call_with(
        &self,
        capability: &str,
        flags: &[&str],
        offset: i32,
        caller: &Path,
        stdin: &str,
    ) -> Result<Value, Value> {
        let target = format!("tasks.{capability}");
        let mut arguments = vec!["--json", "call", target.as_str()];
        arguments.extend(flags);
        if capability == "add" && stdin.is_empty() && !flags.contains(&"--context") {
            arguments.extend(["--context", GARDEN]);
        }
        let output = self.run(&arguments, offset, Some(caller), stdin);
        let document = json(&output);
        if output.code == 0 {
            Ok(document["data"]["output"].clone())
        } else {
            assert_eq!(output.code, 1, "{document}");
            Err(document)
        }
    }

    /// A call in UTC from outside any git repository.
    fn call(&self, capability: &str, flags: &[&str]) -> Result<Value, Value> {
        self.call_with(capability, flags, 0, self.outside.path(), "")
    }

    /// The refusal of a call, which carries a code.
    fn refused(&self, capability: &str, flags: &[&str]) -> Value {
        let refused = self.call(capability, flags).unwrap_err();
        assert!(refused["code"].is_string(), "{refused}");
        refused
    }
}

/// The titles in one section of `available`'s output.
fn titles(output: &Value, section: &str) -> Vec<String> {
    (output[section]["tasks"].as_array().unwrap().iter())
        .map(|item| item["title"].as_str().unwrap().to_owned())
        .collect()
}

/// The titles of `available`'s `available` section.
fn shown(output: &Value) -> Vec<String> {
    titles(output, "available")
}

#[test]
fn board_lists_tasks_as_built_in_enabled_and_working_and_enabling_wrote_the_schema_it_ships() {
    let tasks = Tasks::new();
    let report = json(&tasks.run(&["--json", "plugin", "list"], 0, None, ""));
    let rows = report["data"].as_array().unwrap();
    let listed = rows.iter().find(|row| row["name"] == "tasks").unwrap();
    let offers = json!([
        "available",
        "dated",
        "next",
        "tree",
        "add",
        "edit",
        "claim",
        "done",
        "defer",
        "drop",
        "reviewed",
        "move",
        "ref",
        "sync",
        "migrate"
    ]);
    assert_eq!(
        (&listed["status"], &listed["offers"], listed.get("run")),
        (&json!("ok"), &offers, None)
    );
    assert_eq!(listed["enabled"], true);
    let shipped = tasks.read(".board/types/tasks/task/v2.schema.json");
    assert_eq!(
        unstamped(&shipped),
        unstamped(SCHEMA),
        "the Python plugin's bytes"
    );
    let shipped = tasks.read(".board/types/tasks/task/v3.schema.json");
    assert_eq!(unstamped(&shipped), unstamped(SCHEMA_V3));
    assert!(
        !tasks
            .board
            .workdir()
            .join(".board/types/tasks/task/v1.schema.json")
            .exists()
    );
}

/// `done` on a task already done, as an agent sends it again after a
/// timeout, succeeds with `already_done` and makes no second commit. The
/// twin is `done` on a dropped task, which is refused as finished.
#[test]
fn done_twice_succeeds_both_times_with_one_commit_and_done_on_a_dropped_task_is_refused() {
    let tasks = Tasks::new();
    let clone = tasks.mounted();
    let count = || git(&clone, &["rev-list", "--count", "main"]);
    let before: u32 = count().parse().unwrap();
    let path = "/repos/work/tasks/report.md";
    let first = tasks.call("done", &["--path", path]).unwrap();
    assert_eq!(
        (&first["status"], first.get("outcome")),
        (&json!("done"), None),
        "{first}"
    );
    let committed = git(&clone, &["rev-parse", "HEAD"]);
    let again = tasks.call("done", &["--path", path]).unwrap();
    assert_eq!(
        (&again["outcome"], &again["path"], &again["status"]),
        (&json!("already_done"), &json!(path), &json!("done")),
        "{again}"
    );
    assert_eq!(again["reviewed"], first["reviewed"]);
    assert_eq!(
        again["line"],
        "already done: /repos/work/tasks/report.md is done"
    );
    assert_eq!(git(&clone, &["rev-parse", "HEAD"]), committed);
    assert_eq!(count().parse::<u32>().unwrap(), before + 1, "one commit");
    tasks.write("tasks/old.md", &task("Old", "dropped", &json!({}), ""));
    let refused = tasks.refused("done", &["--path", "/tasks/old.md"]);
    assert_eq!(
        (&refused["code"], &refused["fields"]["status"]),
        (&json!("tasks::task::finished"), &json!("dropped"))
    );
}

/// `done` again on a done task in the board's own tree leaves its file as
/// the first call wrote it.
#[test]
fn done_twice_in_the_boards_own_tree_leaves_the_file_as_the_first_call_wrote_it() {
    let tasks = Tasks::new();
    tasks.write("tasks/call.md", &task("Call", "open", &json!({}), ""));
    let first = tasks.call("done", &["--path", "/tasks/call.md"]).unwrap();
    let written = tasks.read("tasks/call.md");
    let again = tasks.call("done", &["--path", "/tasks/call.md"]).unwrap();
    assert_eq!(
        (first.get("outcome"), &again["outcome"]),
        (None, &json!("already_done"))
    );
    assert_eq!(tasks.read("tasks/call.md"), written);
}

/// The copy of the tasks v3 schema that the stale-probe tests change.
const STALE_COPY: &str = ".board/types/tasks/task/v3.schema.json";

/// A board that enables tasks and a probe plugin, beside a changed copy of
/// the tasks v3 schema. The probe's check runs `board call tasks.available`
/// and records what that call printed.
struct StaleProbe {
    board: Fixture,
    data: Scenario,
    old: Value,
    seen: PathBuf,
}

impl StaleProbe {
    fn new() -> Self {
        let mut board = Fixture::enabling(&["tasks"]);
        board.runs_board = true;
        let (mut old, _) = board.unstamped(STALE_COPY);
        old["description"] = json!("An older task schema.");
        let mut config: Value = serde_json::from_str(&board.read(".board/board.json")).unwrap();
        config["plugins"] = json!(["probe", "tasks"]);
        board
            .write(".board/board.json", &config.to_string())
            .write(STALE_COPY, &old.to_string());
        board.committing();
        let data = Scenario::new();
        let manifest = json!({
            "$type": "board/plugin-manifest/v1",
            "name": "probe",
            "version": "0.1.0",
            "description": "",
            "run": ["sh", "./run"],
            "capabilities": [{
                "name": "findings",
                "description": "",
                "inputSchema": {"type": "object"},
                "outputSchema": {"type": "object"},
                "annotations": {"readOnlyHint": true},
            }],
            "check": {"capability": "findings", "codes": {}, "types": []},
        });
        let root = board.board.workdir().display().to_string();
        let seen = data.workdir().join("seen");
        let script = format!(
            "#!/bin/sh\ncat > /dev/null\n(cd '{root}' && \"$BOARD_BIN\" --json call tasks.available) > '{}'\nprintf '%s' '{{\"$type\": \"board/call-result/v1\", \"output\": {{\"findings\": []}}}}'\n",
            seen.display()
        );
        data.write(
            "plugins/probe/plugin.json",
            Item::File(&manifest.to_string()),
        )
        .write("plugins/probe/run", Item::File(&script));
        Self {
            board,
            data,
            old,
            seen,
        }
    }

    /// Runs `board --json plugin findings`, which runs the installed probe's
    /// check, in the board.
    fn check(&self) -> Output {
        let (output, _) = ran_in(
            self.board.board.workdir(),
            Some(&self.data),
            Some(self.board.cache.path()),
            self.board.environment(&[]),
            &["--json", "plugin", "findings"],
            b"",
        );
        output
    }

    /// What the probe's call of `board call tasks.available` printed.
    fn called(&self) -> Value {
        serde_json::from_slice(&std::fs::read(&self.seen).unwrap()).unwrap()
    }
}

/// An installed plugin's check that runs `board call tasks.available`
/// beside a changed copy of a tasks schema gets the call refused, and
/// `board check` makes no commit and writes no file.
#[test]
fn a_board_call_that_an_installed_plugin_s_check_makes_refuses_a_stale_tasks_schema_and_commits_nothing()
 {
    let probe = StaleProbe::new();
    let (board, copy) = (&probe.board, STALE_COPY);
    let (commit, status, held) = (board.head(), board.status(), board.read(copy));
    let report = json(&probe.check());
    assert_eq!(board.head(), commit, "board check made no commit: {report}");
    assert_eq!(board.status(), status, "{report}");
    assert_eq!(board.read(copy), held, "the copy is the board's own");
    let called = probe.called();
    assert_eq!(called["code"], "board::plugin::schema_differs", "{called}");
    assert_eq!(
        called["recovery"],
        json!({"kind": "hint", "text": "run `board call tasks.available` outside `board check` and `board plugin findings` to replace the board's copies of the tasks plugin's schemas, then run the check again"}),
        "{called}"
    );
}

/// `board check` itself reports a changed copy of a schema of a built-in
/// plugin that declares no check, once, with the hint that names a call
/// of that plugin that reads and takes no input, and writes nothing.
#[test]
fn board_check_reports_a_stale_tasks_schema_once_and_writes_nothing() {
    let board = Fixture::enabling(&["tasks"]);
    let copy = ".board/types/tasks/task/v3.schema.json";
    let (mut old, _) = board.unstamped(copy);
    old["description"] = json!("An older task schema.");
    board.write(copy, &old.to_string());
    board.committing();
    let (commit, status) = (board.head(), board.status());
    let output = board.run(&["--json", "check"]);
    assert_eq!(output.code, 1, "{}", text(&output.stdout));
    let report = json(&output);
    let found: Vec<&Value> = (report["data"].as_array().unwrap().iter())
        .filter(|item| item["kind"] == "finding")
        .collect();
    assert_eq!(found.len(), 1, "{report}");
    assert_eq!(found[0]["plugin"], "tasks", "{report}");
    assert_eq!(
        found[0]["code"], "board::plugin::schema_differs",
        "{report}"
    );
    assert_eq!(found[0]["path"], copy, "{report}");
    assert_eq!(
        found[0]["hint"],
        "run `board call tasks.available` outside `board check` and `board plugin findings` to replace the board's copies of the tasks plugin's schemas, then run the check again",
        "{report}"
    );
    assert_eq!(report["summary"]["plugins_failed"], 0, "{report}");
    assert_eq!(board.head(), commit, "check made no commit");
    assert_eq!(board.status(), status, "check changed no file");
    assert_eq!(board.read(copy), old.to_string());
}

/// `board check` reports an absent copy of a schema of a built-in plugin
/// that declares no check, once, with the same hint, and writes nothing.
#[test]
fn board_check_reports_an_absent_tasks_schema_once_and_writes_nothing() {
    let board = Fixture::enabling(&["tasks"]);
    let copy = ".board/types/tasks/task/v3.schema.json";
    board.delete(copy);
    board.committing();
    let (commit, status) = (board.head(), board.status());
    let output = board.run(&["--json", "check"]);
    assert_eq!(output.code, 1, "{}", text(&output.stdout));
    let report = json(&output);
    let found: Vec<&Value> = (report["data"].as_array().unwrap().iter())
        .filter(|item| item["kind"] == "finding")
        .collect();
    assert_eq!(found.len(), 1, "{report}");
    assert_eq!(found[0]["plugin"], "tasks", "{report}");
    assert_eq!(
        found[0]["code"], "board::plugin::schema_missing",
        "{report}"
    );
    assert_eq!(found[0]["path"], copy, "{report}");
    assert_eq!(
        found[0]["says"],
        format!(
            "the board holds no copy of the tasks/task/v3 schema at {copy} that the built-in tasks plugin ships"
        ),
        "{report}"
    );
    assert_eq!(
        found[0]["hint"],
        "run `board call tasks.available` outside `board check` and `board plugin findings` to replace the board's copies of the tasks plugin's schemas, then run the check again",
        "{report}"
    );
    assert_eq!(board.head(), commit, "check made no commit");
    assert_eq!(board.status(), status, "check changed no file");
    assert!(!board.board.workdir().join(copy).exists(), "{report}");
}

/// A scoped `board check` reports a stale copy of a built-in plugin's
/// schema only when the copy lies at or beneath its scope, so a check of
/// a healthy record beside it finds nothing and exits 0.
#[test]
fn a_scoped_board_check_reports_a_stale_schema_copy_only_within_its_scope() {
    let board = Fixture::enabling(&["tasks"]);
    let copy = ".board/types/tasks/task/v3.schema.json";
    let (mut old, _) = board.unstamped(copy);
    old["description"] = json!("An older task schema.");
    board.write(copy, &old.to_string());
    board.write("notes/a.md", "# A\n\nA healthy note.\n");
    board.committing();
    let findings = |scope: &str| {
        let output = board.run(&["--json", "check", scope]);
        let report = json(&output);
        let found: Vec<Value> = (report["data"].as_array().unwrap().iter())
            .filter(|item| item["kind"] == "finding")
            .cloned()
            .collect();
        (output.code, found, report)
    };
    let (code, found, report) = findings("/notes/a.md");
    assert_eq!((code, found.len()), (0, 0), "{report}");
    for scope in ["/", "/.board", "/.board/types/tasks/task/v3.schema"] {
        let (code, found, report) = findings(scope);
        assert_eq!((code, found.len()), (1, 1), "{scope}: {report}");
        assert_eq!(found[0]["path"], copy, "{scope}: {report}");
    }
}

/// The command that the hint of a call refused during `board check` names
/// works when run outside the check: it exits 0, makes exactly one commit,
/// "Refresh the tasks plugin's schemas", and the next `board check`
/// reports no stale copy.
#[test]
fn the_command_a_refused_call_s_hint_names_refreshes_the_tasks_schemas_with_one_commit() {
    let probe = StaleProbe::new();
    let (board, copy, old) = (&probe.board, STALE_COPY, &probe.old);
    let report = json(&probe.check());
    let called = probe.called();
    assert_eq!(called["code"], "board::plugin::schema_differs", "{called}");
    let hint = called["recovery"]["text"].as_str().unwrap();
    let command: Vec<&str> = hint.split('`').nth(1).unwrap().split_whitespace().collect();
    assert_eq!(command.first(), Some(&"board"), "{hint}");
    let before = board.head().to_string();
    let workdir = board.board.workdir();
    let ran = board.run(&command[1..]);
    assert_eq!(
        ran.code,
        0,
        "{hint}: {}{}",
        text(&ran.stdout),
        text(&ran.stderr)
    );
    assert_eq!(
        git(
            workdir,
            &["rev-list", "--count", &format!("{before}..HEAD")]
        ),
        "1",
        "{report}"
    );
    assert_eq!(git(workdir, &["rev-parse", "HEAD^"]), before);
    assert_eq!(board.subjects(1), ["Refresh the tasks plugin's schemas"]);
    let after = probe.check();
    let report = json(&after);
    let stale: Vec<&Value> = (report["data"].as_array().unwrap().iter())
        .filter(|item| item["kind"] == "finding" && item["path"] == copy)
        .collect();
    assert!(stale.is_empty(), "{report}");
    assert_eq!(after.code, 0, "{report}");
    let (refreshed, stamped) = board.unstamped(copy);
    assert!(stamped, "{report}");
    assert_ne!(&refreshed, old, "{report}");
}

/// A board that enables tasks and two installed plugins beside a changed
/// copy of the tasks v3 schema. The check of `probe` runs
/// `board call relay.go`, and `relay.go` runs `board call tasks.available`
/// and records what that call printed, so the tasks call is two plugin
/// calls deep.
struct Relayed {
    board: Fixture,
    data: Scenario,
    seen: PathBuf,
}

impl Relayed {
    fn new() -> Self {
        let mut board = Fixture::enabling(&["tasks"]);
        board.runs_board = true;
        let (mut old, _) = board.unstamped(STALE_COPY);
        old["description"] = json!("An older task schema.");
        let mut config: Value = serde_json::from_str(&board.read(".board/board.json")).unwrap();
        config["plugins"] = json!(["probe", "relay", "tasks"]);
        board
            .write(".board/board.json", &config.to_string())
            .write(STALE_COPY, &old.to_string());
        board.committing();
        let data = Scenario::new();
        let manifest = |name: &str, capability: &str, check: bool| {
            let mut manifest = json!({
                "$type": "board/plugin-manifest/v1",
                "name": name,
                "version": "0.1.0",
                "description": "",
                "run": ["sh", "./run"],
                "capabilities": [{
                    "name": capability,
                    "description": "",
                    "inputSchema": {"type": "object"},
                    "outputSchema": {"type": "object"},
                    "annotations": {"readOnlyHint": true},
                }],
            });
            if check {
                manifest["check"] = json!({"capability": capability, "codes": {}, "types": []});
            }
            manifest.to_string()
        };
        let root = board.board.workdir().display().to_string();
        let seen = data.workdir().join("seen");
        let probe = format!(
            "#!/bin/sh\ncat > /dev/null\n(cd '{root}' && \"$BOARD_BIN\" --json call relay.go) > /dev/null\nprintf '%s' '{{\"$type\": \"board/call-result/v1\", \"output\": {{\"findings\": []}}}}'\n"
        );
        let relay = format!(
            "#!/bin/sh\ncat > /dev/null\n(cd '{root}' && \"$BOARD_BIN\" --json call tasks.available) > '{}'\nprintf '%s' '{{\"$type\": \"board/call-result/v1\", \"output\": {{}}}}'\n",
            seen.display()
        );
        // The Board that `board check` runs reads its plugins from `plugins/`;
        // a Board a plugin starts reads them from `$XDG_DATA_HOME`.
        for folder in ["plugins", "xdg/board/plugins"] {
            data.write(
                &format!("{folder}/probe/plugin.json"),
                Item::File(&manifest("probe", "findings", true)),
            )
            .write(&format!("{folder}/probe/run"), Item::File(&probe))
            .write(
                &format!("{folder}/relay/plugin.json"),
                Item::File(&manifest("relay", "go", false)),
            )
            .write(&format!("{folder}/relay/run"), Item::File(&relay));
        }
        Self { board, data, seen }
    }

    /// Runs `board` in the board with both plugins installed, with
    /// `check` as the `BOARD_CHECK` Board read from its own environment.
    fn run(&self, check: Option<&str>, arguments: &[&str]) -> Output {
        let environment = board_plugin::Environment {
            check: check.map(Into::into),
            data: Some(self.data.workdir().join("xdg").into()),
            ..self.board.environment(&[])
        };
        let (output, _) = ran_in(
            self.board.board.workdir(),
            Some(&self.data),
            Some(self.board.cache.path()),
            environment,
            arguments,
            b"",
        );
        output
    }

    /// What relay's call of `board call tasks.available` printed.
    fn called(&self) -> Value {
        serde_json::from_slice(&std::fs::read(&self.seen).unwrap()).unwrap()
    }
}

/// A call of tasks that a plugin makes inside a plugin that `board check`
/// called still knows it runs during the check, so it refuses the stale
/// copy and `board check` makes no commit.
#[test]
fn a_tasks_call_two_plugin_calls_deep_in_board_check_refuses_a_stale_schema_and_commits_nothing() {
    let relayed = Relayed::new();
    let board = &relayed.board;
    let (commit, status, held) = (board.head(), board.status(), board.read(STALE_COPY));
    let checked = relayed.run(None, &["--json", "plugin", "findings"]);
    let report = json(&checked);
    assert_eq!(board.head(), commit, "board check made no commit: {report}");
    assert_eq!(board.status(), status, "{report}");
    assert_eq!(board.read(STALE_COPY), held, "the copy is the board's own");
    let called = relayed.called();
    assert_eq!(called["code"], "board::plugin::schema_differs", "{called}");
}

/// `BOARD_CHECK` in a person's own environment does not make a call
/// outside `board check` behave as one inside it: the same two-deep call
/// of tasks replaces the stale copy with one commit and runs.
#[test]
fn board_check_set_in_a_person_s_own_environment_leaves_a_nested_tasks_call_refreshing_the_schema()
{
    for check in ["1", "0", ""] {
        let relayed = Relayed::new();
        let board = &relayed.board;
        let commit = board.head();
        let ran = relayed.run(Some(check), &["--json", "call", "relay.go"]);
        assert_eq!(ran.code, 0, "{check:?}: {}", text(&ran.stdout));
        let called = relayed.called();
        assert!(called.get("code").is_none(), "{check:?}: {called}");
        assert_ne!(
            board.head(),
            commit,
            "{check:?}: the call refreshed the copy"
        );
        assert_eq!(board.subjects(1), ["Refresh the tasks plugin's schemas"]);
        let (_, stamped) = board.unstamped(STALE_COPY);
        assert!(stamped, "{check:?}");
    }
}
