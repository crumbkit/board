//! The manifest parses as Board reads it, describes the plugin with
//! SKILL.md's description and each input with a sentence, and each
//! committed schema is what its struct generates.

use std::path::Path;

use board_model::canonical_json;
use board_plugin::VariableName;

use super::*;
use crate::flow::development;

/// The `description` of SKILL.md's frontmatter, a single-quoted YAML
/// scalar on one line.
fn skill_description() -> String {
    let skill = include_str!("../../../plugins/changes/SKILL.md");
    let line = (skill.lines())
        .find_map(|line| line.strip_prefix("description: "))
        .unwrap();
    let quoted = line.strip_prefix('\'').unwrap().strip_suffix('\'').unwrap();
    quoted.replace("''", "'")
}

#[test]
fn the_manifest_parses_as_a_built_in_one_with_each_capabilitys_variables_and_time() {
    let manifest = Changes.manifest();
    assert_eq!(
        (manifest.name.as_str(), manifest.version.as_str()),
        ("changes", "0.1.0")
    );
    assert_eq!(manifest.run, Vec::<String>::new());
    assert_eq!(manifest.description, skill_description());
    let types: Vec<&str> = manifest.types.iter().map(RecordType::as_str).collect();
    assert_eq!(
        types,
        [
            "changes/amendment/v1",
            "changes/attempt/v1",
            "changes/change/v1",
            "changes/change/v2",
            "changes/conformance/v1",
            "changes/fix/v1",
            "changes/flow/v1",
            "changes/lifecycle/v1",
            "changes/plan/v1",
            "changes/prototype/v1",
            "changes/reopen/v1",
            "changes/settings/v1",
            "changes/stop/v1",
            "changes/understanding/v1"
        ]
    );
    let found: Vec<(&str, Vec<&str>, Option<u64>)> = (manifest.capabilities.iter())
        .map(|capability| {
            (
                capability.name.as_str(),
                capability.env.iter().map(VariableName::as_str).collect(),
                capability.timeout.map(|timeout| timeout.as_secs()),
            )
        })
        .collect();
    let days = vec!["BOARD_CHANGES_ACTIVE_DAYS"];
    assert_eq!(
        found,
        [
            ("start", vec![], Some(120)),
            ("next", vec![], None),
            ("attach", vec![], None),
            (
                "advance",
                vec![
                    "BOARD_CHANGES_ACTIVE_DAYS",
                    "GH_TOKEN",
                    "GITHUB_TOKEN",
                    "GH_CONFIG_DIR"
                ],
                // Its sync of a stale board reads gh for up to 30 seconds.
                Some(120)
            ),
            ("open", vec![], None),
            ("owed", vec![], None),
            ("ready", vec![], None),
            ("ask", vec![], Some(120)),
            ("pr", vec![], None),
            ("plan", vec![], None),
            ("lifecycle", vec![], None),
            ("brief", vec![], None),
            ("prototype", days.clone(), Some(120)),
            ("verdict", vec![], Some(120)),
            ("pause", vec![], None),
            ("resume", days.clone(), None),
            ("reopen", days, None),
            ("reflow", vec![], None),
            (
                "sync",
                vec!["GH_TOKEN", "GITHUB_TOKEN", "GH_CONFIG_DIR"],
                Some(600)
            ),
            ("drop", vec![], None),
            ("migrate", vec![], Some(600)),
            (
                "run",
                vec![
                    "BOARD_AGENT",
                    "ANTHROPIC_API_KEY",
                    "CLAUDE_CODE_OAUTH_TOKEN",
                    "BOARD_CHANGES_ACTIVE_DAYS",
                    "TMPDIR"
                ],
                Some(3600)
            ),
            ("stop", vec![], None),
            ("approve", vec![], None),
            ("round", vec![], None),
            ("plan-amend", vec![], None),
        ]
    );
}

/// The input properties of `owed` and `ask`.
const OWED_AND_ASK: [&str; 7] = [
    "owed.limit",
    "ready.limit",
    "ready.failing",
    "ready.questions",
    "ask.path",
    "ask.project",
    "ask.by",
];
/// The input properties of `approve` and `round`.
const ROUND: [&str; 3] = ["approve.path", "round.records", "round.unsigned"];
/// The input properties of `next`.
const NEXT: [&str; 2] = ["next.path", "next.through"];
/// The input property a plan kept in a repository file adds to `plan`.
const PLAN_FILE: [&str; 1] = ["plan.file"];
/// The input properties of `plan-amend`.
const PLAN_AMEND: [&str; 4] = [
    "plan-amend.path",
    "plan-amend.proves",
    "plan-amend.does_not_prove",
    "plan-amend.paths",
];

/// A caller that sends `plan-amend` JSON, such as a plugin, has an `owed`
/// key refused by the input schema, so only the owner's `changes plan`
/// adds an owed entry; `paths` is listed since the owner's answer
/// /projects/board/answers/20261129T0312Z-a922.
#[test]
fn the_plan_amend_input_schema_refuses_a_key_it_does_not_list() {
    let manifest = manifest();
    let amend = (manifest["capabilities"].as_array().unwrap().iter())
        .find(|each| each["name"] == "plan-amend")
        .unwrap();
    assert_eq!(
        amend["inputSchema"]["additionalProperties"], false,
        "{amend}"
    );
    let keys: Vec<&str> = (amend["inputSchema"]["properties"]
        .as_object()
        .unwrap()
        .keys())
    .map(String::as_str)
    .collect();
    assert_eq!(keys, ["does_not_prove", "path", "paths", "proves"]);
}

#[test]
fn every_input_property_carries_a_sentence_that_says_what_it_means() {
    let mut described = Vec::new();
    for capability in manifest()["capabilities"].as_array().unwrap() {
        let properties = capability["inputSchema"]["properties"].as_object().unwrap();
        for (name, field) in properties {
            let description = field["description"].as_str().unwrap_or_default();
            assert!(description.ends_with('.'), "{name}: {description}");
            described.push(format!("{}.{name}", capability["name"].as_str().unwrap()));
        }
    }
    described.sort();
    let mut expected = vec![
        "start.mount",
        "start.title",
        "start.name",
        "start.handle",
        "start.task",
        "start.task_repo",
        "start.flow",
        "start.suite",
        "start.over_limit",
        "attach.path",
        "attach.ref",
        "attach.ticket",
        "attach.pull",
        "attach.task",
        "attach.route",
        "attach.head",
        "attach.suite",
        "advance.path",
        "advance.over_limit",
        "open.kind",
        "open.limit",
        "pr.path",
        "plan.path",
        "plan.text",
        "plan.uses",
        "plan.considered",
        "plan.owed",
        "plan.paths",
        "plan.answers",
        "plan.correct",
        "brief.path",
        "prototype.mount",
        "prototype.question",
        "prototype.parent",
        "prototype.title",
        "prototype.name",
        "prototype.over_limit",
        "verdict.path",
        "verdict.state",
        "verdict.verdict",
        "verdict.artifact",
        "pause.path",
        "resume.path",
        "resume.over_limit",
        "reopen.path",
        "reopen.reason",
        "reopen.session",
        "reopen.program",
        "reopen.person",
        "reopen.agent",
        "reopen.over_limit",
        "reflow.path",
        "reflow.flow",
        "sync.dry_run",
        "sync.limit",
        "drop.path",
        "drop.reason",
        "lifecycle.doc",
        "lifecycle.external",
        "lifecycle.path",
        "lifecycle.text",
        "run.path",
        "run.mount",
        "run.title",
        "run.name",
        "run.task",
        "run.flow",
        "run.over_limit",
        "run.through",
        "run.until",
        "run.inline",
        "run.budget",
        "run.sandbox",
        "run.for",
        "stop.path",
        "stop.reason",
        "stop.question",
        "stop.summary",
        "migrate.apply",
        "migrate.attempts",
        "migrate.flows",
        "migrate.plans",
    ];
    expected.extend(OWED_AND_ASK);
    expected.extend(PLAN_AMEND.into_iter().chain(PLAN_FILE));
    expected.extend(ROUND);
    expected.extend(NEXT);
    expected.sort_unstable();
    assert_eq!(described, expected);
}

#[test]
fn attach_takes_at_least_one_thing_to_change() {
    let manifest = manifest();
    let attach = &manifest["capabilities"][2];
    assert_eq!(attach["name"], "attach");
    let branches = attach["inputSchema"]["anyOf"].as_array().unwrap();
    assert_eq!(branches.len(), 7);
    assert_eq!(branches[0], json!({"required": ["ref"]}));
}

/// Each committed schema file holds, byte for byte, the canonical JSON of
/// the schema its struct generates, which is what the plugin
/// ships. `SNAPSHOTS=overwrite` rewrites the files.
#[expect(
    clippy::disallowed_methods,
    reason = "the schema files are goldens, selected and written as crumbkit-test's are"
)]
#[test]
fn the_committed_schemas_are_what_their_structs_generate() {
    for (record_type, schema) in Changes.schemas() {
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

/// This repository's own board holds a copy of the committed
/// `changes/flow/v1` schema, byte for byte, so `board check` in a Board
/// checkout validates the flow files the crate ships. `SNAPSHOTS=overwrite`
/// rewrites the copy from the committed schema.
#[expect(
    clippy::disallowed_methods,
    reason = "the board's copy is a golden, selected and written as crumbkit-test's are"
)]
#[test]
fn the_boards_own_flow_schema_is_the_committed_one() {
    let crate_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let name = format!("{}.schema.json", flow::Flow::TYPE);
    let committed = std::fs::read(crate_root.join("types").join(&name)).unwrap();
    let copy = crate_root.join("../../.board/types").join(&name);
    if std::env::var("SNAPSHOTS").as_deref() == Ok("overwrite") {
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        std::fs::write(&copy, &committed).unwrap();
    }
    let board = std::fs::read(&copy).unwrap();
    assert!(
        board == committed,
        "{} differs from the committed {name}; run this test with SNAPSHOTS=overwrite",
        copy.display()
    );
}

/// Every text the plugin ships: its skills, its README and its manifest,
/// which holds the capability and field help.
fn shipped_texts() -> Vec<(&'static str, String)> {
    vec![
        (
            "SKILL.md",
            include_str!("../../../plugins/changes/SKILL.md").to_owned(),
        ),
        (
            "README.md",
            include_str!("../../../plugins/changes/README.md").to_owned(),
        ),
        (
            "skills/understanding-check/SKILL.md",
            include_str!("../../../plugins/changes/skills/understanding-check/SKILL.md").to_owned(),
        ),
        ("manifest", manifest().to_string()),
    ]
}

/// `text` with each run of white space as one space, so a sentence compares
/// across the line breaks of a Markdown file.
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the flow's plan instruction says each of the new sections holds,
/// sentence by sentence, which the README repeats word for word.
const SECTION_RULES: [&str; 4] = [
    "Failure paths has one row per step that can fail: what fails, the state it leaves, the \
     recovery, and the order of the check against the destructive step it guards.",
    "Consumers lists every caller and reader of what the change produces or alters, and names \
     the files searched.",
    "Lifecycle says why nothing changes state, or names the record `board changes lifecycle` \
     writes and summarises its states in one line.",
    "Give the plan's `answers` beside its text: `ux` is none or mockups, `data` is none or \
     stored, and `lifecycle` is none or record; each section holds the reason.",
];

#[test]
fn the_flow_and_the_readme_say_what_each_new_section_holds_and_the_skill_leaves_it_to_the_flow() {
    let flow = development();
    let instruction = flat(&flow.phase("plan").unwrap().instruction);
    let readme = flat(include_str!("../../../plugins/changes/README.md"));
    let skill = [
        (
            "SKILL.md",
            include_str!("../../../plugins/changes/SKILL.md"),
        ),
        (
            "guide/plan.md",
            include_str!("../../../plugins/changes/guide/plan.md"),
        ),
        (
            "guide/build.md",
            include_str!("../../../plugins/changes/guide/build.md"),
        ),
        (
            "guide/owner.md",
            include_str!("../../../plugins/changes/guide/owner.md"),
        ),
        (
            "guide/land.md",
            include_str!("../../../plugins/changes/guide/land.md"),
        ),
    ];
    for rule in SECTION_RULES {
        assert!(instruction.contains(rule), "the flow lacks: {rule}");
        assert!(readme.contains(rule), "README.md lacks: {rule}");
        for (name, text) in skill {
            assert!(!flat(text).contains(rule), "{name} repeats: {rule}");
        }
    }
}

/// The name of one person's private notes repository, which no example
/// path in shipped text uses.
const PRIVATE_MOUNT: &str = "notes-personal";

/// The shipped texts that name the private notes repository.
fn naming_the_private_mount(texts: &[(&'static str, String)]) -> Vec<&'static str> {
    (texts.iter())
        .filter(|(_, text)| text.contains(PRIVATE_MOUNT))
        .map(|(name, _)| *name)
        .collect()
}

#[test]
fn a_text_naming_the_private_notes_repository_is_found_and_a_neutral_one_is_not() {
    let texts = [
        (
            "private",
            "such as /repos/notes-personal/tasks/<slug>.md".to_owned(),
        ),
        ("neutral", "such as /repos/notes/tasks/<slug>.md".to_owned()),
    ];
    assert_eq!(naming_the_private_mount(&texts), ["private"]);
}

#[test]
fn no_shipped_text_names_the_private_notes_repository() {
    assert_eq!(
        naming_the_private_mount(&shipped_texts()),
        Vec::<&str>::new()
    );
}

#[test]
fn the_skill_description_covers_starting_resuming_and_listing_work_and_its_body_names_open() {
    let description = skill_description();
    assert!(
        description.contains("start, resume or list work on a repository the board mounts"),
        "{description}"
    );
    let skill = include_str!("../../../plugins/changes/SKILL.md");
    assert!(skill.contains("`board -C <board> changes open`"));
}

#[test]
fn the_skill_maps_a_flow_request_to_the_flags_of_changes_run() {
    let description = skill_description();
    assert!(description.contains("/flow"), "{description}");
    let skill = flat(include_str!("../../../plugins/changes/SKILL.md"));
    for needed in [
        "\"plan this and stop\" is `--through plan`",
        "\"up to review\" or \"until review\" is `--until review`",
        "\"small: <title>\" is `--flow small`",
        "\"write a flow\" is `--flow flow-authoring`",
        "`--inline true`",
        "`--mount /repos/<name> --title '<title>'`",
        "`board ls /repos` lists the mounts",
        "`--path /changes/<name>`",
    ] {
        assert!(skill.contains(needed), "the changes skill lacks {needed}");
    }
}

/// An understanding check holding one recheck with `fields` added to a
/// complete one.
fn understanding_with_recheck(fields: &Value) -> Value {
    let mut recheck = json!({"question": "Q?", "answer": "A.", "design": "A.", "matches": true});
    for (key, value) in fields.as_object().unwrap() {
        recheck[key] = value.clone();
    }
    json!({
        "$type": "changes/understanding/v1",
        "change": "/changes/t",
        "subject": "data",
        "questions": [{"question": "Q?", "answer": "A.", "design": "A."}],
        "rechecks": [recheck],
    })
}

#[test]
fn the_understanding_schema_wants_each_recheck_to_name_its_point_as_a_slug() {
    let schema = board_validate::Schema::compile(
        serde_json::from_str(include_str!(
            "../types/changes/understanding/v1.schema.json"
        ))
        .unwrap(),
    )
    .unwrap();
    let named = understanding_with_recheck(&json!({"point": "flow-version"}));
    assert!(schema.validate(&named).is_ok());
    let unnamed = understanding_with_recheck(&json!({}));
    let refused = schema.validate(&unnamed).unwrap_err().reason();
    assert!(refused.contains("point"), "{refused}");
    let spelled = understanding_with_recheck(&json!({"point": "Flow Version"}));
    let refused = schema.validate(&spelled).unwrap_err().reason();
    assert!(
        refused.contains("\"Flow Version\" does not match"),
        "{refused}"
    );
}

#[test]
fn the_settings_schema_takes_a_wip_limit_of_at_least_one_and_refuses_any_other() {
    let schema = board_validate::Schema::compile(
        serde_json::from_str(include_str!("../types/changes/settings/v1.schema.json")).unwrap(),
    )
    .unwrap();
    let settings = |limit: Option<Value>| {
        let mut record = json!({"$type": "changes/settings/v1"});
        if let Some(limit) = limit {
            record["wip_limit"] = limit;
        }
        record
    };
    for limit in [json!(1), json!(5), json!(5.0), json!(u32::MAX)] {
        assert!(
            schema.validate(&settings(Some(limit.clone()))).is_ok(),
            "{limit}"
        );
    }
    for refused in [
        settings(Some(json!("five"))),
        settings(Some(json!(0))),
        settings(Some(json!(-2))),
        settings(Some(json!(5.5))),
        settings(Some(json!(u64::from(u32::MAX) + 1))),
        settings(None),
    ] {
        assert!(schema.validate(&refused).is_err(), "{refused}");
    }
}
