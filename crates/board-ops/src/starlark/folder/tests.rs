use serde_json::json;

use super::*;

const MANIFEST: &str = r#"{
  "$type": "board/plugin-manifest/v1",
  "name": "sample",
  "version": "0.1.0",
  "description": "A sample folder.",
  "types": ["sample/note/v1"],
  "needs": ["tasks"],
  "programs": {"echo": {"program": "echo", "args": ["hi"]}}
}"#;

static CODE: Shipped = Shipped {
    plugin: "sample",
    source: "def go(input):\n    return {}\n",
    modules: &[],
    summary: "A sample folder.",
    capabilities: &[],
    types: &["sample/note/v1"],
    programs: &["echo"],
};

static SAMPLE: Folder = Folder {
    manifest: MANIFEST,
    schemas: &[("sample/note/v1", r#"{"type": "object"}"#)],
    code: Some(&CODE),
};

#[test]
fn a_folder_reads_its_manifest_and_each_schema_and_offers_its_code() {
    let manifest = SAMPLE.manifest();
    assert_eq!(manifest.name.as_str(), "sample");
    assert_eq!(manifest.programs.attributes(), ["echo"]);
    assert_eq!(manifest.needs[0].as_str(), "tasks");
    let schemas = SAMPLE.schemas();
    assert_eq!(schemas.len(), 1);
    assert_eq!(
        (schemas[0].0.as_str(), &schemas[0].1),
        ("sample/note/v1", &json!({"type": "object"}))
    );
    assert_eq!(SAMPLE.starlark().map(|code| code.plugin), Some("sample"));
}

#[test]
fn a_folder_with_no_code_offers_none() {
    let skill_only = Folder {
        manifest: MANIFEST,
        schemas: &[],
        code: None,
    };
    assert!(skill_only.starlark().is_none());
    assert_eq!(skill_only.schemas().len(), 0);
}
