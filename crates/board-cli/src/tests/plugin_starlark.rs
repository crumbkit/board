//! A plugin's starlark code through the binary, beside a built-in plugin
//! `sweep` that ships its code: `board plugin list`, `copy`, `check`,
//! `review` and `run`, the shipped code run through `board call`, each tier
//! refusal beside its admitted twin, and the trailer on each commit a
//! plugin's code causes.

use board_model::{CapabilityName, RecordType};
use board_ops::{BuiltIn, Host, Offered, Plugin, PluginError, Shipped, run_shipped};
use board_plugin::Manifest;
use board_scenario::signer::Signer;

use super::*;

/// Shipped code that counts the plugin records it can read, stamps a
/// record in its own data folder (returning output its schema refuses when
/// asked), relays to `note` and then refuses when
/// asked, and spins until its deadline, which `linger`'s manifest timeout
/// raises.
const SWEEP_SOURCE: &str = "\
def sweep(input):
    return {'count': len(board.records(type = 'board/plugin/v1'))}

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

static SWEEP: Shipped = Shipped {
    plugin: "sweep",
    source: SWEEP_SOURCE,
    summary: "Sweep, as shipped",
    capabilities: &["sweep", "stamp", "relay", "spin", "linger"],
    types: &[],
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
        Manifest::built_in(json!({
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
        if capability.as_str() == "note" {
            let line = json!({
                "path": "/plugins/sweep/data/note",
                "record": {"$type": "board/plugin/v1", "summary": "Noted.", "customises": "sweep"},
            });
            return (host.put(&[line]))
                .map(|_| json!({}))
                .map_err(|error| PluginError::board_refused("sweep", "put", &error.refusal()));
        }
        let manifest = self.manifest();
        let found = (manifest.capabilities.iter()).find(|offered| offered.name == *capability);
        let offered = Offered {
            timeout: found.and_then(|offered| offered.timeout),
            output: found.map(|offered| offered.output.document()),
        };
        run_shipped(host, &SWEEP, (capability.as_str(), &input), offered)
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
fn list_shows_shipped_code_in_the_owner_tier_with_its_blob_and_a_boards_own_plugin_beside_it() {
    let code = Code::new();
    assert_eq!(
        code.listed("sweep"),
        (
            json!("owner"),
            json!(code.board.blob(SWEEP_SOURCE).to_string())
        )
    );
    code.count("count", &[], "def count(input):\n    return {'count': 1}\n");
    assert_eq!(code.tier("count"), "lower");
    let listed = code.json(&["plugin", "list"]).unwrap();
    let names: Vec<&str> = (listed.as_array().unwrap().iter())
        .filter_map(|row| row["name"].as_str())
        .collect();
    assert_eq!(names, ["count", "sweep"]);
    let text = text(&code.run(&["plugin", "list"]).stdout);
    assert!(text.contains("count disabled lower tier"), "{text}");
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
    assert_eq!(
        shipped["functions"],
        json!(["sweep", "stamp", "relay", "spin", "linger"])
    );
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
fn check_and_run_refuse_source_nested_too_deep_before_compiling_it_and_admit_its_shallow_twin() {
    let code = Code::new();
    let brackets = format!(
        "def count(input):\n    return {{'x': {}{}}}\n",
        "[".repeat(100_000),
        "]".repeat(100_000)
    );
    // Lambdas whose parameter lists hold commas, 3,000 deep.
    let lambdas = format!(
        "def count(input):\n    g = {}1\n    return {{}}\n",
        "lambda a, b: ".repeat(3_000)
    );
    for deep in [brackets, lambdas] {
        code.count("count", &[], &deep);
        let checked = code
            .json(&["plugin", "check", "--name", "count"])
            .unwrap_err();
        assert_eq!(checked["code"], "board::plugin::code_deep");
        assert_eq!(checked["fields"]["line"], 2);
        let ran = code.refused(&["plugin", "run", "--name", "count", "--capability", "count"]);
        assert_eq!(ran.0, "board::plugin::code_deep");
    }
    code.write(
        "plugins/count/main.star",
        "def count(input):\n    g = lambda a, b: lambda a, b: 1\n    return {'count': len([[[[1]]]])}\n",
    );
    code.json(&["plugin", "check", "--name", "count"]).unwrap();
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
    assert_eq!(ran["tier"], "lower");
    assert!(
        code.message().ends_with(&format!(
            "\n\nBoard-Plugin: count@{}",
            code.board.blob(source)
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

#[test]
fn either_tier_refuses_an_undeclared_type_and_admits_the_same_write_once_it_is_declared() {
    let code = Code::new();
    let source = "\
def count(input):
    board.put('/notes/a', {'$type': 'board/plugin/v1', 'summary': 'A note.', 'customises': 'sweep'})
    return {'count': 1}
";
    code.count("count", &[], source);
    let refused = code.count_refused(&json!({}));
    assert_eq!(refused.0, "board::plugin::undeclared_write");
    assert!(!code.exists("notes/a.json"));
    code.count("count", &["board/plugin/v1"], source);
    code.count_run(&json!({})).unwrap();
    assert!(code.exists("notes/a.json"));
}

#[test]
fn the_lower_tier_refuses_a_call_that_writes_and_admits_a_read_only_one() {
    let code = Code::new();
    let writing = "\
def count(input):
    board.call('sweep.stamp', {})
    return {'count': 1}
";
    code.count("count", &[], writing);
    let refused = code.count_refused(&json!({}));
    assert_eq!(refused.0, "board::plugin::write_call");
    let reading = "\
def count(input):
    out, err = board.call('sweep.sweep', {})
    return {'count': out['count']}
";
    code.count("count", &[], reading);
    let ran = code.count_run(&json!({})).unwrap();
    assert_eq!(ran["output"], json!({"count": 1}));
}

#[test]
fn reading_effects_is_refused_in_every_tier_and_reading_beside_it_is_admitted() {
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

#[test]
fn run_refuses_a_copy_that_customises_a_built_in_plugin_and_runs_the_boards_own_plugin() {
    let code = Code::new();
    code.json(&["plugin", "copy", "--name", "sweep"]).unwrap();
    let refused = code.refused(&["plugin", "run", "--name", "sweep", "--capability", "sweep"]);
    assert_eq!(refused.0, "board::plugin::run_customised");
    code.count("count", &[], "def count(input):\n    return {'count': 1}\n");
    code.count_run(&json!({})).unwrap();
}

#[test]
fn the_owners_approval_lifts_a_plugin_to_the_owner_tier_until_its_source_changes() {
    let code = Code::new();
    let writing = "\
def count(input):
    board.call('sweep.stamp', {})
    return {'count': 1}
";
    code.count("count", &[], writing);
    assert_eq!(code.tier("count"), "lower");
    let asked = code
        .json(&["plugin", "review", "--name", "count"])
        .unwrap_err();
    assert_eq!(asked["code"], "board::settings::asked");
    let effect = asked["fields"]["effect"].as_str().unwrap().to_owned();
    let answered = code.run(&["answer", &effect, "approve"]);
    assert_eq!(answered.code, 0, "{}", text(&answered.stderr));
    assert_eq!(code.tier("count"), "owner");
    let reviewed = code.json(&["plugin", "review", "--name", "count"]).unwrap();
    assert_eq!(reviewed["effect"], effect);
    code.count_run(&json!({})).unwrap();
    assert!(code.exists("plugins/sweep/data/stamp.json"));
    code.write("plugins/count/main.star", &format!("{writing}# remixed\n"));
    assert_eq!(code.tier("count"), "lower");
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
            code.board.blob(SWEEP_SOURCE)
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
fn two_reviews_of_the_same_content_leave_one_pending_effect_and_an_edit_asks_again() {
    let code = Code::new();
    let source = "def count(input):\n    return {'count': 1}\n";
    code.count("count", &[], source);
    let review = || {
        let asked = code
            .json(&["plugin", "review", "--name", "count"])
            .unwrap_err();
        assert_eq!(asked["code"], "board::settings::asked", "{asked}");
        asked["fields"]["effect"].as_str().unwrap().to_owned()
    };
    let first = review();
    assert_eq!(review(), first);
    let pending = || {
        std::fs::read_dir(code.board.workdir().join("effects/pending"))
            .unwrap()
            .count()
    };
    assert_eq!(pending(), 1);
    code.write("plugins/count/main.star", &format!("{source}# edited\n"));
    assert_ne!(review(), first);
    assert_eq!(pending(), 2);
}
