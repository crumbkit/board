//! Shared fixtures and helpers for the `built_in_*` integration test binaries.
#![cfg_attr(
    test,
    allow(
        dead_code,
        reason = "shared helpers used across the four built_in test binaries"
    )
)]
#![cfg_attr(
    test,
    allow(
        unused_imports,
        reason = "re-exports used across the four built_in test binaries"
    )
)]

#[cfg(unix)]
pub(crate) mod shells {
    //! The shell reader shared by the `built_in` integration tests: reads a
    //! command line back through sh, bash, zsh and fish with a stand-in
    //! `board` on `PATH` that records its arguments.

    use std::io::Write as _;
    use std::path::Path;
    use std::process::{Command, Stdio};

    const EVERY_SHELL: &str = "BOARD_EVERY_SHELL";
    const SHELLS: [(&str, &[&str]); 4] = [
        ("sh", &[]),
        ("bash", &["--noprofile", "--norc"]),
        ("zsh", &["-f"]),
        ("fish", &["--no-config"]),
    ];
    const STAND_IN: &str = "#!/bin/sh\n\
        run=$(mktemp \"$BOARD_READ/run.XXXXXX\")\n\
        for argument in \"$@\"; do printf '%s\\0' \"$argument\" >> \"$run\"; done\n\
        cat > /dev/null\n";

    pub(crate) type Reading = Result<Vec<Vec<String>>, String>;

    pub(crate) fn read_back(line: &str) -> Vec<(&'static str, Reading)> {
        let scratch = tempfile::tempdir().unwrap();
        let bin = scratch.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        let stand_in = bin.join("board");
        std::fs::write(&stand_in, STAND_IN).unwrap();
        let mut permissions = std::fs::metadata(&stand_in).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        std::fs::set_permissions(&stand_in, permissions).unwrap();
        let mut read = Vec::new();
        for (shell, options) in SHELLS {
            let log = scratch.path().join(format!("{shell}.read"));
            std::fs::create_dir(&log).unwrap();
            if let Some(reading) = run(shell, options, line, &bin, &log) {
                read.push((shell, reading));
            }
        }
        read
    }

    fn run(shell: &str, options: &[&str], line: &str, bin: &Path, log: &Path) -> Option<Reading> {
        let every = std::env::var_os(EVERY_SHELL).is_some();
        let Some(program) = std::env::var_os("PATH").and_then(|path| {
            std::env::split_paths(&path)
                .map(|dir| dir.join(shell))
                .find(|program| program.is_file())
        }) else {
            assert!(shell != "sh" && !every, "{shell} is not installed");
            return None;
        };
        let path = format!("{}:/usr/bin:/bin", bin.display());
        let started = Command::new(program)
            .args(options)
            .env_clear()
            .env("PATH", path)
            .env("LC_ALL", "C.UTF-8")
            .env("HOME", bin)
            .env("BOARD_READ", log)
            .current_dir(bin)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = started.unwrap_or_else(|error| panic!("{shell} did not start: {error}"));
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(format!("{line}\n").as_bytes()).unwrap();
        drop(stdin);
        let output = child.wait_with_output().unwrap();
        if !output.status.success() || !output.stdout.is_empty() || !output.stderr.is_empty() {
            return Some(Err(format!(
                "{}; stdout {:?}; stderr {:?}",
                output.status,
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        let mut runs: Vec<Vec<String>> = (std::fs::read_dir(log).unwrap())
            .map(|run| {
                let bytes = std::fs::read(run.unwrap().path()).unwrap();
                let text = String::from_utf8(bytes).unwrap();
                text.split_terminator('\0').map(str::to_owned).collect()
            })
            .collect();
        runs.sort();
        Some(Ok(runs))
    }

    pub(crate) const PLAIN: &str = "plainvalue";

    pub(crate) fn assert_one_word(line: &str, twin: &str, value: &str) {
        let expected = read_back(twin);
        let read = read_back(line);
        let mut differ = Vec::new();
        for ((shell, twin_reading), (_, reading)) in expected.into_iter().zip(read) {
            let twin_runs =
                twin_reading.unwrap_or_else(|fault| panic!("{shell} on `{twin}`: {fault}"));
            assert!(!twin_runs.is_empty(), "{shell} ran no board in `{twin}`");
            let mut wanted: Vec<Vec<String>> = (twin_runs.iter())
                .map(|run| run.iter().map(|word| word.replace(PLAIN, value)).collect())
                .collect();
            wanted.sort();
            if reading.as_ref() != Ok(&wanted) {
                differ.push(format!(
                    "{shell} reads `{line}` as {reading:?}, not {wanted:?}"
                ));
            }
        }
        assert!(differ.is_empty(), "{}", differ.join("\n"));
    }

    pub(crate) fn commands(text: &str) -> Vec<&str> {
        (text.split('`').enumerate())
            .filter(|(index, span)| {
                index % 2 == 1 && (span.starts_with("board ") || span.starts_with("echo "))
            })
            .map(|(_, span)| span)
            .collect()
    }

    pub(crate) const VALUES: &[&str] = &["Jane's notes", "a b", "-x", "$HOME", "C:\\books"];
}

pub(crate) use std::collections::{BTreeMap, BTreeSet};
pub(crate) use std::ffi::OsString;
pub(crate) use std::path::{Path, PathBuf};

pub(crate) use board_cli::RunContext as Context;
pub(crate) use board_cli::report::Output;
pub(crate) use board_cli::run::Traced as Ran;
pub(crate) use board_model::{BINARY_NAME, Code, Fields, LogicalPath, ObjectId};
pub(crate) use board_scenario::seed::{Exhibit, NOT_CHECKED, NOT_REPRODUCED, Seed, mount_of};
pub(crate) use board_scenario::{Item, Scenario};
pub(crate) use serde_json::{Value, json};

/// The `board` binary built by Cargo for this integration test run.
pub(crate) fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_board"))
}

/// Runs `arguments` as the binary does, and records in `ran` what the run
/// recorded.
pub(crate) fn run(
    arguments: impl IntoIterator<Item = OsString>,
    context: &Context,
    stdin: &mut dyn std::io::Read,
    ran: &mut Ran,
) -> Output {
    *ran = Ran::default();
    board_cli::run_traced(arguments, context, stdin, ran)
}

pub(crate) fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap()
}

pub(crate) fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The steps of a JSON failure, its recovery and then each alternative,
/// written as text: a hint as its advice and a run as ``run `<call>` ``,
/// joined with `; `.
pub(crate) fn steps_text(failure: &Value) -> String {
    let alternatives = failure["alternatives"].as_array().into_iter().flatten();
    let steps = std::iter::once(&failure["recovery"]).chain(alternatives);
    let texts: Vec<String> = steps
        .filter_map(|step| match step["kind"].as_str()? {
            "run" => Some(format!("run `{}`", step["call"].as_str()?)),
            _ => step["text"].as_str().map(str::to_owned),
        })
        .collect();
    texts.join("; ")
}

pub(crate) const CONFIG: &str = r#"{"$type": "board/config/v1"}"#;

/// The hint line of a text error.
pub(crate) fn hint_of(output: &Output) -> String {
    let stderr = text(&output.stderr);
    stderr
        .lines()
        .find_map(|line| line.strip_prefix("  help:  "))
        .unwrap_or_default()
        .to_owned()
}

const TASK_SCHEMA: &str = r#"{
  "type": "object",
  "required": ["title"],
  "properties": {
    "title": {"type": "string"},
    "project": {"type": "string", "format": "board-ref", "x-board-type": "lr/project/v1"}
  }
}"#;

pub(crate) fn board() -> Scenario {
    let scenario = Scenario::board();
    scenario
        .write(
            ".board/types/lr/task/v1.schema.json",
            Item::File(TASK_SCHEMA),
        )
        .write(
            ".board/types/lr/project/v1.schema.json",
            Item::File(r#"{"type": "object"}"#),
        )
        .write(
            "projects/p.json",
            Item::File(r#"{"$type": "lr/project/v1"}"#),
        );
    scenario
}

/// A board that commits each put as a test identity.
pub(crate) fn committing() -> Scenario {
    let scenario = board();
    scenario.identified();
    scenario
}

/// Call handler stored on a [`TestPlugin`].
type TestCall = Box<
    dyn Fn(
            &dyn board_ops::Host,
            &board_model::CapabilityName,
            Value,
        ) -> Result<Value, board_ops::PluginError>
        + Sync,
>;

/// A test plugin built into a test `Context`, without spawning a subprocess.
pub(crate) struct TestPlugin {
    manifest: Value,
    schemas: Vec<(board_model::RecordType, Value)>,
    call: TestCall,
}

impl board_ops::Plugin for TestPlugin {
    fn manifest(&self) -> board_plugin::Manifest {
        board_plugin::Manifest::built_in(self.manifest.clone(), board_validate::Schema::compile)
            .unwrap()
    }

    fn schemas(&self) -> Vec<(board_model::RecordType, Value)> {
        self.schemas.clone()
    }

    fn call(
        &self,
        host: &dyn board_ops::Host,
        capability: &board_model::CapabilityName,
        input: Value,
    ) -> Result<Value, board_ops::PluginError> {
        (self.call)(host, capability, input)
    }
}

/// Builds a leaked `&'static dyn Plugin` from a manifest JSON string, optional
/// `(record_type, schema_json)` pairs, and a call handler.
pub(crate) fn stub_plugin(
    manifest: &str,
    schemas: &[(&str, &str)],
    call: impl Fn(
        &dyn board_ops::Host,
        &board_model::CapabilityName,
        Value,
    ) -> Result<Value, board_ops::PluginError>
    + Sync
    + 'static,
) -> &'static dyn board_ops::Plugin {
    let manifest: Value = serde_json::from_str(manifest).unwrap();
    let schemas = schemas
        .iter()
        .map(|(t, s)| (t.parse().unwrap(), serde_json::from_str(s).unwrap()))
        .collect();
    Box::leak(Box::new(TestPlugin {
        manifest,
        schemas,
        call: Box::new(call),
    }))
}

/// Bundles `plugins` into a `board_ops::BuiltIn` for tests.
pub(crate) fn built_in_plugins(plugins: Vec<&'static dyn board_ops::Plugin>) -> board_ops::BuiltIn {
    board_ops::BuiltIn(Box::leak(plugins.into_boxed_slice()))
}

/// The unshown refusal's message up to its reason, the approved text.
const UNSHOWN: &str = "the command failed, and the credential scan of what it printed could not finish, so Board prints none of it: ";

/// The unshown refusal's help, the approved text.
const UNSHOWN_HELP: &str = "install or update gitleaks (`brew install gitleaks`), or run the command again when the machine is less busy";

/// The reason the unshown refusal gives, when `output` printed that
/// refusal and nothing else: three lines on stderr, or one
/// board/failure/v1 document on stdout, which names no fields.
pub(crate) fn unshown_reason(output: &Output) -> Option<String> {
    if output.error.as_deref() != Some("board::run::unshown") {
        return None;
    }
    let (stdout, stderr) = (text(&output.stdout), text(&output.stderr));
    if stdout.is_empty() {
        let help = format!("\n  help:  {UNSHOWN_HELP}\n  code:  board::run::unshown\n");
        let why = (stderr.strip_prefix("error: "))
            .and_then(|rest| rest.strip_prefix(UNSHOWN))
            .and_then(|rest| rest.strip_suffix(&help))?;
        return (!why.contains('\n')).then(|| why.to_owned());
    }
    let document: Value = serde_json::from_str(&stdout).ok()?;
    let why = document["message"]
        .as_str()?
        .strip_prefix(UNSHOWN)?
        .to_owned();
    let expected = json!({
        "schema": "board/failure/v1",
        "code": "board::run::unshown",
        "message": format!("{UNSHOWN}{why}"),
        "recovery": {"kind": "hint", "text": UNSHOWN_HELP},
    });
    let one_line = stdout.ends_with('\n') && stdout.trim_end().lines().count() == 1;
    (stderr.is_empty() && one_line && document == expected).then_some(why)
}

/// The absolute path of the real gitleaks on the PATH these tests run
/// with, which a test names because Board never searches `PATH` for it.
pub(crate) fn gitleaks() -> OsString {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path)
        .map(|directory| directory.join("gitleaks"))
        .find(|program| program.is_file())
        .expect("the tests need gitleaks on PATH");
    found.into_os_string()
}

/// The `PATH` the built-in plugins' processes see.
pub(crate) const PATH: &str = "/usr/bin:/bin";

/// Runs `board` in `directory` with the binary's built-in plugins and those
/// installed in `data`, if any, and returns what the run recorded.
pub(crate) fn built_in(
    directory: &Path,
    data: Option<&Scenario>,
    arguments: &[&str],
) -> (Output, Ran) {
    cached(directory, data, None, arguments)
}

/// Runs `board` as [`built_in`] does, keeping its index in `cache`, or in
/// memory without one.
pub(crate) fn cached(
    directory: &Path,
    data: Option<&Scenario>,
    cache: Option<&Path>,
    arguments: &[&str],
) -> (Output, Ran) {
    cached_with(directory, data, cache, PATH, &[], arguments, b"")
}

/// [`cached`] with `path` as the `PATH`, `inherited` as the variables Board
/// inherited, and `stdin` as the standard input.
pub(crate) fn cached_with(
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
pub(crate) fn environment(path: &str, inherited: &[(&str, &str)]) -> board_plugin::Environment {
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
pub(crate) fn running_board(
    environment: board_plugin::Environment,
    home: &Path,
) -> board_plugin::Environment {
    let mut inherited = environment.inherited.clone();
    inherited.or_insert("XDG_STATE_HOME", home.into());
    board_plugin::Environment {
        binary: Some(binary().into_os_string()),
        inherited,
        cache: Some(home.into()),
        config: Some(home.into()),
        ..environment
    }
}

/// [`cached_with`] with the whole `environment` Board runs with.
pub(crate) fn ran_in(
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
pub(crate) fn ran_in_built(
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

/// A board that does not commit, with built-in plugins enabled and an index
/// cache of its own.
pub(crate) struct Fixture {
    pub(crate) board: Scenario,
    pub(crate) cache: tempfile::TempDir,
    pub(crate) path: String,
    /// Whether a plugin may run the built `board`.
    pub(crate) runs_board: bool,
}

/// Writes the schemas shipped by `plugins` (stamped with this build's
/// release) and `.board/board.json` directly onto a fresh uncommitted board,
/// matching `board plugin enable` byte-for-byte without spawning or locking.
fn enable_direct(board: &Scenario, plugins: &[&str]) {
    if plugins.is_empty() {
        let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
        board.write(".board/board.json", Item::File(config));
        return;
    }
    let mut enabled: Vec<board_model::PluginName> = Vec::new();
    for plugin in plugins {
        let name: board_model::PluginName = plugin.parse().unwrap();
        let built = (board_plugins::BUILT_IN.0.iter())
            .find(|built| {
                let manifest = built.manifest();
                manifest.name == name || manifest.former_names.contains(&name)
            })
            .unwrap_or_else(|| panic!("no built-in plugin named {plugin}"));
        let manifest = built.manifest();
        let release = env!("CARGO_PKG_VERSION")
            .parse::<board_ops::Version>()
            .unwrap()
            .to_string();
        for (record_type, mut schema) in built.schemas() {
            if let Some(object) = schema.as_object_mut() {
                object.insert("x-board-release".to_owned(), Value::String(release.clone()));
            }
            let canonical = board_model::canonical_json(&schema);
            board.write(&record_type.schema_path(), Item::File(canonical.as_str()));
        }
        match manifest.enabling(&enabled) {
            None => enabled.push(name),
            Some(entry) if *entry != name && manifest.name == name => {
                let former = |one: &board_model::PluginName| manifest.former_names.contains(one);
                if let Some(first) = enabled.iter().position(former) {
                    enabled = enabled
                        .into_iter()
                        .enumerate()
                        .filter_map(|(at, one)| {
                            if at == first {
                                Some(name.clone())
                            } else {
                                (!former(&one)).then_some(one)
                            }
                        })
                        .collect();
                }
            }
            Some(_) => {}
        }
    }
    let config = json!({
        "$type": "board/config/v1",
        "commit_on_put": false,
        "plugins": enabled,
    });
    let canonical = board_model::canonical_json(&config);
    board.write(".board/board.json", Item::File(canonical.as_str()));
}

impl Fixture {
    /// A board that enables each of `plugins` directly onto a fresh
    /// uncommitted tree, matching `board plugin enable` byte-for-byte.
    pub(crate) fn enabling(plugins: &[&str]) -> Self {
        let board = Scenario::new();
        enable_direct(&board, plugins);
        Self {
            board,
            cache: tempfile::tempdir().unwrap(),
            path: PATH.to_owned(),
            runs_board: false,
        }
    }

    /// A board that enables each of `plugins` by running `board plugin enable`,
    /// for tests whose purpose is verifying `board plugin enable` itself.
    pub(crate) fn enabling_via_cli(plugins: &[&str]) -> Self {
        let fixture = Self::enabling(&[]);
        for plugin in plugins {
            let enabled = fixture.run(&["plugin", "enable", plugin]);
            assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
        }
        fixture
    }

    pub(crate) fn write(&self, path: &str, text: &str) -> &Self {
        self.board.write(path, Item::File(text));
        self
    }

    /// Makes the board commit each write, and commits every file it holds,
    /// so a test can read the commit a migration writes.
    pub(crate) fn committing(&self) {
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
    pub(crate) fn squash(&self) {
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
    pub(crate) fn status(&self) -> String {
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
    pub(crate) fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(root: &Path, directory: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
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
    pub(crate) fn subjects(&self, count: usize) -> Vec<String> {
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
    pub(crate) fn head(&self) -> ObjectId {
        self.board.head().unwrap().id
    }

    /// The message of the commit the board stands on.
    pub(crate) fn message(&self) -> String {
        self.board.head().unwrap().message
    }

    pub(crate) fn delete(&self, path: &str) {
        self.board.write(path, Item::Deleted);
    }

    /// The text of the file at `path` from the board's root.
    pub(crate) fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.board.workdir().join(path)).unwrap()
    }

    /// The board's copy of a schema at `path`, without the release stamp
    /// a refresh adds, and whether it carried one.
    pub(crate) fn unstamped(&self, path: &str) -> (Value, bool) {
        let mut schema: Value = serde_json::from_str(&self.read(path)).unwrap();
        let stamped = (schema.as_object_mut().unwrap())
            .remove("x-board-release")
            .is_some();
        (schema, stamped)
    }

    /// The environment the fixture's Board runs with.
    pub(crate) fn environment(&self, inherited: &[(&str, &str)]) -> board_plugin::Environment {
        let environment = environment(&self.path, inherited);
        if self.runs_board {
            running_board(environment, &self.cache.path().join("home"))
        } else {
            environment
        }
    }

    /// Runs `board` in the board's root with its cache.
    pub(crate) fn run(&self, arguments: &[&str]) -> Output {
        self.run_with(arguments, "")
    }

    /// Runs `board` in the board's root with its cache and `stdin` as its
    /// standard input.
    pub(crate) fn run_with(&self, arguments: &[&str], stdin: &str) -> Output {
        self.run_inheriting(arguments, stdin, &[])
    }

    /// [`Self::run_with`] with `inherited` among the variables Board
    /// inherited, which a capability's `env` may pass on.
    pub(crate) fn run_inheriting(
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
    pub(crate) fn json(&self, arguments: &[&str]) -> Value {
        let arguments: Vec<&str> = std::iter::once("--json")
            .chain(arguments.iter().copied())
            .collect();
        json(&self.run(&arguments))
    }

    /// The output of `board call <target>` with `flags`, which starts no
    /// plugin process; `started` does not count a process a built-in runs
    /// through `Host::run`. With `cold`, the call keeps its index in memory,
    /// as after the cache is deleted.
    pub(crate) fn answer(&self, target: &str, flags: &[&str], cold: bool) -> Value {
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

    pub(crate) fn call(&self, target: &str, flags: &[&str]) -> Value {
        self.answer(target, flags, false)
    }

    /// The failure `board call <target>` prints when it is refused.
    pub(crate) fn refusal(&self, target: &str, flags: &[&str]) -> Value {
        let arguments: Vec<&str> = ["--json", "call", target]
            .into_iter()
            .chain(flags.iter().copied())
            .collect();
        let output = self.run(&arguments);
        assert_ne!(output.code, 0, "{}", text(&output.stdout));
        json(&output)
    }

    /// Each entry's code from `board check --healthy --all` whose path starts
    /// with `prefix`; `None` when it is whole.
    pub(crate) fn checked(&self, prefix: &str) -> BTreeMap<String, Option<String>> {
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
pub(crate) fn is_markdown(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|extension| extension == "md")
}

/// `base` with each of `fields` added or replacing its own, as JSON text.
pub(crate) fn record(mut base: Value, fields: &Value) -> String {
    for (name, value) in fields.as_object().unwrap() {
        base[name] = value.clone();
    }
    base.to_string()
}

/// `entries` by path, each with `code`, as [`Fixture::checked`] gives them.
pub(crate) fn codes(entries: &[(&str, Option<&str>)]) -> BTreeMap<String, Option<String>> {
    (entries.iter())
        .map(|(path, code)| ((*path).to_owned(), code.map(str::to_owned)))
        .collect()
}

/// `text`, a schema `plugin enable` wrote, without the release it stamped
/// in `x-board-release`, in canonical form, as `shipped` gives a schema.
pub(crate) fn unstamped(text: &str) -> String {
    let mut schema: Value = serde_json::from_str(text).unwrap();
    schema.as_object_mut().unwrap().remove("x-board-release");
    board_model::canonical_json(&schema).as_str().to_owned()
}

/// The schemas the built-in `plugin` ships, by their path in a board.
pub(crate) fn shipped(plugin: &str) -> Vec<(String, String)> {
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
pub(crate) fn repository(plugins: &[&str], files: &[(&str, String)]) -> (Scenario, ObjectId) {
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
pub(crate) fn mount(fixture: &Fixture, path: &str, repository: &Scenario, commit: ObjectId) {
    fixture.write(path, &mount_of(&repository.path(), commit));
}

/// The owner's personal board, which does not commit, named in a known
/// boards file, and an index cache.
pub(crate) struct Personal {
    pub(crate) board: Scenario,
    pub(crate) xdg: Scenario,
    /// The index cache.
    pub(crate) cache: tempfile::TempDir,
}

impl Personal {
    /// The personal board, enabling each of `plugins`.
    pub(crate) fn enabling(plugins: &[&str]) -> Self {
        let board = Scenario::new();
        enable_direct(&board, plugins);
        let personal = Self {
            board,
            xdg: Scenario::new(),
            cache: tempfile::tempdir().unwrap(),
        };
        let known = json!({"personal": personal.board.path()}).to_string();
        personal.xdg.write("board/config.json", Item::File(&known));
        personal
    }

    /// Enables each of `plugins` in the board at `directory`.
    pub(crate) fn enable(&self, directory: &Path, plugins: &[&str]) {
        for plugin in plugins {
            let enabled = self.run_in(directory, &["plugin", "enable", plugin], "");
            assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
        }
    }

    /// Runs `board` in `directory` with the known boards file, and `stdin`
    /// as its standard input.
    pub(crate) fn run_in(&self, directory: &Path, arguments: &[&str], stdin: &str) -> Output {
        self.run_as(None, directory, arguments, stdin)
    }

    /// [`Personal::run_in`] with `BOARD_PLUGIN` set to `plugin`, as a
    /// plugin's own process runs `board`.
    pub(crate) fn run_as(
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
    pub(crate) fn run_adjusted(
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
    pub(crate) fn run(&self, arguments: &[&str]) -> Output {
        self.run_in(self.board.workdir(), arguments, "")
    }

    pub(crate) fn write(&self, path: &str, text: &str) -> &Self {
        self.board.write(path, Item::File(text));
        self
    }

    /// The record at `path`, read from the working tree, or `None`.
    pub(crate) fn record(&self, path: &str) -> Option<Value> {
        let file = (self.board.workdir()).join(format!("{}.json", path.trim_start_matches('/')));
        let text = std::fs::read_to_string(file).ok()?;
        Some(serde_json::from_str(&text).unwrap())
    }
}

/// A board that does not commit.
pub(crate) fn uncommitted() -> Scenario {
    let board = Scenario::new();
    let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
    board.write(".board/board.json", Item::File(config));
    board
}
