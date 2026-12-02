//! `publish` over a real board: what it writes from mxv's document, what a
//! later publish removes, which directories it reads, and each refusal
//! beside a twin that differs in one value.

use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

use super::host::{Answer, Real, document};
use super::need;
use crate::publish::publish;

const HARNESS_NEED: &str = "/service-map/repos/acme/harness/needs/dispatcher-http";
const HARNESS_QUEUE: &str = "/service-map/repos/acme/harness/needs/queue";
const HARNESS_UNIT: &str = "/service-map/repos/acme/harness/provides/runner";
const DISPATCHER_PORT: &str = "/service-map/repos/acme/dispatcher/provides/http";
const DISPATCHER_UNIT: &str = "/service-map/repos/acme/dispatcher/provides/dispatcher";

/// The harness's need of the dispatcher's `http` port, as mxv prints it.
fn dispatcher_http() -> Value {
    json!({
        "name": "dispatcher-http", "repo": "github.com/acme/dispatcher", "from": "http",
        "file": "mxv.toml", "line": 9,
        "variables": [{"name": "DISPATCHER_URL", "unit": "runner", "file": "starmap.toml", "required": true}],
    })
}

/// The harness's need of the dispatcher's `jobs` route.
fn queue() -> Value {
    json!({
        "name": "queue", "repo": "github.com/acme/dispatcher", "from": "jobs",
        "file": "mxv.toml", "line": 14, "variables": [],
    })
}

/// Case A's harness row, with `needs`.
fn harness(needs: &[Value]) -> Value {
    json!({
        "dir": "/w/harness", "origin": "github.com/acme/harness", "needs": needs,
        "provides": [{"name": "runner", "kind": "unit", "unit": "runner"}],
        "warnings": [],
    })
}

/// Case A's dispatcher row: a port its unit listens on, and the unit.
fn dispatcher() -> Value {
    json!({
        "dir": "/w/dispatcher", "origin": "github.com/acme/dispatcher", "needs": [],
        "provides": [
            {"name": "http", "kind": "port", "unit": "dispatcher"},
            {"name": "dispatcher", "kind": "unit", "unit": "dispatcher"},
        ],
        "warnings": [],
    })
}

const BOTH: &str = "mxv needs --repo /w/harness --repo /w/dispatcher --json";

fn both() -> Value {
    json!({"repo": ["/w/harness", "/w/dispatcher"]})
}

fn code(result: Result<Value, board_ops::PluginError>) -> String {
    result.unwrap_err().code
}

#[test]
fn publish_writes_each_need_with_its_variables_and_each_provide_at_the_origin_keys_paths() {
    let host = Real::new();
    host.needs(&document(
        &[harness(&[dispatcher_http()]), dispatcher()],
        &[],
    ));
    let output = publish(&host, &both()).unwrap();
    assert_eq!(*host.runs.borrow(), [BOTH]);
    assert_eq!(
        output["repos"],
        json!([
            {"origin": "acme/harness", "dir": "/w/harness", "needs": 1, "provides": 1, "written": 2, "removed": 0},
            {"origin": "acme/dispatcher", "dir": "/w/dispatcher", "needs": 0, "provides": 2, "written": 2, "removed": 0},
        ])
    );
    assert_eq!(output["unread"], json!([]));
    assert_eq!(host.record(HARNESS_NEED).unwrap(), need(&json!({})));
    assert_eq!(
        host.record(DISPATCHER_PORT).unwrap(),
        json!({"$type": "service-map/provide/v1", "repo": "acme/dispatcher", "kind": "port", "unit": "dispatcher"})
    );
    assert_eq!(host.record(DISPATCHER_UNIT).unwrap()["kind"], json!("unit"));
    assert_eq!(
        host.paths(),
        [DISPATCHER_UNIT, DISPATCHER_PORT, HARNESS_NEED, HARNESS_UNIT]
    );
    assert_eq!(host.puts.borrow().len(), 1, "one put for every repository");
    assert_eq!(*host.warnings.borrow(), Vec::<String>::new());
}

#[test]
fn each_written_record_is_one_its_types_schema_admits() {
    let host = Real::new();
    let mut socket = dispatcher();
    socket["provides"].as_array_mut().unwrap().push(json!({
        "name": "db", "kind": "socket", "unit": "dispatcher", "path": "run/db.sock",
        "file": "mxv.toml", "line": 21,
    }));
    host.needs(&document(&[harness(&[dispatcher_http()]), socket], &[]));
    publish(&host, &both()).unwrap();
    let held = host.record("/service-map/repos/acme/dispatcher/provides/db");
    assert_eq!(
        held.unwrap(),
        json!({
            "$type": "service-map/provide/v1", "repo": "acme/dispatcher",
            "kind": "socket", "unit": "dispatcher",
            "socket": {"path": "run/db.sock", "file": "mxv.toml", "line": 21},
        })
    );
    let board = board_ops::Board::open(host.board.workdir(), None).unwrap();
    let scope: board_model::LogicalPath = "/service-map".parse().unwrap();
    let report = board.check(Some(&scope), None).unwrap();
    assert!(!report.degraded(), "{:?}", report.entries);
    // The twin: a provide of a kind mxv never prints is degraded.
    host.write(
        "/service-map/repos/acme/dispatcher/provides/jobs",
        &json!({"$type": "service-map/provide/v1", "repo": "acme/dispatcher", "kind": "queue"}),
    );
    let board = board_ops::Board::open(host.board.workdir(), None).unwrap();
    assert!(board.check(Some(&scope), None).unwrap().degraded());
}

#[test]
fn a_later_publish_removes_the_need_a_repository_dropped_in_the_same_commit_and_keeps_another_repositorys()
 {
    let host = Real::new();
    host.needs(&document(
        &[harness(&[dispatcher_http(), queue()]), dispatcher()],
        &[],
    ));
    publish(&host, &both()).unwrap();
    assert!(host.record(HARNESS_QUEUE).is_some());

    host.needs(&document(&[harness(&[dispatcher_http()])], &[]));
    let output = publish(&host, &json!({"repo": ["/w/harness"]})).unwrap();
    assert_eq!(
        output["repos"],
        json!([{"origin": "acme/harness", "dir": "/w/harness", "needs": 1, "provides": 1, "written": 0, "removed": 1}])
    );
    assert_eq!(host.record(HARNESS_QUEUE), None);
    assert!(host.record(HARNESS_NEED).is_some());
    assert!(
        host.record(DISPATCHER_PORT).is_some(),
        "the dispatcher was not read"
    );
    let puts = host.puts.borrow();
    assert_eq!(puts.len(), 2);
    assert_eq!(
        puts[1],
        [json!({"path": HARNESS_QUEUE, "expect": puts[1][0]["expect"], "remove": true})]
    );
}

#[test]
fn a_publish_that_changes_nothing_writes_nothing_and_one_that_changes_a_need_replaces_it() {
    let host = Real::new();
    host.needs(&document(&[harness(&[dispatcher_http()])], &[]));
    let input = json!({"repo": ["/w/harness"]});
    publish(&host, &input).unwrap();
    let again = publish(&host, &input).unwrap();
    assert_eq!(again["repos"][0]["written"], 0);
    assert_eq!(again["commit"], Value::Null);
    assert_eq!(host.puts.borrow().len(), 1);

    let mut moved = dispatcher_http();
    moved["line"] = json!(10);
    host.needs(&document(&[harness(&[moved])], &[]));
    let replaced = publish(&host, &input).unwrap();
    assert_eq!(replaced["repos"][0]["written"], 1);
    assert_eq!(host.record(HARNESS_NEED).unwrap()["line"], 10);
    let puts = host.puts.borrow();
    assert!(
        puts[1][0]["expect"].as_str().unwrap().len() >= 40,
        "{:?}",
        puts[1]
    );
}

#[test]
fn a_record_of_another_type_under_a_repositorys_directory_is_left_alone() {
    let host = Real::new();
    let note = "/service-map/repos/acme/harness/needs/readme";
    host.write(note, &json!({"$type": "notes/note/v1"}));
    host.needs(&document(&[harness(&[])], &[]));
    publish(&host, &json!({"repo": ["/w/harness"]})).unwrap();
    assert!(host.record(note).is_some());
}

#[test]
fn a_field_mxv_adds_never_reaches_a_record_and_no_record_holds_a_value() {
    let host = Real::new();
    // Built from pieces, so no committed line holds the sentinel.
    let sentinel = ["op:", "//vault/", "fake-item"].concat();
    let mut need = dispatcher_http();
    need["value"] = json!(sentinel);
    need["variables"][0]["secret"] = json!(sentinel);
    let mut row = harness(&[need]);
    row["environment"] = json!({"DISPATCHER_URL": sentinel});
    row["provides"][0]["reference"] = json!(sentinel);
    host.needs(&document(&[row], &[]));
    publish(&host, &json!({"repo": ["/w/harness"]})).unwrap();
    assert_eq!(host.record(HARNESS_NEED).unwrap(), super::need(&json!({})));
    let written = serde_json::to_string(&*host.puts.borrow()).unwrap();
    assert!(!written.contains(&sentinel), "{written}");
    for path in host.paths() {
        let record = host.record(&path).unwrap().to_string();
        assert!(!record.contains(&sentinel), "{path}: {record}");
    }
}

#[test]
fn a_failure_of_one_directory_publishes_the_other_and_passes_the_failure_on() {
    let host = Real::new();
    let failure = json!({
        "key": "/w/plain", "index": 1, "code": "mxv::needs::no_origin",
        "message": "the checkout at /w/plain has no origin key",
    });
    host.needs(&document(&[harness(&[dispatcher_http()])], &[failure]));
    let output = publish(&host, &json!({"repo": ["/w/harness", "/w/plain"]})).unwrap();
    assert_eq!(output["repos"][0]["origin"], "acme/harness");
    assert_eq!(
        output["unread"],
        json!([{"dir": "/w/plain", "code": "mxv::needs::no_origin", "message": "the checkout at /w/plain has no origin key"}])
    );
    assert!(host.record(HARNESS_NEED).is_some());
    let warnings = host.warnings.borrow();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].starts_with("service-map::mxv::unread: ")
            && warnings[0].contains("/w/plain")
            && warnings[0].contains("mxv::needs::no_origin"),
        "{warnings:?}"
    );
}

#[test]
fn each_warning_mxv_gives_a_row_is_a_warning_of_publish_with_mxvs_code() {
    let host = Real::new();
    let mut row = harness(&[dispatcher_http()]);
    row["warnings"] = json!([{
        "code": "mxv::needs::service_keys", "file": "mxv.toml", "line": 30,
        "message": "[needs.cache] names a service key; name a repo or a contract",
    }]);
    host.needs(&document(&[row], &[]));
    publish(&host, &json!({"repo": ["/w/harness"]})).unwrap();
    let warnings = host.warnings.borrow();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].starts_with("service-map::mxv::warned: ")
            && warnings[0].contains("mxv::needs::service_keys")
            && warnings[0].contains("mxv.toml:30")
            && warnings[0].contains("acme/harness"),
        "{warnings:?}"
    );
}

#[test]
fn two_provides_of_one_name_keep_the_first_with_a_warning() {
    let host = Real::new();
    let mut row = dispatcher();
    row["provides"] = json!([
        {"name": "http", "kind": "port", "unit": "dispatcher"},
        {"name": "http", "kind": "route", "unit": "dispatcher"},
    ]);
    host.needs(&document(&[row], &[]));
    let output = publish(&host, &json!({"repo": ["/w/dispatcher"]})).unwrap();
    assert_eq!(output["repos"][0]["provides"], 1);
    assert_eq!(host.record(DISPATCHER_PORT).unwrap()["kind"], "port");
    let warnings = host.warnings.borrow();
    assert!(
        warnings.len() == 1 && warnings[0].starts_with("service-map::provides::duplicate: "),
        "{warnings:?}"
    );
}

#[test]
fn mxv_missing_refuses_with_its_code_and_writes_nothing_and_its_twin_publishes() {
    let host = Real::new();
    host.mxv(Answer::Missing);
    let refused = publish(&host, &json!({"repo": ["/w/harness"]})).unwrap_err();
    assert_eq!(refused.code, "service-map::mxv::missing");
    assert!(refused.hint.unwrap().contains("0.10.0"));
    assert!(host.puts.borrow().is_empty());
    host.needs(&document(&[harness(&[])], &[]));
    publish(&host, &json!({"repo": ["/w/harness"]})).unwrap();
}

#[test]
fn an_mxv_without_needs_refuses_as_too_old_and_its_twin_publishes() {
    let host = Real::new();
    let old = json!({
        "schema": "mxv/failure/v1", "code": "mxv::cli::usage",
        "message": "unrecognized subcommand 'needs'", "fields": {"subcommand": "needs"},
        "recovery": {"kind": "run", "call": "mxv -h"},
    });
    host.mxv(Answer::printing(2, &old.to_string()));
    let refused = publish(&host, &json!({"repo": ["/w/harness"]})).unwrap_err();
    assert_eq!(refused.code, "service-map::mxv::too_old");
    assert_eq!(refused.fields["release"], "0.10.0");
    assert!(host.puts.borrow().is_empty());
    host.needs(&document(&[harness(&[])], &[]));
    publish(&host, &json!({"repo": ["/w/harness"]})).unwrap();
}

#[test]
fn another_mxv_refusal_and_a_timeout_refuse_as_failed() {
    let host = Real::new();
    let other = json!({"schema": "mxv/failure/v1", "code": "mxv::cli::usage", "message": "--repo needs a value"});
    host.mxv(Answer::printing(2, &other.to_string()));
    let refused = publish(&host, &json!({"repo": ["/w/harness"]})).unwrap_err();
    assert_eq!(refused.code, "service-map::mxv::failed");
    assert_eq!(refused.fields["mxv_code"], "mxv::cli::usage");
    host.mxv(Answer::Timeout);
    assert_eq!(
        code(publish(&host, &json!({"repo": ["/w/harness"]}))),
        "service-map::mxv::failed"
    );
}

#[test]
fn a_document_of_another_schema_or_no_json_refuses_as_unexpected_and_writes_nothing() {
    let host = Real::new();
    let listing = json!({"schema": "mxv/list/v1", "data": [], "total": 0, "truncated": false});
    host.mxv(Answer::printing(0, &listing.to_string()));
    let refused = publish(&host, &json!({"repo": ["/w/harness"]})).unwrap_err();
    assert_eq!(refused.code, "service-map::mxv::unexpected");
    assert_eq!(refused.fields["schema"], "mxv/list/v1");
    host.mxv(Answer::printing(0, "harness: 1 need\n"));
    assert_eq!(
        code(publish(&host, &json!({"repo": ["/w/harness"]}))),
        "service-map::mxv::unexpected"
    );
    let mut broken = harness(&[]);
    broken.as_object_mut().unwrap().remove("origin");
    host.needs(&document(&[broken], &[]));
    assert_eq!(
        code(publish(&host, &json!({"repo": ["/w/harness"]}))),
        "service-map::mxv::unexpected"
    );
    assert!(host.puts.borrow().is_empty());
}

#[test]
fn with_no_directory_named_publish_reads_the_callers_and_with_no_caller_it_is_refused() {
    let refused = publish(&Real::new(), &json!({})).unwrap_err();
    assert_eq!(refused.code, "service-map::publish::no_directory");
    let host = Real::new().caller("/w/harness".into());
    host.needs(&document(&[harness(&[])], &[]));
    publish(&host, &json!({})).unwrap();
    assert_eq!(*host.runs.borrow(), ["mxv needs --repo /w/harness --json"]);
}

#[test]
fn a_relative_directory_is_read_from_the_callers_and_with_no_caller_it_is_refused() {
    let refused = publish(&Real::new(), &json!({"repo": ["harness"]})).unwrap_err();
    assert_eq!(refused.code, "service-map::publish::no_directory");
    let host = Real::new().caller("/w".into());
    host.needs(&document(&[harness(&[])], &[]));
    publish(&host, &json!({"repo": ["harness", "/w/dispatcher"]})).unwrap();
    assert_eq!(*host.runs.borrow(), [BOTH]);
}

/// A host whose board mounts `lib` at `/repos/lib` from a repository on
/// this machine, and `gone` at `/repos/gone` from one that is not.
fn mounting() -> (Real, Scenario) {
    let host = Real::new();
    let library = Scenario::new();
    let commit = library.commit(&[("mxv.toml", "")]);
    library.write("mxv.toml", Item::File(""));
    let mount = |repo: &str| json!({"$type": "board/mount/v1", "repo": repo, "follow": "main", "commit": commit.to_string()});
    host.write("/repos/lib", &mount(&library.path()));
    host.write(
        "/repos/gone",
        &mount(&format!("{}/nowhere", library.path())),
    );
    (host, library)
}

#[test]
fn mounted_reads_the_checkout_of_each_mount_and_skips_one_missing_here_with_a_warning() {
    let (host, library) = mounting();
    let checkout = library
        .workdir()
        .canonicalize()
        .unwrap()
        .display()
        .to_string();
    let mut lib = harness(&[]);
    lib["dir"] = json!(checkout);
    host.needs(&document(&[lib], &[]));
    let output = publish(&host, &json!({"mounted": true})).unwrap();
    assert_eq!(
        *host.runs.borrow(),
        [format!("mxv needs --repo {checkout} --json")]
    );
    assert_eq!(output["repos"][0]["dir"], checkout);
    let warnings = host.warnings.borrow();
    assert!(
        warnings
            .iter()
            .any(|line| line.starts_with("service-map::mount::no_checkout: ")
                && line.contains("/repos/gone")),
        "{warnings:?}"
    );
}

#[test]
fn a_github_origin_key_is_stored_as_owner_and_name_and_list_by_owner_and_name_finds_it() {
    let host = Real::new();
    host.needs(&document(
        &[harness(&[dispatcher_http()]), dispatcher()],
        &[],
    ));
    publish(&host, &both()).unwrap();
    let held = host.record(HARNESS_NEED).unwrap();
    assert_eq!(
        (&held["consumer"], &held["provider"]),
        (&json!("acme/harness"), &json!({"repo": "acme/dispatcher"}))
    );
    assert_eq!(
        host.record(DISPATCHER_PORT).unwrap()["repo"],
        "acme/dispatcher"
    );
    for asked in ["acme/dispatcher", "github.com/acme/dispatcher"] {
        let listed = crate::list::list(&host, &json!({"repo": asked})).unwrap();
        assert_eq!(listed["needs"][0]["path"], HARNESS_NEED, "{asked}");
        assert_eq!(listed["needs"][0]["status"], "met", "{asked}");
    }
}

#[test]
fn an_origin_key_on_another_host_keeps_its_host_in_the_path() {
    let host = Real::new();
    let mut row = harness(&[]);
    row["origin"] = json!("gitlab.com/acme/harness");
    host.needs(&document(&[row], &[]));
    let output = publish(&host, &json!({"repo": ["/w/harness"]})).unwrap();
    assert_eq!(output["repos"][0]["origin"], "gitlab.com/acme/harness");
    let unit = "/service-map/repos/gitlab.com/acme/harness/provides/runner";
    assert_eq!(
        host.record(unit).unwrap()["repo"],
        "gitlab.com/acme/harness"
    );
}

#[test]
fn an_origin_key_with_no_repository_identity_is_skipped_with_a_warning_and_its_twin_publishes() {
    let host = Real::new();
    let mut local = harness(&[]);
    local["origin"] = json!("/srv/git/harness");
    host.needs(&document(&[local, dispatcher()], &[]));
    let output = publish(&host, &both()).unwrap();
    assert_eq!(output["repos"].as_array().unwrap().len(), 1);
    assert_eq!(output["repos"][0]["origin"], "acme/dispatcher");
    assert_eq!(host.paths(), [DISPATCHER_UNIT, DISPATCHER_PORT]);
    let warnings = host.warnings.borrow();
    assert!(
        warnings.len() == 1
            && warnings[0].starts_with("service-map::repo::bad_origin: ")
            && warnings[0].contains("/srv/git/harness"),
        "{warnings:?}"
    );
}

#[test]
fn a_need_whose_provider_has_no_repository_identity_is_left_out_with_a_warning_and_its_twin_is_kept()
 {
    let host = Real::new();
    let mut local = queue();
    local["repo"] = json!("/srv/git/dispatcher");
    host.needs(&document(&[harness(&[dispatcher_http(), local])], &[]));
    let output = publish(&host, &json!({"repo": ["/w/harness"]})).unwrap();
    assert_eq!(output["repos"][0]["needs"], 1);
    assert!(host.record(HARNESS_NEED).is_some());
    assert_eq!(host.record(HARNESS_QUEUE), None);
    let warnings = host.warnings.borrow();
    assert!(
        warnings.len() == 1
            && warnings[0].starts_with("service-map::repo::bad_origin: ")
            && warnings[0].contains("/srv/git/dispatcher"),
        "{warnings:?}"
    );
}

#[test]
fn a_failure_that_names_no_directory_is_reported_as_a_failure_of_the_run_and_its_twin_names_its_directory()
 {
    let host = Real::new();
    let keyless = json!({"code": "mxv::needs::internal", "message": "mxv stopped"});
    let keyed = json!({"key": "/w/plain", "code": "mxv::needs::no_origin", "message": "no origin"});
    host.needs(&document(&[harness(&[])], &[keyless, keyed]));
    let output = publish(&host, &json!({"repo": ["/w/harness", "/w/plain"]})).unwrap();
    assert_eq!(
        output["unread"],
        json!([
            {"dir": null, "code": "mxv::needs::internal", "message": "mxv stopped"},
            {"dir": "/w/plain", "code": "mxv::needs::no_origin", "message": "no origin"},
        ])
    );
    let warnings = host.warnings.borrow();
    assert!(
        warnings[0].starts_with("service-map::mxv::unread: ")
            && warnings[0].contains("names no directory")
            && !warnings[0].contains("read  ("),
        "{warnings:?}"
    );
    assert!(
        warnings[1].contains("could not read /w/plain"),
        "{warnings:?}"
    );
}

#[test]
fn mounted_with_no_mount_runs_no_mxv_and_writes_nothing() {
    let host = Real::new();
    let output = publish(&host, &json!({"mounted": true})).unwrap();
    assert_eq!(output, json!({"repos": [], "unread": [], "commit": null}));
    assert!(host.runs.borrow().is_empty());
}
