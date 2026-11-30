//! The service-map plugin through the binary: `publish` and `list` with a
//! stub `mxv` first on the PATH the plugin's processes see. The real mxv is
//! never on that PATH.

use super::*;

const NEED: &str = "/service-map/repos/github.com/acme/harness/needs/dispatcher-http";
const PORT: &str = "/service-map/repos/github.com/acme/dispatcher/provides/http";
const UNIT: &str = "/service-map/repos/github.com/acme/dispatcher/provides/dispatcher";

/// mxv 0.9.0's refusal of `mxv needs`.
const OLD: &str = r#"{"schema":"mxv/failure/v1","code":"mxv::cli::usage","message":"unrecognized subcommand 'needs'","fields":{"subcommand":"needs"},"recovery":{"kind":"run","call":"mxv -h"}}"#;

/// Case A as `mxv needs --json` prints it: the harness needs the
/// dispatcher's `http` port, which the dispatcher's unit listens on.
fn case_a() -> String {
    json!({
        "schema": "mxv/needs/v1",
        "data": [
            {
                "dir": "/w/harness", "origin": "github.com/acme/harness",
                "needs": [{
                    "name": "dispatcher-http", "repo": "github.com/acme/dispatcher",
                    "from": "http", "file": "mxv.toml", "line": 9,
                    "variables": [{"name": "DISPATCHER_URL", "unit": "runner", "file": "starmap.toml", "required": true}],
                }],
                "provides": [], "warnings": [],
            },
            {
                "dir": "/w/dispatcher", "origin": "github.com/acme/dispatcher", "needs": [],
                "provides": [
                    {"name": "http", "kind": "port", "unit": "dispatcher"},
                    {"name": "dispatcher", "kind": "unit", "unit": "dispatcher"},
                ],
                "warnings": [],
            },
        ],
        "failures": [],
    })
    .to_string()
}

/// A board that enables service-map, with a directory first on its
/// plugins' `PATH` that holds a stub `mxv` once a test writes one.
struct Map {
    board: Fixture,
    bin: Scenario,
}

fn board() -> Map {
    let mut board = Fixture::enabling(&["service-map"]);
    let bin = Scenario::new();
    board.path = format!("{}:{PATH}", bin.workdir().display());
    Map { board, bin }
}

impl Map {
    /// Puts a stub `mxv` on the plugin's `PATH` that logs its arguments,
    /// prints `stdout` and exits with `code`.
    fn mxv(&self, stdout: &str, code: u8) {
        let log = self.bin.workdir().join("mxv.log");
        let stub = format!(
            "#!/bin/sh\necho \"$@\" >> \"{}\"\ncat <<'EOF'\n{stdout}\nEOF\nexit {code}\n",
            log.display()
        );
        self.bin.write("mxv", Item::Executable(&stub));
    }

    /// Each argument line the stub `mxv` was run with.
    fn mxv_calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.bin.workdir().join("mxv.log"))
            .map_or_default(|log| log.lines().map(str::to_owned).collect())
    }

    /// The exit code and document of `board --json <arguments>`.
    fn run(&self, arguments: &[&str]) -> (u8, Value) {
        let arguments: Vec<&str> = std::iter::once("--json")
            .chain(arguments.iter().copied())
            .collect();
        let output = self.board.run(&arguments);
        (output.code, json(&output))
    }
}

const PUBLISH: [&str; 6] = [
    "service-map",
    "publish",
    "--repo",
    "/w/harness",
    "--repo",
    "/w/dispatcher",
];

#[test]
fn publish_writes_records_board_check_admits_and_list_shows_the_need_met() {
    let map = board();
    map.mxv(&case_a(), 0);
    let (code, published) = map.run(&PUBLISH);
    assert_eq!(code, 0, "{published}");
    assert_eq!(
        map.mxv_calls(),
        ["needs --repo /w/harness --repo /w/dispatcher --json"]
    );
    assert_eq!(
        published["data"]["output"]["repos"][1],
        json!({"origin": "github.com/acme/dispatcher", "dir": "/w/dispatcher", "needs": 0, "provides": 2, "written": 2, "removed": 0})
    );
    assert_eq!(
        map.board.checked("/service-map/"),
        codes(&[(UNIT, None), (PORT, None), (NEED, None)])
    );
    let need: Value =
        serde_json::from_str(&map.board.read(&format!("{}.json", &NEED[1..]))).unwrap();
    assert_eq!(need["variables"][0]["required"], true);

    let (code, listed) = map.run(&["service-map", "list"]);
    assert_eq!(code, 0, "{listed}");
    let output = &listed["data"]["output"];
    assert_eq!(output["needs"][0]["status"], "met", "{output}");
    assert_eq!(output["unclaimed"][0]["path"], UNIT, "{output}");
    assert_eq!(map.mxv_calls().len(), 1, "list runs no mxv");
}

#[test]
fn an_mxv_without_needs_is_refused_as_too_old_and_writes_nothing_and_a_current_one_publishes() {
    let map = board();
    map.mxv(OLD, 2);
    let (code, refused) = map.run(&PUBLISH);
    assert_eq!(
        (code, &refused["code"]),
        (1, &json!("service-map::mxv::too_old")),
        "{refused}"
    );
    assert_eq!(map.board.checked("/service-map/"), codes(&[]));
    map.mxv(&case_a(), 0);
    let (code, published) = map.run(&PUBLISH);
    assert_eq!(code, 0, "{published}");
}

#[test]
fn with_no_mxv_on_path_publish_is_refused_as_missing_and_list_still_answers() {
    let map = board();
    let (code, refused) = map.run(&PUBLISH);
    assert_eq!(
        (code, &refused["code"]),
        (1, &json!("service-map::mxv::missing")),
        "{refused}"
    );
    let (code, listed) = map.run(&["call", "service-map.list"]);
    assert_eq!(code, 0, "{listed}");
    assert_eq!(
        listed["data"]["output"],
        json!({"needs": [], "unclaimed": []})
    );
}
