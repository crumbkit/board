//! The manifest parses as Board reads it, the committed schemas are what
//! the record structs generate, and each schema admits a record of each
//! kind and refuses its twin. The tests through the binary, in `board-cli`,
//! cover `add`, `ran` and `due` themselves.

use std::path::Path;

use board_model::{Code, canonical_json};
use serde_json::json;

use super::*;

/// The `description` of SKILL.md's frontmatter, a single-quoted YAML
/// scalar on one line.
fn skill_description() -> String {
    let skill = include_str!("../../../plugins/schedules/SKILL.md");
    let line = (skill.lines())
        .find_map(|line| line.strip_prefix("description: "))
        .unwrap();
    let quoted = line.strip_prefix('\'').unwrap().strip_suffix('\'').unwrap();
    quoted.replace("''", "'")
}

#[test]
fn the_manifest_parses_as_a_built_in_one_and_describes_the_plugin_with_the_skills_description() {
    let manifest = Schedules.manifest();
    assert_eq!(
        (manifest.name.as_str(), manifest.version.as_str()),
        ("schedules", "0.1.0")
    );
    let types: Vec<&str> = manifest.types.iter().map(RecordType::as_str).collect();
    assert_eq!(types, ["schedules/schedule/v1", "schedules/run/v1"]);
    let names: Vec<&str> = (manifest.capabilities.iter())
        .map(|capability| capability.name.as_str())
        .collect();
    assert_eq!(names, ["add", "ran", "due"]);
    assert_eq!(manifest.description, skill_description());
}

/// Each committed schema file holds, byte for byte, the canonical JSON of
/// the schema its struct generates. `SNAPSHOTS=overwrite` rewrites them.
#[expect(
    clippy::disallowed_methods,
    reason = "the schema files are goldens, selected and written as crumbkit-test's are"
)]
#[test]
fn the_committed_schemas_are_what_their_structs_generate() {
    for (record_type, schema) in Schedules.schemas() {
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

/// The code `record_type`'s schema refuses `record` with, or none.
fn refused(record_type: &str, record: &Value) -> Option<Code> {
    let (_, schema) = (Schedules.schemas().into_iter())
        .find(|(name, _)| name.as_str() == record_type)
        .unwrap();
    let schema = board_validate::Schema::compile(schema).unwrap();
    schema.validate(record).err().map(|error| error.code())
}

/// A schedule with `cadence` and `action`.
fn schedule(cadence: &Value, action: &Value) -> Value {
    json!({
        "$type": "schedules/schedule/v1",
        "summary": "Sweep the board.",
        "cadence": cadence,
        "grace": "1h",
        "action": action,
    })
}

#[test]
fn a_schedule_with_one_cadence_and_one_kind_of_action_is_admitted_and_each_twin_is_refused() {
    let invalid = Some(Code::RecordInvalid);
    let cron = json!({"cron": "0 9 * * *", "tz": "UTC"});
    let prompt = json!({"kind": "prompt", "prompt": "Sweep."});
    let pairs = [
        (
            schedule(
                &json!({"cron": "0 9 * * *", "every": "1h", "from": "2026-11-30T09:00:00Z"}),
                &prompt,
            ),
            schedule(
                &json!({"every": "1h", "from": "2026-11-30T09:00:00Z"}),
                &prompt,
            ),
        ),
        (
            schedule(&json!({"tz": "UTC", "at": "2026-11-30T09:00:00Z"}), &prompt),
            schedule(&json!({"at": "2026-11-30T09:00:00Z"}), &prompt),
        ),
        (
            schedule(&json!({"every": "1h"}), &prompt),
            schedule(&cron, &prompt),
        ),
        (schedule(&json!({}), &prompt), schedule(&cron, &prompt)),
        (
            schedule(&json!({"cron": "0 9 * * *"}), &prompt),
            schedule(
                &json!({"cron": "0 9 * * *", "tz": "Europe/London"}),
                &prompt,
            ),
        ),
        (
            schedule(
                &cron,
                &json!({"kind": "prompt", "prompt": "Sweep.", "title": "Sweep"}),
            ),
            schedule(
                &cron,
                &json!({"kind": "task", "title": "Sweep", "text": "Run it."}),
            ),
        ),
        (
            schedule(&cron, &json!({"kind": "task", "text": "Run it."})),
            schedule(
                &cron,
                &json!({"kind": "call", "call": "plans.stale", "input": {"days": 7}}),
            ),
        ),
        (
            schedule(&cron, &json!({"kind": "call", "call": "plans"})),
            schedule(&cron, &json!({"kind": "call", "call": "plans.stale"})),
        ),
        (
            schedule(&cron, &json!({"kind": "wait"})),
            schedule(&cron, &prompt),
        ),
    ];
    for (bad, good) in pairs {
        assert_eq!(refused(ScheduleRecord::TYPE, &bad), invalid, "{bad}");
        assert_eq!(refused(ScheduleRecord::TYPE, &good), None, "{good}");
    }
}

#[test]
fn a_run_with_an_outcome_it_names_is_admitted_and_one_with_another_is_refused() {
    let run = |outcome: &str| {
        json!({
            "$type": "schedules/run/v1",
            "schedule": "/schedules/sweep",
            "due": "2026-11-30T09:00:00Z",
            "started": "2026-11-30T09:01:00Z",
            "outcome": outcome,
            "by": {"program": "claude-code"},
        })
    };
    for outcome in ["ok", "failed", "skipped"] {
        assert_eq!(refused(RunRecord::TYPE, &run(outcome)), None, "{outcome}");
    }
    assert_eq!(
        refused(RunRecord::TYPE, &run("exploded")),
        Some(Code::RecordInvalid)
    );
}

/// The schema at `pointer` in `due`'s output schema.
fn due_output(pointer: &str) -> Value {
    output::<due::Output>().pointer(pointer).cloned().unwrap()
}

#[test]
fn dues_schedule_and_run_paths_and_its_times_carry_the_shared_ref_and_timestamp_shapes() {
    let typed = |pointer: &str| due_output(pointer).to_string();
    for pointer in ["/$defs/Row/properties/slot", "/$defs/LastRun/properties/at"] {
        assert!(
            typed(pointer).contains("\"date-time\""),
            "{pointer}: {}",
            typed(pointer)
        );
    }
    for pointer in [
        "/$defs/Row/properties/schedule",
        "/$defs/LastRun/properties/run",
    ] {
        assert!(
            typed(pointer).contains("board-ref"),
            "{pointer}: {}",
            typed(pointer)
        );
    }
}

mod code;
