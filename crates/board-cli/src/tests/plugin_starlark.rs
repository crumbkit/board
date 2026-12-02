//! A plugin's starlark code through the binary, beside a built-in plugin
//! `sweep` that ships its code: `board plugin list`, `copy`, `check`,
//! `review` and `run`, the shipped code run through `board call`, each tier
//! refusal beside its admitted twin, and the trailer on each commit a
//! plugin's code causes.

use board_model::{CapabilityName, RecordType};
use board_ops::{BuiltIn, Host, Plugin, PluginError, Shipped, run_shipped};
use board_plugin::Manifest;
use board_scenario::signer::Signer;

use super::*;

/// Shipped code that counts the plugin records it can read, and stamps a
/// record in its own data folder.
const SWEEP_SOURCE: &str = "\
def sweep(input):
    return {'count': len(board.records(type = 'board/plugin/v1'))}

def stamp(input):
    board.put('/plugins/sweep/data/stamp', {'$type': 'board/plugin/v1', 'summary': 'Stamped.', 'customises': 'sweep'})
    return {'count': 1}
";

static SWEEP: Shipped = Shipped {
    plugin: "sweep",
    source: SWEEP_SOURCE,
    summary: "Sweep, as shipped",
    capabilities: &["sweep", "stamp"],
    types: &[],
};

/// A built-in plugin whose capabilities run its shipped starlark code:
/// `sweep`, which reads, and `stamp`, which writes.
struct Sweep;

impl Plugin for Sweep {
    fn manifest(&self) -> Manifest {
        let capability = |name: &str, read_only: bool| {
            json!({
                "name": name,
                "description": format!("{name} the board."),
                "inputSchema": {"type": "object"},
                "outputSchema": {"type": "object"},
                "annotations": {"readOnlyHint": read_only},
            })
        };
        Manifest::built_in(json!({
            "$type": "board/plugin-manifest/v1",
            "name": "sweep",
            "version": "0.1.0",
            "description": "Sweeps the board.",
            "capabilities": [capability("sweep", true), capability("stamp", false)],
        }))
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
        run_shipped(host, &SWEEP, capability.as_str(), &input)
    }

    fn starlark(&self) -> Option<&'static Shipped> {
        Some(&SWEEP)
    }
}

static PLUGINS: &[&dyn Plugin] = &[&Sweep];

/// The personal board, committing each put as a test identity, with the
/// sweep plugin enabled, the test signer and an index cache.
struct Code {
    board: Scenario,
    xdg: Scenario,
    signer: Signer,
    cache: tempfile::TempDir,
}

impl Code {
    fn new() -> Self {
        let code = Self {
            board: Scenario::new(),
            xdg: Scenario::new(),
            signer: Signer::new(),
            cache: tempfile::tempdir().unwrap(),
        };
        code.board.identified().write(
            ".board/board.json",
            Item::File(r#"{"$type": "board/config/v1", "commit_on_put": true}"#),
        );
        let known = json!({"personal": code.board.path()}).to_string();
        code.xdg.write("board/config.json", Item::File(&known));
        let enabled = code.run(&["plugin", "enable", "sweep"]);
        assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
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
        let context = Context {
            start: self.board.workdir().to_path_buf(),
            home: None,
            cache: Some(self.cache.path().to_path_buf()),
            plugins: None,
            boards: Some(self.xdg.workdir().join("board/config.json")),
            signer: Some(self.signer.program().into_os_string()),
            allowed_signers: Some(self.signer.allowed()),
            attention_allowed_signers: Some(self.signer.allowed()),
            environment: board_plugin::Environment {
                path: Some("/usr/bin:/bin".into()),
                ..board_plugin::Environment::default()
            },
            complete: None,
            terminal: false,
            browser: None,
            binary: None,
            cursor: None,
            built_in: BuiltIn(PLUGINS),
        };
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

    /// The `tier` and `blob` `board plugin list` gives the plugin `name`.
    fn listed(&self, name: &str) -> (Value, Value) {
        let listed = self.json(&["plugin", "list"]).unwrap();
        let rows = listed.as_array().unwrap();
        let row = (rows.iter()).find(|row| row["name"] == name).unwrap();
        (row["tier"].clone(), row["blob"].clone())
    }

    fn tier(&self, name: &str) -> Value {
        self.listed(name).0
    }

    /// Writes the board's own plugin `name` offering `tally`, which
    /// writes, declaring `writes`, with `source`.
    fn tally(&self, name: &str, writes: &[&str], source: &str) {
        let record = json!({
            "$type": "board/plugin/v1",
            "summary": "Tally the board.",
            "capabilities": [{
                "name": "tally",
                "description": "Tally.",
                "input": {"type": "object", "properties": {"n": {"type": "integer"}}, "additionalProperties": false},
                "output": {"type": "object", "required": ["count"]},
                "read_only": false,
            }],
            "writes": writes,
        });
        self.write(&format!("plugins/{name}/plugin.json"), &record.to_string());
        self.write(&format!("plugins/{name}/main.star"), source);
    }

    /// `board plugin run --name tally --capability tally --input <input>`.
    fn tally_run(&self, input: &Value) -> Result<Value, Value> {
        let input = input.to_string();
        let arguments = ["plugin", "run", "--name", "tally", "--capability", "tally"];
        let mut arguments = arguments.to_vec();
        arguments.extend(["--input", &input]);
        self.json(&arguments)
    }

    fn tally_refused(&self, input: &Value) -> (String, Option<String>) {
        let error = self.tally_run(input).expect_err("refused");
        let code = error["code"].as_str().unwrap_or_default().to_owned();
        let inner = error["fields"]["code"].as_str().map(str::to_owned);
        (code, inner)
    }
}

#[test]
fn list_shows_shipped_code_in_the_owner_tier_with_its_blob_and_a_boards_own_plugin_beside_it() {
    let code = Code::new();
    assert_eq!(
        code.listed("sweep"),
        (
            json!("owner"),
            json!(code.board.blob(SWEEP_SOURCE).to_string())
        )
    );
    code.tally("tally", &[], "def tally(input):\n    return {'count': 1}\n");
    assert_eq!(code.tier("tally"), "lower");
    let listed = code.json(&["plugin", "list"]).unwrap();
    let names: Vec<&str> = (listed.as_array().unwrap().iter())
        .filter_map(|row| row["name"].as_str())
        .collect();
    assert_eq!(names, ["sweep", "tally"]);
    let text = text(&code.run(&["plugin", "list"]).stdout);
    assert!(text.contains("tally disabled lower tier"), "{text}");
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
    assert_eq!(
        code.tier("sweep"),
        "owner",
        "a copy equal to the shipped code"
    );
}

#[test]
fn a_remix_of_shipped_code_drops_to_the_lower_tier_and_restoring_the_source_lifts_it_again() {
    let code = Code::new();
    code.json(&["plugin", "copy", "--name", "sweep"]).unwrap();
    let remix = format!("{SWEEP_SOURCE}# remixed\n");
    code.write("plugins/sweep/main.star", &remix);
    assert_eq!(
        code.listed("sweep"),
        (json!("lower"), json!(code.board.blob(&remix).to_string()))
    );
    code.write("plugins/sweep/main.star", SWEEP_SOURCE);
    assert_eq!(code.tier("sweep"), "owner");
}

#[test]
fn check_refuses_code_that_does_not_parse_or_lacks_a_function_and_admits_code_defining_each() {
    let code = Code::new();
    let shipped = code.json(&["plugin", "check", "--name", "sweep"]).unwrap();
    assert_eq!(shipped["functions"], json!(["sweep", "stamp"]));
    assert_eq!(shipped["tier"], "owner");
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
    code.tally("tally", &[], "def tally(input):\n    return {'count': 1}\n");
    code.json(&["plugin", "check", "--name", "tally"]).unwrap();
    code.write(
        "plugins/tally/plugin.json",
        r#"{"$type": "board/plugin/v1", "summary": "Neither."}"#,
    );
    let refused = code.refused(&["plugin", "check", "--name", "tally"]);
    assert_eq!(refused.0, "board::plugin::code_invalid");
}

#[test]
fn run_commits_the_codes_writes_once_with_its_trailer_and_returns_its_output() {
    let code = Code::new();
    let source = "\
def tally(input):
    board.put('/plugins/tally/data/a', {'$type': 'board/plugin/v1', 'summary': 'A note.', 'customises': 'sweep'})
    print('tallied')
    return {'count': input.get('n', 0) + 1}
";
    code.tally("tally", &[], source);
    let ran = code.tally_run(&json!({"n": 2})).unwrap();
    assert_eq!(ran["output"], json!({"count": 3}));
    assert_eq!(ran["tier"], "lower");
    assert!(
        code.message().ends_with(&format!(
            "\n\nBoard-Plugin: tally@{}",
            code.board.blob(source)
        )),
        "{}",
        code.message()
    );
    let printed = code.run(&["plugin", "run", "--name", "tally", "--capability", "tally"]);
    let stderr = text(&printed.stderr);
    assert!(
        stderr.contains("warning: board::plugin::printed: the plugin tally printed: tallied"),
        "{stderr}"
    );
}

#[test]
fn either_tier_refuses_an_undeclared_type_and_admits_the_same_write_once_it_is_declared() {
    let code = Code::new();
    let source = "\
def tally(input):
    board.put('/notes/a', {'$type': 'board/plugin/v1', 'summary': 'A note.', 'customises': 'sweep'})
    return {'count': 1}
";
    code.tally("tally", &[], source);
    let refused = code.tally_refused(&json!({}));
    assert_eq!(refused.0, "board::plugin::undeclared_write");
    assert!(!code.exists("notes/a.json"));
    code.tally("tally", &["board/plugin/v1"], source);
    code.tally_run(&json!({})).unwrap();
    assert!(code.exists("notes/a.json"));
}

#[test]
fn the_lower_tier_refuses_a_call_that_writes_and_admits_a_read_only_one() {
    let code = Code::new();
    let writing = "\
def tally(input):
    board.call('sweep.stamp', {})
    return {'count': 1}
";
    code.tally("tally", &[], writing);
    let refused = code.tally_refused(&json!({}));
    assert_eq!(refused.0, "board::plugin::write_call");
    let reading = "\
def tally(input):
    out, err = board.call('sweep.sweep', {})
    return {'count': out['count']}
";
    code.tally("tally", &[], reading);
    let ran = code.tally_run(&json!({})).unwrap();
    assert_eq!(ran["output"], json!({"count": 1}));
}

#[test]
fn reading_effects_is_refused_in_every_tier_and_reading_beside_it_is_admitted() {
    let code = Code::new();
    code.tally(
        "tally",
        &[],
        "def tally(input):\n    board.get('/effects/pending/a')\n    return {'count': 1}\n",
    );
    let refused = code.tally_refused(&json!({}));
    assert_eq!(refused.0, "board::plugin::protected");
    code.tally(
        "tally",
        &[],
        "def tally(input):\n    board.get('/notes/a')\n    return {'count': 1}\n",
    );
    code.tally_run(&json!({})).unwrap();
}

#[test]
fn refuse_ends_the_run_with_the_plugins_own_code_and_nothing_it_queued_is_written() {
    let code = Code::new();
    let source = "\
def tally(input):
    board.put('/plugins/tally/data/a', {'$type': 'board/plugin/v1', 'summary': 'A note.', 'customises': 'sweep'})
    if input.get('n') == 1:
        refuse('tally::run::one', 'one is refused', 'give two')
    if input.get('n') == 2:
        refuse('other::run::two', 'two is refused', None)
    return {'count': 0}
";
    code.tally("tally", &[], source);
    let own = code.tally_refused(&json!({"n": 1}));
    assert_eq!(own.0, "tally::run::one");
    let other = code.tally_refused(&json!({"n": 2}));
    assert_eq!(
        other,
        (
            "board::plugin::bad_output".to_owned(),
            Some("other::run::two".to_owned())
        )
    );
    assert!(!code.exists("plugins/tally/data/a.json"));
    code.tally_run(&json!({"n": 3})).unwrap();
    assert!(code.exists("plugins/tally/data/a.json"));
}

#[test]
fn a_plugins_own_refusal_keeps_its_message_and_names_its_fields_and_line_and_one_without_fields_names_its_line()
 {
    let code = Code::new();
    let source = "\
def tally(input):
    if input.get('n') == 1:
        refuse('tally::run::one', 'one is refused', 'give two', fields = {'field': 'n'})
    refuse('tally::run::other', 'all are refused', 'give one')
";
    code.tally("tally", &[], source);
    let named = code.tally_run(&json!({"n": 1})).expect_err("refused");
    assert_eq!(
        (
            &named["message"],
            &named["fields"]["field"],
            &named["fields"]["line"]
        ),
        (&json!("one is refused"), &json!("n"), &json!(3)),
        "{named}"
    );
    let bare = code.tally_run(&json!({})).expect_err("refused");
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
    code.tally("tally", &[], "def tally(input):\n    return {'count': 1}\n");
    let refused = code.tally_refused(&json!({"n": "two"}));
    assert_eq!(refused.0, "board::plugin::bad_input");
    code.tally_run(&json!({"n": 2})).unwrap();
}

#[test]
fn run_refuses_a_copy_that_customises_a_built_in_plugin_and_runs_the_boards_own_plugin() {
    let code = Code::new();
    code.json(&["plugin", "copy", "--name", "sweep"]).unwrap();
    let refused = code.refused(&["plugin", "run", "--name", "sweep", "--capability", "sweep"]);
    assert_eq!(refused.0, "board::plugin::run_customised");
    code.tally("tally", &[], "def tally(input):\n    return {'count': 1}\n");
    code.tally_run(&json!({})).unwrap();
}

#[test]
fn the_owners_approval_lifts_a_plugin_to_the_owner_tier_until_its_source_changes() {
    let code = Code::new();
    let writing = "\
def tally(input):
    board.call('sweep.stamp', {})
    return {'count': 1}
";
    code.tally("tally", &[], writing);
    assert_eq!(code.tier("tally"), "lower");
    let asked = code
        .json(&["plugin", "review", "--name", "tally"])
        .unwrap_err();
    assert_eq!(asked["code"], "board::settings::asked");
    let effect = asked["fields"]["effect"].as_str().unwrap().to_owned();
    let answered = code.run(&["answer", &effect, "approve"]);
    assert_eq!(answered.code, 0, "{}", text(&answered.stderr));
    assert_eq!(code.tier("tally"), "owner");
    let reviewed = code.json(&["plugin", "review", "--name", "tally"]).unwrap();
    assert_eq!(reviewed["effect"], effect);
    code.tally_run(&json!({})).unwrap();
    assert!(code.exists("plugins/sweep/data/stamp.json"));
    code.write("plugins/tally/main.star", &format!("{writing}# remixed\n"));
    assert_eq!(code.tier("tally"), "lower");
}

#[test]
fn a_built_in_plugin_runs_its_shipped_code_and_a_remixed_copy_in_the_lower_tier_with_a_warning() {
    let code = Code::new();
    let call = |capability: &str| code.run(&["--json", "call", &format!("sweep.{capability}")]);
    let stamped = call("stamp");
    assert_eq!(stamped.code, 0, "{}", text(&stamped.stderr));
    assert!(code.exists("plugins/sweep/data/stamp.json"));
    assert!(code.message().contains("\n\nBoard-Plugin: sweep@"));
    code.json(&["plugin", "copy", "--name", "sweep"]).unwrap();
    let remix = SWEEP_SOURCE.replace(
        "def sweep(input):\n",
        "def sweep(input):\n    board.call('sweep.stamp', {})\n",
    );
    code.write("plugins/sweep/main.star", &remix);
    let refused = call("sweep");
    let failure = json(&refused);
    assert_eq!(failure["code"], "sweep::board::refused");
    assert_eq!(failure["fields"]["code"], "board::plugin::write_call");
    let stderr = text(&call("stamp").stderr);
    assert!(stderr.contains("board::plugin::customised"), "{stderr}");
    assert!(stderr.contains("in the lower tier"), "{stderr}");
}
