//! The manifest parses as Board reads it, the committed schemas are what
//! the record structs generate, a reference parses to its object's paths,
//! gh's run becomes an answer or `github::gh::failed`, and a capability the
//! plugin does not offer is refused.

use std::cell::RefCell;
use std::io;
use std::path::Path;

use board_model::canonical_json;
use board_ops::Run;
use board_plugin::child::{Exited, ProcessError};
use serde_json::json;

use super::*;
use objects::{Kind, Object};
use records::{Named, Unnamed};

/// A host that answers a query with `rows` and a process's run with
/// `answer`, recording the run; a test here reaches nothing else of the
/// board.
struct Running {
    ran: RefCell<Vec<(String, Vec<String>)>>,
    answer: fn() -> Result<Exited, ProcessError>,
    rows: Option<Vec<Vec<Value>>>,
}

fn running(answer: fn() -> Result<Exited, ProcessError>) -> Running {
    Running {
        ran: RefCell::new(Vec::new()),
        answer,
        rows: None,
    }
}

impl Host for Running {
    fn query(
        &self,
        _sql: &str,
        _limit: board_ops::Limit,
    ) -> Result<board_ops::QueryReport, board_ops::QueryError> {
        let rows = self.rows.clone().expect("this test reaches no query");
        Ok(board_ops::QueryReport {
            columns: ["logical", "code", "body"].map(str::to_owned).to_vec(),
            rows,
            truncated: false,
            over_budget: false,
            memory: None,
        })
    }

    fn refs(
        &self,
        _paths: &[board_model::LogicalPath],
        _absent: board_ops::Absent,
        _fields: &[String],
    ) -> Result<Vec<Result<board_ops::RefsReport, board_ops::RefsError>>, board_ops::RefsError>
    {
        panic!("github resolves no paths")
    }

    fn get_each(
        &self,
        _paths: &[board_model::LogicalPath],
    ) -> Result<Vec<Result<board_ops::GetReport, board_ops::ReadError>>, board_ops::ReadError> {
        panic!("github reads records through a query")
    }

    fn put(&self, _lines: &[Value]) -> Result<board_ops::PutReport, board_ops::PutError> {
        panic!("this test writes no record")
    }

    fn call(
        &self,
        _target: &board_plugin::Target,
        _input: &Value,
    ) -> Result<board_plugin::CallReport, Box<board_model::Refusal>> {
        panic!("github calls no plugin")
    }

    fn board(
        &self,
        _elsewhere: &board_ops::Elsewhere,
    ) -> Result<Box<dyn Host + '_>, Box<board_model::Refusal>> {
        panic!("github opens no other board")
    }

    fn decide(
        &self,
        _op: &str,
        _path: &board_model::LogicalPath,
        _shown: Option<&board_ops::Shown>,
    ) -> Result<board_ops::DecideReport, Box<board_model::Refusal>> {
        panic!("github asks the owner nothing")
    }

    fn sync(
        &self,
        _: bool,
        _: std::time::Duration,
    ) -> Result<board_ops::Synced, board_ops::SyncError> {
        unreachable!("this host syncs nothing")
    }
    fn mount_update(
        &self,
        _: &board_model::LogicalPath,
        _: std::time::Duration,
    ) -> Result<board_ops::MountUpdateReport, board_ops::MountError> {
        unreachable!("this host updates no mount")
    }
    fn settings(&self) -> &board_ops::Settings {
        panic!("this test reads no settings")
    }

    fn run_hiding(&self, run: &Run<'_>, _hidden: &[&str]) -> Result<Exited, ProcessError> {
        let ran = (run.program.to_owned(), run.arguments.to_vec());
        self.ran.borrow_mut().push(ran);
        assert_eq!(run.deadline.as_secs(), 20);
        (self.answer)()
    }
}

/// Each committed schema file holds, byte for byte, the canonical JSON of
/// the schema its struct generates. `SNAPSHOTS=overwrite` rewrites them.
#[expect(
    clippy::disallowed_methods,
    reason = "the schema files are goldens, selected and written as crumbkit-test's are"
)]
#[test]
fn the_committed_schemas_are_what_their_structs_generate() {
    for (record_type, schema) in Github.schemas() {
        let file = (Path::new(env!("CARGO_MANIFEST_DIR")).join("types"))
            .join(format!("{}.schema.json", record_type.as_str()));
        let generated = canonical_json(&schema);
        if std::env::var("SNAPSHOTS").as_deref() == Ok("overwrite") {
            std::fs::write(&file, generated.as_bytes()).unwrap();
        }
        let committed = std::fs::read(&file).unwrap();
        assert!(
            committed == generated.as_bytes(),
            "{} differs from what its struct generates; run this test with SNAPSHOTS=overwrite:\n{}",
            file.display(),
            String::from_utf8_lossy(generated.as_bytes())
        );
    }
}

/// The `description` of SKILL.md's frontmatter, a single-quoted YAML
/// scalar on one line.
fn skill_description() -> String {
    let skill = include_str!("../../../plugins/github/SKILL.md");
    let line = (skill.lines())
        .find_map(|line| line.strip_prefix("description: "))
        .unwrap();
    let quoted = line.strip_prefix('\'').unwrap().strip_suffix('\'').unwrap();
    quoted.replace("''", "'")
}

#[test]
fn the_manifest_parses_as_a_built_in_one_and_describes_the_plugin_with_the_skills_description() {
    let manifest = Github.manifest();
    assert_eq!(
        (manifest.name.as_str(), manifest.version.as_str()),
        ("github", "0.1.0")
    );
    assert_eq!(manifest.run, Vec::<String>::new());
    let types: Vec<&str> = manifest.types.iter().map(RecordType::as_str).collect();
    assert_eq!(
        types,
        [
            PullRecord::TYPE,
            IssueRecord::TYPE,
            PullRecordV1::TYPE,
            IssueRecordV1::TYPE,
            ReviewRecord::TYPE
        ]
    );
    let names: Vec<&str> = (manifest.capabilities.iter())
        .map(|capability| capability.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "ref",
            "push",
            "pr-create",
            "pr-edit",
            "comment",
            "issue-create",
            "tag",
            "release-create",
            "merge",
            "review",
            "ci",
            "install-hook",
            "pre-push",
            "migrate",
            "covers"
        ]
    );
    let declared: Vec<(Value, Value)> = (super::manifest()["capabilities"].as_array())
        .unwrap()
        .iter()
        .map(|capability| (capability["name"].clone(), capability["env"].clone()))
        .collect();
    let gh = json!(["GH_TOKEN", "GITHUB_TOKEN", "GH_CONFIG_DIR"]);
    let send = json!([
        "GH_TOKEN",
        "GITHUB_TOKEN",
        "GH_CONFIG_DIR",
        "BOARD_RULES_AGENT",
        "ANTHROPIC_API_KEY",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "SSH_AUTH_SOCK"
    ]);
    let mut review = send.clone();
    review
        .as_array_mut()
        .unwrap()
        .extend([json!("BOARD_SESSION"), json!("CLAUDE_CODE_HOST_SESSION_ID")]);
    let pre_push = json!([
        "GH_CONFIG_DIR",
        "BOARD_RULES_AGENT",
        "ANTHROPIC_API_KEY",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "SSH_AUTH_SOCK",
        "BOARD_GITHUB_PUSH_URL",
        "BOARD_GITHUB_PASSED",
        "GIT_SSH_COMMAND",
        "GIT_SSH"
    ]);
    let expected = [
        ("ref", gh.clone()),
        ("push", send.clone()),
        ("pr-create", send.clone()),
        ("pr-edit", send.clone()),
        ("comment", send.clone()),
        ("issue-create", send.clone()),
        ("tag", send.clone()),
        ("release-create", send.clone()),
        ("merge", send.clone()),
        ("review", review),
        ("ci", gh),
        ("install-hook", Value::Null),
        ("pre-push", pre_push),
        ("migrate", Value::Null),
        ("covers", json!(["GIT_SSH_COMMAND", "GIT_SSH"])),
    ]
    .map(|(name, env)| (json!(name), env));
    assert_eq!(declared, expected);
    assert_eq!(super::manifest()["capabilities"][1]["timeout"], 2400);
    assert_eq!(super::manifest()["capabilities"][6]["timeout"], 2400);
    assert_eq!(super::manifest()["capabilities"][7]["timeout"], 3600);
    assert_eq!(super::manifest()["description"], skill_description());
}

#[test]
fn every_input_property_carries_a_sentence_that_says_what_it_means() {
    let manifest = super::manifest();
    for capability in manifest["capabilities"].as_array().unwrap() {
        let input = &capability["inputSchema"];
        assert_eq!(
            input["additionalProperties"], false,
            "{}",
            capability["name"]
        );
        for (name, property) in input["properties"].as_object().into_iter().flatten() {
            let sentence = property["description"].as_str().unwrap_or_default();
            assert!(
                sentence.ends_with('.'),
                "{}.{name}: {sentence}",
                capability["name"]
            );
        }
    }
}

#[test]
fn a_reference_parses_in_lower_case_to_its_paths_and_endpoint() {
    let object = Object::parse("Octo/.Wid_gets-2#12").unwrap();
    assert_eq!(
        (object.owner.as_str(), object.repo.as_str(), object.number),
        ("octo", ".wid_gets-2", 12)
    );
    assert_eq!(object.path(Kind::Pull), "/gh/octo/.wid_gets-2/pulls/12");
    assert_eq!(object.path(Kind::Issue), "/gh/octo/.wid_gets-2/issues/12");
    assert_eq!(object.endpoint(), "repos/octo/.wid_gets-2/issues/12");
    assert_eq!(Object::parse("octo/widgets"), None);
}

fn exited(code: Option<i32>, stdout: &str, stderr: &str) -> Exited {
    Exited {
        code,
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

/// What `gh::api` gives for the run `answer` returns, and how gh was run.
fn asked(
    answer: fn() -> Result<Exited, ProcessError>,
) -> Result<Option<Map<String, Value>>, PluginError> {
    let host = running(answer);
    let answered = gh::api(&host, "repos/octo/widgets/issues/7");
    let ran = host.ran.into_inner();
    let arguments = ["api", "repos/octo/widgets/issues/7"].map(str::to_owned);
    assert_eq!(ran, [("gh".to_owned(), arguments.to_vec())]);
    answered
}

/// The message of the `github::gh::failed` that `gh::api` gives.
fn failed(answer: fn() -> Result<Exited, ProcessError>) -> String {
    let failure = asked(answer).unwrap_err();
    assert_eq!(failure.code, "github::gh::failed");
    assert_eq!(failure.fields["endpoint"], "repos/octo/widgets/issues/7");
    failure.message
}

#[test]
fn gh_api_gives_the_object_gh_prints_and_none_for_githubs_404() {
    let object = asked(|| Ok(exited(Some(0), r#"{"title": "T"}"#, ""))).unwrap();
    assert_eq!(object.unwrap()["title"], "T");
    let missing = asked(|| Ok(exited(Some(1), "{}", "gh: Not Found (HTTP 404)\n"))).unwrap();
    assert_eq!(missing, None);
}

#[test]
fn gh_api_fails_naming_gh_s_error_when_gh_fails_cannot_start_or_prints_no_object() {
    assert_eq!(
        failed(|| Ok(exited(Some(4), "", "gh auth login\n"))),
        "`gh api repos/octo/widgets/issues/7` exited 4: gh auth login; check gh on PATH and \
         `gh auth status`"
    );
    let long = failed(|| Ok(exited(Some(1), "", &"x".repeat(2500))));
    assert!(
        long.contains(&format!("exited 1: {};", "x".repeat(2000))),
        "{long}"
    );
    assert!(!long.contains(&"x".repeat(2001)), "{long}");
    assert!(failed(|| Ok(exited(Some(0), "[1]", ""))).contains("printed no JSON object"));
    assert!(failed(|| Ok(exited(Some(0), "not json", ""))).contains("printed no JSON object"));
    let missing = failed(|| {
        Err(ProcessError::NotStarted {
            source: io::Error::from(io::ErrorKind::NotFound),
        })
    });
    assert!(missing.contains("did not start"), "{missing}");
    let slow = failed(|| Err(ProcessError::Timeout { stderr: Vec::new() }));
    assert!(slow.contains("did not finish: it ran past 20 s"), "{slow}");
    let large = failed(|| {
        Err(ProcessError::TooLarge {
            limit: 16,
            stderr: Vec::new(),
        })
    });
    assert!(
        large.contains("did not finish: it printed more than 16 bytes"),
        "{large}"
    );
    let killed = failed(|| Ok(exited(None, "", "killed\n")));
    assert!(killed.contains("exited on a signal: killed;"), "{killed}");
}

#[test]
fn a_capability_the_plugin_does_not_offer_is_refused_and_ref_is_admitted() {
    let host = running(|| panic!("a held record runs nothing"));
    let other: CapabilityName = "fetch".parse().unwrap();
    let refused = Github.call(&host, &other, json!({})).unwrap_err();
    assert_eq!(refused.code, "github::call::unknown_capability");
    assert_eq!(
        refused.message,
        "github offers no capability fetch; it offers ref, push, pr-create, pr-edit, comment, \
         issue-create, tag, release-create, merge, review, ci, install-hook, pre-push, migrate, \
         covers"
    );
    let held = json!({
        "$type": "github/issue/v2",
        "repository": "/repositories/octo/widgets",
        "number": 7,
    });
    let host = Running {
        rows: Some(vec![vec![
            json!("/gh/octo/widgets/issues/7"),
            Value::Null,
            json!(held.to_string()),
        ]]),
        ..host
    };
    let known: CapabilityName = "ref".parse().unwrap();
    let answer = Github
        .call(&host, &known, json!({"ref": "octo/widgets#7"}))
        .unwrap();
    assert_eq!(
        answer,
        json!({
            "path": "/gh/octo/widgets/issues/7",
            "type": "github/issue/v2",
            "written": false,
            "url": "https://github.com/octo/widgets/issues/7",
            "title": null,
        })
    );
}

/// A pull or issue record of `record_type` as `ref` writes it, with
/// `fields` over it.
fn written(record_type: &str, fields: &Value) -> Value {
    let mut record = if record_type.ends_with("/v1") {
        json!({
            "owner": "octo",
            "repo": "widgets",
            "url": "https://github.com/octo/widgets/pull/7",
        })
    } else {
        json!({"repository": "/repositories/octo/widgets"})
    };
    record["$type"] = json!(record_type);
    record["number"] = json!(7);
    record["title"] = json!("Fix it");
    for (name, value) in fields.as_object().unwrap() {
        if value.is_null() {
            record.as_object_mut().unwrap().remove(name);
        } else {
            record[name] = value.clone();
        }
    }
    record
}

#[test]
fn each_shipped_schema_refuses_a_bad_record_and_admits_its_twin() {
    let pulls_and_issues = (Github.schemas().into_iter())
        .filter(|(record_type, _)| record_type.as_str() != ReviewRecord::TYPE);
    for (record_type, schema) in pulls_and_issues {
        let schema = board_validate::Schema::compile(schema).unwrap();
        let record_type = record_type.as_str();
        schema.validate(&written(record_type, &json!({}))).unwrap();
        schema
            .validate(&written(record_type, &json!({"title": null})))
            .unwrap();
        let mut bad = vec![
            json!({"number": 0}),
            json!({"title": ""}),
            json!({"state": "open"}),
        ];
        if record_type.ends_with("/v1") {
            bad.extend([
                json!({"repo": "Widgets"}),
                json!({"url": null}),
                json!({"url": "http://github.com/octo/widgets/pull/7"}),
            ]);
        } else {
            bad.extend([
                json!({"repository": null}),
                json!({"repository": 7}),
                json!({"url": "https://github.com/octo/widgets/pull/7"}),
                json!({"owner": "octo"}),
            ]);
        }
        for bad in bad {
            let record = written(record_type, &bad);
            assert!(schema.validate(&record).is_err(), "{record_type} {bad}");
        }
    }
}

/// A review record as `review` writes it, with `fields` over it.
fn reviewed(fields: &Value) -> Value {
    let mut record = json!({
        "$type": ReviewRecord::TYPE,
        "pull": "/gh/octo/widgets/pulls/12",
        "review_id": 80,
        "url": "https://github.com/octo/widgets/pull/12#pullrequestreview-80",
        "head": "1111111111111111111111111111111111111111",
        "pull_head": "1111111111111111111111111111111111111111",
        "stale": false,
        "verdict": "comment",
        "body": "Two notes.",
        "comments": [{"path": "src/lever.rs", "start_line": 3, "line": 4, "side": "RIGHT", "body": "Name this."}],
        "crossing": "/crossings/0123",
        "digest": format!("sha256:{}", "0".repeat(64)),
        "by": {"agent": "gh account octo-bot"},
        "sent": "2026-12-03T10:00:00Z",
    });
    for (name, value) in fields.as_object().unwrap() {
        if value.is_null() {
            record.as_object_mut().unwrap().remove(name);
        } else {
            record[name] = value.clone();
        }
    }
    record
}

#[test]
fn the_review_schema_refuses_each_bad_field_and_admits_its_twin() {
    let (_, schema) = (Github.schemas().into_iter())
        .find(|(record_type, _)| record_type.as_str() == ReviewRecord::TYPE)
        .unwrap();
    let schema = board_validate::Schema::compile(schema).unwrap();
    let comment = |fields: &Value| {
        let mut comment = json!({"path": "src/lever.rs", "line": 4, "side": "LEFT", "body": "b"});
        for (name, value) in fields.as_object().unwrap() {
            comment[name] = value.clone();
        }
        json!({"comments": [comment]})
    };
    for (bad, good) in [
        (json!({"review_id": 0}), json!({"review_id": 1})),
        (json!({"head": "abc1234"}), json!({"head": "a".repeat(40)})),
        (
            json!({"pull_head": "A".repeat(40)}),
            json!({"pull_head": "b".repeat(40)}),
        ),
        (
            json!({"verdict": "reject"}),
            json!({"verdict": "request-changes"}),
        ),
        (json!({"body": ""}), json!({"body": null})),
        (
            json!({"url": "github.com/x"}),
            json!({"url": "https://github.com/x"}),
        ),
        (
            json!({"digest": "0".repeat(64)}),
            json!({"digest": format!("sha256:{}", "1".repeat(64))}),
        ),
        (
            json!({"sent": "2026-12-03"}),
            json!({"sent": "2026-12-03T10:00:01Z"}),
        ),
        (json!({"by": {}}), json!({"by": {"agent": "a"}})),
        (json!({"stale": null}), json!({"stale": true})),
        (
            comment(&json!({"path": "../lever.rs"})),
            comment(&json!({"path": "src/.lever.rs"})),
        ),
        (comment(&json!({"line": 0})), comment(&json!({"line": 1}))),
        (
            comment(&json!({"side": "MIDDLE"})),
            comment(&json!({"side": "RIGHT"})),
        ),
        (
            comment(&json!({"body": ""})),
            comment(&json!({"body": "x"})),
        ),
    ] {
        let refused = reviewed(&bad);
        assert!(schema.validate(&refused).is_err(), "{bad}");
        schema.validate(&reviewed(&good)).unwrap();
    }
}

#[test]
fn a_v2_record_names_its_repository_path_and_page_and_a_v1_or_another_host_is_refused() {
    let named = Named::of(&written("github/pull/v2", &json!({}))).unwrap();
    assert_eq!(
        named,
        Named {
            owner: "octo".to_owned(),
            repo: "widgets".to_owned(),
            number: 7,
            pull: true,
        }
    );
    assert_eq!(named.path(), "/gh/octo/widgets/pulls/7");
    assert_eq!(named.url(), "https://github.com/octo/widgets/pull/7");
    let issue = Named::of(&written("github/issue/v2", &json!({}))).unwrap();
    assert_eq!(issue.path(), "/gh/octo/widgets/issues/7");
    assert_eq!(issue.url(), "https://github.com/octo/widgets/issues/7");
    assert_eq!(
        Named::of(&written("github/pull/v1", &json!({}))),
        Err(Unnamed::OldVersion)
    );
    for elsewhere in [
        "/repositories/gitlab.com/example-org/app",
        "/repositories/octo",
        "/elsewhere/octo/widgets",
    ] {
        let record = written("github/pull/v2", &json!({"repository": elsewhere}));
        assert_eq!(
            Named::of(&record),
            Err(Unnamed::NotGithub {
                repository: elsewhere.to_owned()
            })
        );
    }
    let numberless = written("github/issue/v2", &json!({"number": null}));
    assert_eq!(Named::of(&numberless), Err(Unnamed::Unread));
}

#[test]
fn every_v1_type_is_replaced_by_the_v2_of_its_kind() {
    assert_eq!(
        records::REPLACED,
        [
            ("github/pull/v1", "github/pull/v2"),
            ("github/issue/v1", "github/issue/v2")
        ]
    );
    for kind in Kind::ALL {
        assert!(records::REPLACED.contains(&(kind.old_type(), kind.record_type())));
    }
}

/// The code `ref` gives for octo/widgets#7 when the board holds `record`
/// at the issue's path.
fn held_code(record: &Value) -> String {
    let host = Running {
        rows: Some(vec![vec![
            json!("/gh/octo/widgets/issues/7"),
            Value::Null,
            json!(record.to_string()),
        ]]),
        ..running(|| panic!("a held record runs nothing"))
    };
    let known: CapabilityName = "ref".parse().unwrap();
    (Github.call(&host, &known, json!({"ref": "octo/widgets#7"})))
        .map_or_else(|error| error.code, |_| "read".to_owned())
}

#[test]
fn a_held_v1_record_is_an_old_version_one_naming_another_number_is_a_mismatch_and_its_own_is_read()
{
    assert_eq!(
        held_code(&written("github/issue/v1", &json!({}))),
        "github::record::old_version"
    );
    assert_eq!(
        held_code(&written("github/issue/v2", &json!({"number": 8}))),
        "github::record::path_mismatch"
    );
    let other = json!({"repository": "/repositories/octo/gadgets"});
    assert_eq!(
        held_code(&written("github/issue/v2", &other)),
        "github::record::path_mismatch"
    );
    let gitlab = json!({"repository": "/repositories/gitlab.com/octo/widgets"});
    assert_eq!(
        held_code(&written("github/issue/v2", &gitlab)),
        "github::record::not_github"
    );
    assert_eq!(held_code(&written("github/issue/v2", &json!({}))), "read");
}

/// 2026-11-20T12:00:00Z, the time `ci::judge` judges at here.
const NOON: u64 = 1_795_176_000;

/// The RFC 3339 time `seconds` before [`NOON`].
fn before_noon(seconds: u64) -> String {
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(NOON - seconds);
    board_model::utc_seconds(at)
}

/// One check suite of the app `slug` named `name`, queued with `runs`
/// check runs, created and last updated `seconds` before [`NOON`].
fn queued_suite(slug: &str, name: &str, seconds: u64, runs: usize) -> Value {
    json!({
        "status": "queued",
        "conclusion": null,
        "app": {"slug": slug, "name": name},
        "created_at": before_noon(seconds),
        "updated_at": before_noon(seconds),
        "latest_check_runs_count": runs,
    })
}

/// What `ci::judge` gives for one passing check run and `suites` at
/// [`NOON`]: the apps whose suites it left out, or the refusal's code,
/// checks and hint.
fn judged(suites: &[Value]) -> Result<Vec<String>, (String, Value, String)> {
    let runs: Vec<ci::CheckRun> = serde_json::from_value(json!([{
        "name": "test",
        "status": "completed",
        "conclusion": "success",
        "started_at": "2026-11-20T11:40:00Z",
        "completed_at": "2026-11-20T11:45:00Z",
    }]))
    .unwrap();
    let suites: ci::Suites =
        serde_json::from_value(json!({"total_count": suites.len(), "check_suites": suites}))
            .unwrap();
    let combined: ci::Combined =
        serde_json::from_value(json!({"total_count": 0, "statuses": []})).unwrap();
    let now = std::time::UNIX_EPOCH + std::time::Duration::from_secs(NOON);
    ci::judge("/changes/lever", "0123456", &runs, &suites, &combined, now).map_err(|error| {
        (
            error.code,
            json!(error.fields["checks"]),
            error.hint.unwrap(),
        )
    })
}

#[test]
fn a_queued_app_suite_with_no_check_runs_is_ignored_after_ten_minutes_and_pending_before() {
    let old = queued_suite("codecov", "Codecov", 660, 0);
    assert_eq!(judged(&[old]), Ok(vec!["Codecov".to_owned()]));
    let (code, checks, hint) = judged(&[queued_suite("codecov", "Codecov", 540, 0)]).unwrap_err();
    assert_eq!(code, "github::ci::pending");
    assert_eq!(checks, json!(["the check suite of Codecov"]));
    assert!(
        hint.ends_with(
            "; check suites with no check runs (Codecov) are ignored once idle for more than 10 \
             minutes; run this again then"
        ),
        "{hint}"
    );
}

#[test]
fn an_app_suite_idle_for_exactly_ten_minutes_is_pending_and_one_second_more_is_ignored() {
    let (code, _, _) = judged(&[queued_suite("codecov", "Codecov", 600, 0)]).unwrap_err();
    assert_eq!(code, "github::ci::pending");
    let later = queued_suite("codecov", "Codecov", 601, 0);
    assert_eq!(judged(&[later]), Ok(vec!["Codecov".to_owned()]));
}

#[test]
fn an_old_app_suite_re_requested_two_minutes_ago_is_pending_and_one_left_alone_is_ignored() {
    let mut suite = queued_suite("codecov", "Codecov", 1800, 0);
    suite["updated_at"] = json!(before_noon(120));
    let (code, _, _) = judged(std::slice::from_ref(&suite)).unwrap_err();
    assert_eq!(code, "github::ci::pending");
    suite["updated_at"] = json!(before_noon(1800));
    assert!(judged(&[suite]).is_ok());
}

#[test]
fn the_pending_hint_names_every_young_app_suite_in_one_list() {
    let suites = [
        queued_suite("codecov", "Codecov", 60, 0),
        queued_suite("review", "Reviewer", 60, 0),
        queued_suite("lint", "Linter", 60, 0),
    ];
    let (_, _, hint) = judged(&suites).unwrap_err();
    assert!(
        hint.contains(
            "check suites with no check runs (Codecov, Reviewer, Linter) are ignored once idle \
             for more than 10 minutes"
        ),
        "{hint}"
    );
}

#[test]
fn an_old_queued_app_suite_with_a_check_run_is_pending_and_its_twin_with_none_is_ignored() {
    let (code, _, hint) = judged(&[queued_suite("codecov", "Codecov", 660, 1)]).unwrap_err();
    assert_eq!(code, "github::ci::pending");
    assert!(!hint.contains("10 minutes"), "{hint}");
    assert!(judged(&[queued_suite("codecov", "Codecov", 660, 0)]).is_ok());
}

#[test]
fn an_old_queued_github_actions_suite_with_no_check_runs_is_pending_and_another_apps_is_ignored() {
    let actions = queued_suite("github-actions", "GitHub Actions", 660, 0);
    let (code, checks, hint) = judged(&[actions]).unwrap_err();
    assert_eq!(code, "github::ci::pending");
    assert_eq!(checks, json!(["the check suite of GitHub Actions"]));
    assert!(!hint.contains("10 minutes"), "{hint}");
    assert!(judged(&[queued_suite("codecov", "GitHub Actions", 660, 0)]).is_ok());
}

#[test]
fn a_completed_failing_app_suite_with_no_check_runs_fails_and_its_passing_twin_is_admitted() {
    let mut suite = queued_suite("codecov", "Codecov", 660, 0);
    suite["status"] = json!("completed");
    suite["conclusion"] = json!("failure");
    let (code, checks, _) = judged(std::slice::from_ref(&suite)).unwrap_err();
    assert_eq!(code, "github::ci::failed");
    assert_eq!(checks, json!(["the check suite of Codecov"]));
    suite["conclusion"] = json!("success");
    assert_eq!(judged(&[suite]), Ok(vec![]));
}
