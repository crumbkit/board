//! The manifest parses, every default workflow a Board skill ships is a
//! `changes/flow/v1` this crate lists, and the block the mod adds names
//! its source. The tests through the binary, in `board-cli`, cover
//! `for-skill` against a board.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::*;
use crate::flow::{SHIPPED, shipped};

#[test]
fn the_manifest_parses_names_for_skill_and_ships_no_type() {
    let manifest = Workflow.manifest();
    assert_eq!(manifest.name.as_str(), "workflow");
    assert_eq!(manifest.types.len(), 0);
    let names: Vec<&str> = (manifest.capabilities.iter())
        .map(|capability| capability.name.as_str())
        .collect();
    assert_eq!(names, ["for-skill"]);
    assert_eq!(manifest.description, DESCRIPTION);
    assert_eq!(Workflow.schemas().len(), 0);
}

/// The `changes/flow/v1` schema the changes plugin commits.
fn flow_schema() -> board_validate::Schema {
    let text = include_str!("../../board-plugin-changes/types/changes/flow/v1.schema.json");
    board_validate::Schema::compile(serde_json::from_str(text).unwrap()).unwrap()
}

#[test]
fn each_shipped_workflow_is_a_flow_named_for_its_skill_with_empty_checks() {
    let schema = flow_schema();
    for (skill, text) in SHIPPED {
        let record: Value = serde_json::from_str(text).unwrap();
        schema.validate(&record).unwrap();
        assert_eq!(record["name"], skill);
        for phase in record["phases"].as_array().unwrap() {
            assert_eq!(phase["checks"], json!([]), "{skill}");
        }
        assert!(shipped(skill).is_some());
    }
}

#[test]
fn a_flow_with_no_phases_is_refused_by_the_schema_and_its_twin_with_one_is_admitted() {
    let schema = flow_schema();
    let mut record: Value = serde_json::from_str(SHIPPED[0].1).unwrap();
    schema.validate(&record).unwrap();
    record["phases"] = json!([]);
    assert!(schema.validate(&record).is_err());
}

/// Every file named `workflow.json` beside a SKILL.md under `plugins/`.
fn workflow_files(directory: &Path, found: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = (std::fs::read_dir(directory).unwrap())
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for entry in entries {
        if entry.is_dir() {
            workflow_files(&entry, found);
        } else if entry.file_name() == Some("workflow.json".as_ref())
            && entry.with_file_name("SKILL.md").is_file()
        {
            found.push(entry);
        }
    }
}

#[test]
fn every_workflow_json_beside_a_skill_is_listed_with_its_bytes() {
    let plugins = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let mut found = Vec::new();
    workflow_files(&plugins, &mut found);
    let on_disk: Vec<(String, String)> = (found.iter())
        .map(|file| {
            let skill = file.parent().unwrap().file_name().unwrap();
            let text = std::fs::read_to_string(file).unwrap();
            (skill.to_string_lossy().into_owned(), text)
        })
        .collect();
    let listed: Vec<(String, String)> = (SHIPPED.iter())
        .map(|(skill, text)| ((*skill).to_owned(), (*text).to_owned()))
        .collect();
    assert_eq!(listed, on_disk);
}
