//! `list` over a real board: each status a need can have, the provides no
//! need names, the narrowing to one repository, and a record it cannot
//! read.

use serde_json::{Value, json};

use super::host::Real;
use super::need;
use crate::list::list;

const ROOT: &str = "/service-map/repos";

/// A provide of the dispatcher.
fn provide(kind: &str) -> Value {
    json!({"$type": "service-map/provide/v1", "repo": "acme/dispatcher", "kind": kind, "unit": "dispatcher"})
}

/// A host whose board holds four needs of the harness, one built to give
/// each status, the dispatcher's `http` port and `dispatcher` unit, and the
/// harness's `runner` unit.
fn published() -> Real {
    let host = Real::new();
    let harness = format!("{ROOT}/acme/harness");
    let dispatcher = format!("{ROOT}/acme/dispatcher");
    host.write(
        &format!("{harness}/needs/dispatcher-http"),
        &need(&json!({})),
    );
    host.write(
        &format!("{harness}/needs/queue"),
        &need(&json!({"from": "jobs", "variables": []})),
    );
    host.write(
        &format!("{harness}/needs/cache"),
        &need(&json!({"provider": {"repo": "acme/cache"}, "from": "redis"})),
    );
    host.write(
        &format!("{harness}/needs/billing"),
        &need(&json!({"provider": {"contract": "billing"}, "from": "api"})),
    );
    host.write(&format!("{dispatcher}/provides/http"), &provide("port"));
    host.write(
        &format!("{dispatcher}/provides/dispatcher"),
        &provide("unit"),
    );
    host.write(
        &format!("{harness}/provides/runner"),
        &json!({"$type": "service-map/provide/v1", "repo": "acme/harness", "kind": "unit", "unit": "runner"}),
    );
    host
}

/// Each listed need as `name status`.
fn statuses(output: &Value) -> Vec<String> {
    (output["needs"].as_array().unwrap().iter())
        .map(|row| {
            format!(
                "{} {}",
                row["name"].as_str().unwrap(),
                row["status"].as_str().unwrap()
            )
        })
        .collect()
}

#[test]
fn list_gives_each_need_met_unknown_from_unpublished_or_contract() {
    let host = published();
    let output = list(&host, &json!({})).unwrap();
    assert_eq!(
        statuses(&output),
        [
            "billing contract",
            "cache unpublished",
            "dispatcher-http met",
            "queue unknown_from",
        ]
    );
    assert_eq!(
        output["needs"][2],
        json!({
            "path": format!("{ROOT}/acme/harness/needs/dispatcher-http"),
            "consumer": "acme/harness",
            "name": "dispatcher-http",
            "provider": {"repo": "acme/dispatcher"},
            "from": "http",
            "status": "met",
        })
    );
    assert_eq!(
        output["needs"][0]["provider"],
        json!({"contract": "billing"})
    );
    assert!(host.runs.borrow().is_empty());
    assert!(host.puts.borrow().is_empty());
}

#[test]
fn list_names_each_provide_no_need_names_and_leaves_out_one_a_need_names() {
    let output = list(&published(), &json!({})).unwrap();
    assert_eq!(
        output["unclaimed"],
        json!([
            {"path": format!("{ROOT}/acme/dispatcher/provides/dispatcher"), "repo": "acme/dispatcher", "name": "dispatcher", "kind": "unit"},
            {"path": format!("{ROOT}/acme/harness/provides/runner"), "repo": "acme/harness", "name": "runner", "kind": "unit"},
        ])
    );
}

#[test]
fn repo_narrows_the_list_to_the_needs_one_repository_declares_or_is_named_by_and_its_provides() {
    let host = published();
    let provider = list(&host, &json!({"repo": "acme/dispatcher"})).unwrap();
    assert_eq!(
        statuses(&provider),
        ["dispatcher-http met", "queue unknown_from"]
    );
    assert_eq!(provider["unclaimed"].as_array().unwrap().len(), 1);
    let consumer = list(&host, &json!({"repo": "acme/harness"})).unwrap();
    assert_eq!(consumer["needs"].as_array().unwrap().len(), 4);
    assert_eq!(consumer["unclaimed"][0]["name"], "runner");
    let none = list(&host, &json!({"repo": "acme/other"})).unwrap();
    assert_eq!(none, json!({"needs": [], "unclaimed": []}));
}

#[test]
fn a_provider_with_needs_but_no_provides_is_published_so_its_need_is_unknown_from() {
    let host = published();
    host.write(
        &format!("{ROOT}/acme/cache/needs/dispatcher-http"),
        &need(&json!({"consumer": "acme/cache"})),
    );
    let output = list(&host, &json!({"repo": "acme/harness"})).unwrap();
    assert!(
        statuses(&output).contains(&"cache unknown_from".to_owned()),
        "{output}"
    );
    // The twin: a provider with no record at all is unpublished.
    let output = list(&published(), &json!({"repo": "acme/harness"})).unwrap();
    assert!(
        statuses(&output).contains(&"cache unpublished".to_owned()),
        "{output}"
    );
}

#[test]
fn a_listed_needs_provider_has_the_record_providers_schema() {
    let manifest = crate::manifest();
    let list = (manifest["capabilities"].as_array().unwrap().iter())
        .find(|capability| capability["name"] == "list")
        .unwrap();
    let provider = &list["outputSchema"]["$defs"]["ListedNeed"]["properties"]["provider"];
    assert_eq!(provider["$ref"], "#/$defs/Provider", "{provider}");
}

#[test]
fn a_need_record_list_cannot_read_is_left_out_with_a_warning_and_its_twin_is_listed() {
    let host = published();
    host.write(
        &format!("{ROOT}/acme/harness/needs/broken"),
        &json!({"$type": "service-map/need/v1", "consumer": "acme/harness"}),
    );
    let output = list(&host, &json!({})).unwrap();
    assert_eq!(output["needs"].as_array().unwrap().len(), 4);
    let warnings = host.warnings.borrow();
    assert!(
        warnings.len() == 1
            && warnings[0].starts_with("service-map::record::unreadable: ")
            && warnings[0].contains("/needs/broken"),
        "{warnings:?}"
    );
}
