use serde_json::json;

use super::*;
use crate::{Code, Content, Kind};

/// The types `items` give, as `board/config/v1` holds them.
fn types(items: serde_json::Value) -> Types {
    serde_json::from_value(items).unwrap()
}

/// What the entry at `path` holding `text` reads as under `types`.
fn read(types: &Types, path: &str, text: &str) -> Classified {
    classify_in(types, path, Some(text.as_bytes()))
}

fn adr() -> Types {
    types(json!([{"paths": ["docs/adr/*"], "type": "lr/adr/v1"}]))
}

#[test]
fn the_first_item_whose_pattern_matches_decides_the_type() {
    let types = types(json!([
        {"paths": ["docs/x/*", "docs/adr/*.md"], "type": "lr/adr/v1"},
        {"paths": ["docs/*"], "type": "lr/doc/v1"},
    ]));
    let type_of = |path| types.of(path).map(RecordType::as_str);
    assert_eq!(type_of("docs/adr/a.md"), Some("lr/adr/v1"));
    assert_eq!(type_of("docs/x/b.json"), Some("lr/adr/v1"));
    assert_eq!(type_of("docs/adr/a.json"), Some("lr/doc/v1"));
    assert_eq!(type_of("notes/a.md"), None);
}

#[test]
fn a_pattern_types_markdown_and_json_files_and_no_other_file_or_schema() {
    let types = types(json!([{"paths": ["*"], "type": "lr/adr/v1"}]));
    assert!(types.of("src/a.rs").is_none());
    assert!(types.of("a.JSON").is_none());
    assert!(types.of(".board/types/lr/x/v1.schema.json").is_none());
    assert!(types.of("a.md").is_some());
    assert!(types.of("a.json").is_some());
    assert_eq!(
        read(&types, "src/a.rs", "fn main() {}").content,
        Content::File
    );
}

#[test]
fn a_matched_markdown_file_is_a_record_of_its_frontmatter_and_its_unmatched_twin_is_a_file() {
    let types = adr();
    let text = "---\ntitle: Use SQLite\nstatus: accepted\n---\n# Use SQLite\n";
    let record = read(&types, "docs/adr/1.md", text);
    assert_eq!(record.code, None);
    let Content::Record {
        record_type, value, ..
    } = &record.content
    else {
        panic!("{record:?}");
    };
    assert_eq!(record_type.as_str(), "lr/adr/v1");
    assert_eq!(
        *value,
        json!({"$type": "lr/adr/v1", "title": "Use SQLite", "status": "accepted"})
    );
    assert_eq!(read(&types, "notes/1.md", text).content, Content::File);
}

#[test]
fn a_matched_markdown_file_without_frontmatter_is_a_record_with_no_fields() {
    let types = adr();
    for text in ["# Use SQLite\n", "---\n---\n# Empty block\n", ""] {
        let record = read(&types, "docs/adr/1.md", text);
        assert_eq!(record.code, None, "{text:?}");
        let Content::Record { value, .. } = record.content else {
            panic!("{text:?}");
        };
        assert_eq!(value, json!({"$type": "lr/adr/v1"}), "{text:?}");
    }
}

#[test]
fn a_matched_markdown_file_that_names_its_own_type_keeps_it_as_its_unmatched_twin_does() {
    let types = adr();
    let text = "---\n$type: lr/task/v1\ntitle: t\n---\n";
    for path in ["docs/adr/1.md", "notes/1.md"] {
        let Content::Record { record_type, .. } = read(&types, path, text).content else {
            panic!("{path}");
        };
        assert_eq!(record_type.as_str(), "lr/task/v1", "{path}");
    }
}

#[test]
fn matched_frontmatter_that_does_not_parse_degrades_and_its_parsing_twin_is_a_record() {
    let types = adr();
    let broken = read(&types, "docs/adr/1.md", "---\ntitle: [\n---\n");
    assert_eq!(
        (broken.kind(), broken.code),
        (Kind::Record, Some(Code::FrontmatterParse))
    );
    let twin = read(&types, "docs/adr/1.md", "---\ntitle: '['\n---\n");
    assert_eq!((twin.kind(), twin.code), (Kind::Record, None));
}

#[test]
fn matched_frontmatter_that_is_not_a_mapping_is_a_bad_type_and_a_mapping_is_admitted() {
    let types = adr();
    let list = read(&types, "docs/adr/1.md", "---\n- a\n---\n");
    assert_eq!(
        (list.kind(), list.code),
        (Kind::Record, Some(Code::RecordBadType))
    );
    let mapping = read(&types, "docs/adr/1.md", "---\na: 1\n---\n");
    assert_eq!((mapping.kind(), mapping.code), (Kind::Record, None));
}

#[test]
fn a_matched_json_object_with_comments_is_a_record_and_its_unmatched_twin_is_plain_json() {
    let types = types(json!([{"paths": ["flows/*.json"], "type": "lr/flow/v1"}]));
    let text = "{\n  // the steps\n  \"steps\": [1, 2,],\n}\n";
    let record = read(&types, "flows/a.json", text);
    assert_eq!(record.code, None);
    let Content::Record { value, .. } = record.content else {
        panic!("{record:?}");
    };
    assert_eq!(value, json!({"$type": "lr/flow/v1", "steps": [1, 2]}));
    assert_eq!(read(&types, "other/a.json", text).kind(), Kind::Json);
}

#[test]
fn a_matched_json_array_is_a_bad_type_and_a_matched_object_is_a_record() {
    let types = types(json!([{"paths": ["flows/*"], "type": "lr/flow/v1"}]));
    let array = read(&types, "flows/a.json", "[1, 2]");
    assert_eq!(
        (array.kind(), array.code),
        (Kind::Record, Some(Code::RecordBadType))
    );
    let object = read(&types, "flows/a.json", r#"{"steps": [1, 2]}"#);
    assert_eq!((object.kind(), object.code), (Kind::Record, None));
}

#[test]
fn a_matched_json_record_that_names_its_own_type_keeps_it() {
    let types = types(json!([{"paths": ["flows/*"], "type": "lr/flow/v1"}]));
    let Content::Record { record_type, .. } =
        read(&types, "flows/a.json", r#"{"$type": "lr/task/v1"}"#).content
    else {
        panic!();
    };
    assert_eq!(record_type.as_str(), "lr/task/v1");
}

#[test]
fn a_reading_with_no_type_classifies_as_its_role_does() {
    let text = "---\ntitle: x\n---\n";
    assert_eq!(
        Reading::untyped(Role::Markdown).classify(Some(text.as_bytes())),
        crate::classify("a.md", Some(text.as_bytes()))
    );
}

#[test]
fn an_item_with_an_empty_pattern_is_refused_and_its_twin_with_a_pattern_is_admitted() {
    let refused = serde_json::from_value::<Types>(json!([{"paths": [""], "type": "lr/adr/v1"}]));
    assert!(refused.unwrap_err().to_string().contains("empty"));
    let admitted = serde_json::from_value::<Types>(json!([{"paths": ["*"], "type": "lr/adr/v1"}]));
    assert!(admitted.is_ok());
}

#[test]
fn an_item_with_a_malformed_or_board_type_is_refused_and_its_twin_is_admitted() {
    for refused in ["lr/adr", "board/note/v1"] {
        let error = serde_json::from_value::<Types>(json!([{"paths": ["*"], "type": refused}]))
            .unwrap_err();
        assert!(error.to_string().contains(refused), "{error}");
    }
    let admitted = serde_json::from_value::<Types>(json!([{"paths": ["*"], "type": "lr/note/v1"}]));
    assert!(admitted.is_ok());
}

#[test]
fn an_item_with_an_unknown_field_is_refused() {
    let refused =
        serde_json::from_value::<Types>(json!([{"paths": ["*"], "type": "lr/a/v1", "x": 1}]));
    assert!(refused.unwrap_err().to_string().contains('x'));
}

#[test]
fn under_items_do_not_match_root_and_overlay_mounted_types_in_layer_order() {
    let root = types(json!([
        {"under": "/repos/*", "paths": ["docs/adr/*.md"], "type": "lr/adr/v1"},
        {"under": "/repos/foo", "paths": ["AGENTS.md"], "type": "lr/rule/v1"},
        {"paths": ["notes/*.md"], "type": "lr/note/v1"},
    ]));
    assert!(root.has_mounted());
    assert!(!adr().has_mounted());
    assert_ne!(root.mounted_signature(), "");
    assert_eq!(adr().mounted_signature(), "");
    // Root `of` ignores `under` items.
    assert_eq!(root.of("docs/adr/001.md"), None);
    assert_eq!(root.of("AGENTS.md"), None);
    assert_eq!(
        root.of("notes/a.md").map(RecordType::as_str),
        Some("lr/note/v1")
    );

    // Overlay matches only matching mounts.
    let foo = root.overlay_for_mount("/repos/foo");
    assert_eq!(
        foo.of("docs/adr/001.md").map(RecordType::as_str),
        Some("lr/adr/v1")
    );
    assert_eq!(
        foo.of("AGENTS.md").map(RecordType::as_str),
        Some("lr/rule/v1")
    );
    let bar = root.overlay_for_mount("/repos/bar");
    assert_eq!(
        bar.of("docs/adr/001.md").map(RecordType::as_str),
        Some("lr/adr/v1")
    );
    assert_eq!(bar.of("AGENTS.md"), None);

    // Layer 1 (root `under`) overrides Layer 2 (mounted repo's own `types`).
    let own = types(json!([
        {"paths": ["docs/adr/*.md"], "type": "team/doc/v1"},
        {"paths": ["rfc/*.md"], "type": "team/rfc/v1"},
    ]));
    let merged = root.merged_for_mount("/repos/foo", &own);
    assert_eq!(
        merged.of("docs/adr/001.md").map(RecordType::as_str),
        Some("lr/adr/v1")
    );
    assert_eq!(
        merged.of("rfc/01.md").map(RecordType::as_str),
        Some("team/rfc/v1")
    );
}
