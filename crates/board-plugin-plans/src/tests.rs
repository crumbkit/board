//! The manifest parses as Board reads it, each schema file is what its
//! struct generates, and a capability the plugin does not offer is refused.

use std::path::Path;

use board_model::canonical_json;
use board_ops::{Limit, QueryError, QueryReport, Settings};
use board_plugin::shape::{Url, schema_of};
use schemars::generate::SchemaSettings;
use serde_json::json;

use super::*;

/// A host that answers every query with no rows.
struct Empty(Settings);

impl Host for Empty {
    fn query(&self, _sql: &str, _limit: Limit) -> Result<QueryReport, QueryError> {
        Ok(QueryReport {
            columns: vec!["logical".into(), "code".into(), "body".into()],
            rows: Vec::new(),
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
        panic!("this plugin resolves no paths")
    }

    fn get_each(
        &self,
        _paths: &[board_model::LogicalPath],
    ) -> Result<Vec<Result<board_ops::GetReport, board_ops::ReadError>>, board_ops::ReadError> {
        panic!("this plugin reads no files")
    }

    fn put(
        &self,
        _lines: &[serde_json::Value],
    ) -> Result<board_ops::PutReport, board_ops::PutError> {
        panic!("this plugin writes no records")
    }

    fn call(
        &self,
        _target: &board_plugin::Target,
        _input: &serde_json::Value,
    ) -> Result<board_plugin::CallReport, Box<board_model::Refusal>> {
        panic!("this plugin calls no plugin")
    }

    fn board(
        &self,
        _elsewhere: &board_ops::Elsewhere,
    ) -> Result<Box<dyn Host + '_>, Box<board_model::Refusal>> {
        panic!("this plugin opens no other board")
    }

    fn decide(
        &self,
        _op: &str,
        _path: &board_model::LogicalPath,
        _shown: Option<&board_ops::Shown>,
    ) -> Result<board_ops::DecideReport, Box<board_model::Refusal>> {
        panic!("this plugin asks the owner nothing")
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
    fn settings(&self) -> &Settings {
        &self.0
    }
}

fn empty() -> Empty {
    Empty(Settings {
        now: std::time::SystemTime::UNIX_EPOCH,
        day_start: None,
        utc_offset: 0,
        caller: None,
        environment: board_ops::Variables::default(),
        cache_home: None,
    })
}

/// The `description` of SKILL.md's frontmatter, a single-quoted YAML
/// scalar on one line.
fn skill_description() -> String {
    let skill = include_str!("../../../plugins/plans/SKILL.md");
    let line = (skill.lines())
        .find_map(|line| line.strip_prefix("description: "))
        .unwrap();
    let quoted = line.strip_prefix('\'').unwrap().strip_suffix('\'').unwrap();
    quoted.replace("''", "'")
}

/// The text of SKILL.md's section `heading`, up to the next `## `
/// heading, with each run of whitespace made one space.
fn skill_section(heading: &str) -> String {
    let skill = include_str!("../../../plugins/plans/SKILL.md");
    let (_, rest) = (skill.split_once(&format!("\n## {heading}\n")))
        .unwrap_or_else(|| panic!("plugins/plans/SKILL.md has no `## {heading}` section"));
    let section = rest.split("\n## ").next().unwrap();
    section.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn the_skill_says_a_project_with_no_mounted_repository_keeps_its_plan_in_its_project_records_body()
{
    let section = skill_section("A project's plan");
    for words in [
        "A project with no mounted repository keeps its plan in the Markdown body of its project record",
        "projects new --name <project> --title '<project title>' --brief",
        "board -C <board> get /projects/<project>.md > plan.md",
        "board -C <board> put /projects/<project>.md --expect <blob> < plan.md",
        "board -C <board> --json get /projects/<project>.md | jq -r '.data[0].blob'",
    ] {
        assert!(section.contains(words), "{words:?} not in {section:?}");
    }
}

#[test]
fn the_manifest_parses_as_a_built_in_one_and_describes_the_plugin_with_the_skills_description() {
    let manifest = Plans.manifest();
    assert_eq!(
        (manifest.name.as_str(), manifest.version.as_str()),
        ("plans", "0.1.0")
    );
    assert_eq!(manifest.run, Vec::<String>::new());
    let types: Vec<&str> = manifest.types.iter().map(RecordType::as_str).collect();
    assert_eq!(
        types,
        [
            "plans/question/v1",
            "plans/answer/v1",
            "plans/decision/v1",
            "plans/question/v2",
            "plans/answer/v2"
        ]
    );
    let names: Vec<&str> = (manifest.capabilities.iter())
        .map(|capability| capability.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "open", "answer", "withdraw", "migrate", "waiting", "sweep", "ask", "stale", "decide"
        ]
    );
    assert_eq!(manifest.description, skill_description());
}

#[test]
fn every_input_property_carries_a_sentence_that_says_what_it_means() {
    let input = schema_of::<open::Input>(SchemaSettings::draft2020_12());
    let properties = input["properties"].as_object().unwrap();
    let names: Vec<&str> = properties.keys().map(String::as_str).collect();
    assert_eq!(names, ["limit", "path"]);
    for (name, property) in properties {
        let description = property["description"].as_str().unwrap();
        assert!(description.ends_with('.'), "{name}: {description}");
    }
    assert_eq!(input["additionalProperties"], false);
    assert_eq!(input["required"], Value::Null);
    let limit = &input["properties"]["limit"];
    assert_eq!(
        (
            &limit["type"],
            &limit["minimum"],
            &limit["maximum"],
            &limit["default"]
        ),
        (&json!("integer"), &json!(1), &json!(10_000), &json!(100))
    );
    assert_eq!(
        limit.get("format"),
        None,
        "a Rust integer's format is left out"
    );
    let path = &input["properties"]["path"];
    assert_eq!(
        (&path["format"], &path["pattern"], &path["default"]),
        (&json!("board-path"), &json!("^/"), &json!("/"))
    );
}

#[test]
fn the_output_schema_admits_an_answer_and_refuses_one_without_its_total() {
    let manifest = Plans.manifest();
    let output = &manifest.capabilities[0].output;
    let answer = json!({
        "questions": [{
            "path": "/projects/a/questions/q",
            "question": "Which way?",
            "asked": "2026-10-01T09:00:00Z",
            "session": "local_0a1b",
            "also_asked": [],
            "options": [{"id": "a", "text": "A"}],
            "recommendation": null,
            "why": null,
            "blocks": "/changes/release",
            "blocked_work": "the release",
            "note": null,
            "mount": null,
            "context_path": null,
            "project": "/projects/a",
            "critical": true,
        }],
        "total": 1,
        "truncated": false,
        "unreadable": 0,
    });
    assert!(output.validate(&answer).is_ok());
    let mut partial = answer;
    partial.as_object_mut().unwrap().remove("total");
    assert!(output.validate(&partial).is_err());
}

#[test]
fn answers_input_names_the_question_and_option_and_admits_no_null() {
    let input = schema_of::<answer::Input>(SchemaSettings::draft2020_12());
    let properties = input["properties"].as_object().unwrap();
    let names: Vec<&str> = properties.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "agent",
            "option",
            "path",
            "person",
            "program",
            "session",
            "words",
            "written_by"
        ]
    );
    for (name, property) in properties {
        let description = property["description"].as_str().unwrap();
        assert!(description.ends_with('.'), "{name}: {description}");
        assert_eq!(property["type"], "string", "{name} is a string, never null");
    }
    assert_eq!(input["additionalProperties"], false);
    assert_eq!(input["required"], json!(["path", "option"]));
    assert_eq!(
        input["properties"]["written_by"]["pattern"],
        "^[a-z0-9-]+/[a-z0-9-]+$"
    );
}

#[test]
fn withdraws_input_names_the_question_and_reason_and_needs_both() {
    let input = schema_of::<withdraw::Input>(SchemaSettings::draft2020_12());
    let properties = input["properties"].as_object().unwrap();
    let names: Vec<&str> = properties.keys().map(String::as_str).collect();
    assert_eq!(names, ["path", "reason"]);
    for (name, property) in properties {
        let description = property["description"].as_str().unwrap();
        assert!(description.ends_with('.'), "{name}: {description}");
    }
    assert_eq!(input["additionalProperties"], false);
    assert_eq!(input["required"], json!(["path", "reason"]));
    assert_eq!(input["properties"]["reason"]["minLength"], 1);
}

/// Every capability states all four effect hints; withdraw overwrites a
/// question's status, so it is destructive, and a repeat writes nothing.
#[test]
fn each_capability_states_every_effect_hint_and_withdraw_is_destructive_and_idempotent() {
    let manifest = manifest();
    for capability in manifest["capabilities"].as_array().unwrap() {
        let hints = capability["annotations"].as_object().unwrap();
        let names: Vec<&str> = hints.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            [
                "destructiveHint",
                "idempotentHint",
                "openWorldHint",
                "readOnlyHint"
            ],
            "{}",
            capability["name"]
        );
    }
    let withdraw = &manifest["capabilities"][2];
    assert_eq!(
        (
            &withdraw["name"],
            &withdraw["annotations"]["destructiveHint"],
            &withdraw["annotations"]["idempotentHint"],
            &withdraw["annotations"]["readOnlyHint"],
        ),
        (
            &json!("withdraw"),
            &json!(true),
            &json!(true),
            &json!(false)
        )
    );
}

/// decide adds a record on every call, so it is neither destructive nor
/// idempotent, and the description says agents record decisions with it.
#[test]
fn decide_adds_a_decision_on_each_call_and_the_description_names_it() {
    let manifest = manifest();
    let decide = (manifest["capabilities"].as_array().unwrap().iter())
        .find(|capability| capability["name"] == "decide")
        .unwrap();
    assert_eq!(
        (
            &decide["annotations"]["readOnlyHint"],
            &decide["annotations"]["destructiveHint"],
            &decide["annotations"]["idempotentHint"],
        ),
        (&json!(false), &json!(false), &json!(false))
    );
    let input = &decide["inputSchema"];
    assert_eq!(input["required"], json!(["project", "decision", "why"]));
    let properties = input["properties"].as_object().unwrap();
    for (name, property) in properties {
        let description = property["description"].as_str().unwrap();
        assert!(description.ends_with('.'), "{name}: {description}");
    }
    let description = manifest["description"].as_str().unwrap();
    assert!(
        description.contains("decisions, each question for the owner, and the owner's answers"),
        "{description}"
    );
    assert!(!description.contains("put --new"), "{description}");
    let skill = include_str!("../../../plugins/plans/SKILL.md");
    assert!(skill.contains("board -C <board> plans decide --project"));
}

/// A question's status is open or withdrawn; answered is refused with the
/// exact code, and the same record open is admitted.
#[test]
fn a_question_stored_as_answered_is_refused_and_its_open_twin_is_admitted() {
    let schema = board_validate::Schema::compile(Plans.schemas()[0].1.clone()).unwrap();
    let question = |status: &str| {
        json!({
            "$type": "plans/question/v1",
            "question": "Which way?",
            "by": {"session": "local_0a1b"},
            "asked": "2026-10-01T09:00:00Z",
            "status": status,
        })
    };
    let refused = schema.validate(&question("answered")).unwrap_err();
    assert_eq!(refused.code(), board_model::Code::RecordInvalid);
    assert!(schema.validate(&question("open")).is_ok());
    let mut withdrawn = question("withdrawn");
    withdrawn["withdrawn_reason"] = json!("Stale.");
    assert!(schema.validate(&withdrawn).is_ok());
    withdrawn["withdrawn_reason"] = json!("");
    let refused = schema.validate(&withdrawn).unwrap_err();
    assert_eq!(refused.code(), board_model::Code::RecordInvalid);
}

#[test]
fn the_answer_output_schema_admits_an_answer_and_refuses_one_without_its_time() {
    let manifest = Plans.manifest();
    let output = &manifest.capabilities[1].output;
    let answer = json!({
        "answer": "/projects/a/answers/q",
        "question": "/projects/a/questions/q",
        "choice": "a",
        "words": "A",
        "answered": "2026-11-04T22:50:00Z",
    });
    assert!(output.validate(&answer).is_ok());
    let mut partial = answer;
    partial.as_object_mut().unwrap().remove("answered");
    assert!(output.validate(&partial).is_err());
}

/// Each committed schema file holds, byte for byte, the canonical JSON of
/// the schema its struct generates. `SNAPSHOTS=overwrite` rewrites the files.
#[expect(
    clippy::disallowed_methods,
    reason = "the schema files are goldens, selected and written as crumbkit-test's are"
)]
#[test]
fn each_committed_schema_file_is_what_its_record_struct_generates() {
    let shipped = Plans.schemas();
    let types = Path::new(env!("CARGO_MANIFEST_DIR")).join("types");
    let overwrite = std::env::var("SNAPSHOTS").as_deref() == Ok("overwrite");
    assert_eq!(shipped.len(), 5);
    for (record_type, schema) in shipped {
        let file = types.join(format!("{}.schema.json", record_type.as_str()));
        let generated = canonical_json(&schema);
        if overwrite {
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

/// A sample of each record validates, and Board finds exactly the
/// references the structs declare, with the types they accept.
#[test]
fn sample_records_validate_and_their_references_are_the_ones_the_structs_declare() {
    let schemas: std::collections::BTreeMap<String, Value> = (Plans.schemas().into_iter())
        .map(|(name, schema)| (name.as_str().to_owned(), schema))
        .collect();
    let compile = |name: &str| board_validate::Schema::compile(schemas[name].clone()).unwrap();
    let question = json!({
        "$type": "plans/question/v1",
        "question": "Which way?",
        "by": {"session": "local_0a1b"},
        "asked": "2026-10-01T09:00:00Z",
        "status": "open",
        "options": [{"id": "a", "text": "A"}],
        "mount": "/repos/dispatch",
        "context_path": "/projects/a/notes/background",
    });
    let answer = json!({
        "$type": "plans/answer/v1",
        "question": "/projects/a/questions/q",
        "choice": "a",
        "words": "A, please.",
        "answered": "2026-10-01T10:00:00Z",
        "evidence": {"session": "s", "entry": "e", "quote": "A, please."},
    });
    let decision = json!({
        "$type": "plans/decision/v1",
        "decision": "A",
        "why": "It is simpler.",
        "by": {"session": "local_0a1b"},
        "decided": "2026-10-01T10:00:00Z",
        "refs": ["/projects/a/answers/q"],
        "urls": ["https://example.com/pull/1"],
    });
    let mut found = Vec::new();
    for (name, record) in [
        ("plans/question/v1", &question),
        ("plans/answer/v1", &answer),
        ("plans/decision/v1", &decision),
    ] {
        let schema = compile(name);
        schema.validate(record).unwrap();
        for reference in schema.references(record) {
            let accepts = reference.accepts.map(|types| {
                types
                    .iter()
                    .map(|kind| kind.as_str().to_owned())
                    .collect::<Vec<_>>()
            });
            found.push((name, reference.pointer, accepts));
        }
    }
    assert_eq!(
        found,
        [
            ("plans/question/v1", "/context_path".to_owned(), None),
            ("plans/question/v1", "/mount".to_owned(), None),
            (
                "plans/answer/v1",
                "/question".to_owned(),
                Some(vec!["plans/question/v1".to_owned()])
            ),
            ("plans/decision/v1", "/refs/0".to_owned(), None),
        ]
    );
    // An optional field holds no null; the same record without it is admitted.
    let mut nulled = question.clone();
    nulled["recommendation"] = Value::Null;
    let refused = compile("plans/question/v1").validate(&nulled).unwrap_err();
    assert_eq!(refused.code(), board_model::Code::RecordInvalid);
    // A decision an agent wrote needs a reason; a hook's stub may leave it empty.
    let mut empty = decision.clone();
    empty["why"] = json!("");
    let refused = compile("plans/decision/v1").validate(&empty).unwrap_err();
    assert_eq!(refused.code(), board_model::Code::RecordInvalid);
    empty["written_by"] = json!("runs/pr-create");
    assert!(compile("plans/decision/v1").validate(&empty).is_ok());
}

/// An answer that chooses no option leaves `choice` out, and a decision
/// that wants no review leaves `review` out. An empty choice and the
/// review `none` are refused; the twin without the field, or with an
/// option's id or `wanted`, is admitted. An answer may still choose an
/// option whose id is `none`.
#[test]
fn an_answer_and_a_decision_leave_out_choice_and_review_instead_of_storing_none() {
    let schemas = Plans.schemas();
    let compile = |name: &str| {
        let (_, schema) = (schemas.iter())
            .find(|(record_type, _)| record_type.as_str() == name)
            .unwrap();
        board_validate::Schema::compile(schema.clone()).unwrap()
    };
    let answer = json!({
        "$type": "plans/answer/v1",
        "question": "/projects/a/questions/q",
        "words": "Neither.",
        "answered": "2026-10-01T10:00:00Z",
    });
    let decision = json!({
        "$type": "plans/decision/v1",
        "decision": "A",
        "why": "It is simpler.",
        "by": {"session": "local_0a1b"},
        "decided": "2026-10-01T10:00:00Z",
    });
    for (name, record, field, refused, admitted) in [
        ("plans/answer/v1", &answer, "choice", "", "none"),
        ("plans/decision/v1", &decision, "review", "none", "wanted"),
    ] {
        let schema = compile(name);
        assert!(schema.validate(record).is_ok(), "{name} without {field}");
        let mut with = record.clone();
        with[field] = json!(refused);
        let error = schema.validate(&with).unwrap_err();
        assert_eq!(error.code(), board_model::Code::RecordInvalid, "{name}");
        with[field] = json!(admitted);
        assert!(schema.validate(&with).is_ok(), "{name} with {admitted}");
    }
}

/// A web address belongs in a decision's `urls`, and a board path in its
/// `refs`; each is refused in the other's field with its exact code.
#[test]
fn a_decision_keeps_board_paths_in_refs_and_web_addresses_in_urls() {
    let schema = board_validate::Schema::compile(Plans.schemas()[2].1.clone()).unwrap();
    let decision = |field: &str, value: &str| {
        json!({
            "$type": "plans/decision/v1",
            "decision": "A",
            "why": "It is simpler.",
            "by": {"session": "local_0a1b"},
            "decided": "2026-10-01T10:00:00Z",
            field: [value],
        })
    };
    let url = "https://example.com/pull/1";
    let path = "/projects/a/answers/q";
    let refused = schema.validate(&decision("refs", url)).unwrap_err();
    assert_eq!(refused.code(), board_model::Code::RefMalformed);
    assert!(schema.validate(&decision("urls", url)).is_ok());
    let refused = schema.validate(&decision("urls", path)).unwrap_err();
    assert_eq!(refused.code(), board_model::Code::RecordInvalid);
    assert!(schema.validate(&decision("refs", path)).is_ok());
    // A URL with no host is refused; its twin with one is admitted.
    let refused = schema.validate(&decision("urls", "https://")).unwrap_err();
    assert_eq!(refused.code(), board_model::Code::RecordInvalid);
    assert!(schema.validate(&decision("urls", "https://a")).is_ok());
}

/// Each `urls` item is a `board_plugin::shape::Url`: a URI string whose
/// pattern needs a host, the schema `Url` generates.
#[test]
fn a_decision_states_each_url_with_the_shared_url_schema() {
    let schema = Plans.schemas()[2].1.clone();
    let url = schema_of::<Url>(SchemaSettings::draft2020_12());
    let mut items = schema["properties"]["urls"]["items"].clone();
    items["title"] = url["title"].clone();
    assert_eq!(items, url);
    assert_eq!(url["format"], "uri");
}

/// A question names its repository by a reference to the repository's
/// mount; a GitHub owner/name there, or the old `repo` key, is refused.
#[test]
fn a_question_names_its_repository_by_a_reference_to_its_mount() {
    let schema = board_validate::Schema::compile(Plans.schemas()[0].1.clone()).unwrap();
    let question = |field: &str, value: &str| {
        json!({
            "$type": "plans/question/v1",
            "question": "Which way?",
            "by": {"session": "local_0a1b"},
            "asked": "2026-10-01T09:00:00Z",
            "status": "open",
            field: value,
        })
    };
    let code = |field, value| {
        schema
            .validate(&question(field, value))
            .err()
            .map(|e| e.code())
    };
    assert_eq!(
        code("mount", "example/app"),
        Some(board_model::Code::RefMalformed)
    );
    assert_eq!(
        code("repo", "/repos/app"),
        Some(board_model::Code::RecordInvalid)
    );
    assert_eq!(code("mount", "/repos/app"), None);
}

/// The question schema declares every field `open` returns, and `open`'s
/// query names the type `QuestionRecord::TYPE` gives.
#[test]
fn open_reads_fields_the_question_struct_declares() {
    let schemas = Plans.schemas();
    let (question, v2) = (&schemas[0].1, &schemas[3].1);
    for field in [
        "question",
        "by",
        "asked",
        "options",
        "recommendation",
        "blocks",
        "blocked_work",
        "status",
        "why",
        "note",
        "mount",
        "context_path",
    ] {
        assert!(question["properties"].get(field).is_some(), "{field}");
        assert!(v2["properties"].get(field).is_some(), "{field}");
    }
    assert!(open::questions().contains(&format!(
        "type IN ('{}', '{}')",
        QuestionRecord::TYPE,
        crate::records::QuestionV2Record::TYPE
    )));
}

#[test]
fn a_capability_the_plugin_does_not_offer_is_refused_and_open_is_answered() {
    let host = empty();
    let call = |name: &str| Plans.call(&host, &name.parse().unwrap(), json!({}));
    let refused = call("closed").unwrap_err();
    assert_eq!(refused.code, "plans::call::unknown_capability");
    assert_eq!(
        refused.message,
        "plans offers no capability closed; it offers open, answer, withdraw, migrate, waiting, sweep, ask, stale and decide"
    );
    let answered = call("open").unwrap();
    assert_eq!(answered["total"], 0);
    let input = json!({"path": "/projects/a/questions/q", "option": "a"});
    let refused = Plans
        .call(&host, &"answer".parse().unwrap(), input)
        .unwrap_err();
    assert_eq!(
        refused.code, "plans::answer::no_question",
        "answer is offered, and this host holds no question"
    );
}

#[test]
fn input_that_does_not_read_is_refused_and_a_whole_number_written_as_a_decimal_is_read() {
    let host = empty();
    let call = |input| Plans.call(&host, &"open".parse().unwrap(), input);
    let refused = call(json!({"limit": "two"})).unwrap_err();
    assert_eq!(refused.code, "plans::call::bad_input");
    assert!(call(json!({"limit": 2.0})).is_ok());
}

/// A decision and a question go with a whole they name, such as a project,
/// when share copies a task of it; an answer names a question, not a whole.
#[test]
fn decisions_and_questions_go_with_a_whole_they_name_and_answers_do_not() {
    let marked: Vec<String> = (Plans.schemas().into_iter())
        .filter(|(_, schema)| schema["x-board-goes-with-whole"] == true)
        .map(|(record_type, _)| record_type.as_str().to_owned())
        .collect();
    assert_eq!(
        marked,
        [
            "plans/question/v1",
            "plans/decision/v1",
            "plans/question/v2"
        ]
    );
}
