use std::path::Path;

use serde_json::{Value, json};

use crate::Schema;

fn compiled(schema: Value) -> Schema {
    Schema::compile(schema).unwrap()
}

#[test]
fn the_smallest_input_holds_each_required_property_const_first_enum_and_empty_list() {
    let schema = compiled(json!({
        "type": "object",
        "required": ["$type", "status", "title", "refs", "n", "done"],
        "properties": {
            "$type": {"const": "tasks/task/v3"},
            "status": {"enum": ["open", "done"]},
            "title": {"type": "string", "description": "What the task is, in a line."},
            "refs": {"type": "array", "items": {"type": "string"}},
            "n": {"type": "integer", "minimum": 2},
            "done": {"type": "boolean"},
            "optional": {"type": "string"}
        }
    }));
    let smallest = schema.smallest().unwrap();
    assert_eq!(
        *smallest,
        json!({
            "$type": "tasks/task/v3",
            "status": "open",
            "title": "<What the task is, in a line.>",
            "refs": [],
            "n": 2,
            "done": false
        })
    );
    assert!(schema.validate(smallest).is_ok());
}

#[test]
fn a_placeholder_starts_with_the_fixed_text_of_its_pattern() {
    let schema = compiled(json!({
        "type": "object",
        "required": ["session", "refs"],
        "properties": {
            "session": {"type": "string", "pattern": "^local_[0-9a-f]+$"},
            "refs": {"type": "array", "minItems": 1, "items": {"type": "string", "pattern": "^/"}}
        }
    }));
    assert_eq!(
        *schema.smallest().unwrap(),
        json!({"session": "local_<session>", "refs": ["/<refs>"]})
    );
}

#[test]
fn a_recursive_ref_has_no_smallest_input_and_a_plain_ref_is_followed() {
    let recursive = compiled(json!({
        "$defs": {"node": {"type": "object", "required": ["child"], "properties": {"child": {"$ref": "#/$defs/node"}}}},
        "$ref": "#/$defs/node"
    }));
    assert_eq!(recursive.smallest(), None);
    let plain = compiled(json!({
        "$defs": {"name": {"type": "string", "description": "A name."}},
        "type": "object",
        "required": ["name"],
        "properties": {"name": {"$ref": "#/$defs/name"}}
    }));
    assert_eq!(*plain.smallest().unwrap(), json!({"name": "<A name.>"}));
}

#[test]
fn a_false_schema_has_no_smallest_input() {
    let schema = compiled(json!({
        "type": "object",
        "required": ["never"],
        "properties": {"never": false}
    }));
    assert_eq!(schema.smallest(), None);
}

/// Every schema file below `dir`.
fn schemas_in(dir: &Path, found: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            schemas_in(&path, found);
        } else if path.to_str().unwrap().ends_with(".schema.json") {
            found.push(path);
        }
    }
}

#[test]
fn every_shipped_schema_has_a_smallest_input_that_fails_only_on_its_placeholders() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    for top in ["plugins", "crates"] {
        let Ok(entries) = std::fs::read_dir(root.join(top)) else {
            continue;
        };
        for entry in entries {
            schemas_in(&entry.unwrap().path().join("types"), &mut found);
        }
    }
    assert!(found.len() > 20, "{found:?}");
    let mut built = 0;
    let mut failed = Vec::new();
    for path in &found {
        let document: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let Ok(schema) = Schema::compile_document(document.clone()) else {
            continue;
        };
        let Some(smallest) = schema.smallest() else {
            continue;
        };
        built += 1;
        let required = (document.get("required").and_then(Value::as_array))
            .into_iter()
            .flatten()
            .filter_map(Value::as_str);
        for name in required {
            if smallest.get(name).is_none() {
                failed.push(format!("{}: no {name} in {smallest}", path.display()));
            }
        }
        if !schema.fails_only_on_placeholders(smallest) {
            failed.push(format!("{}: {smallest} fails", path.display()));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    assert!(built * 10 >= found.len() * 9, "{built} of {}", found.len());
}

/// A schema whose `$defs` `d0`..`d13` each require four properties that
/// `$ref` the next one, with no recursion: a walk that builds every
/// required value builds 4^14 of them. `x` may also be a string, so
/// `{"x": "a"}` passes.
pub(crate) fn fanned() -> Value {
    let mut defs = serde_json::Map::new();
    for at in 0..14 {
        let next = json!({"$ref": format!("#/$defs/d{}", at + 1)});
        defs.insert(
            format!("d{at}"),
            json!({
                "type": "object",
                "required": ["a", "b", "c", "d"],
                "properties": {"a": next, "b": next, "c": next, "d": next}
            }),
        );
    }
    defs.insert("d14".to_owned(), json!({"type": "object"}));
    json!({
        "type": "object",
        "required": ["x"],
        "properties": {"x": {"anyOf": [{"$ref": "#/$defs/d0"}, {"type": "string"}]}},
        "$defs": defs
    })
}

#[test]
fn a_schema_whose_required_refs_fan_out_has_no_smallest_input_and_its_shallow_twin_has_one() {
    let schema = compiled(fanned());
    let started = std::time::Instant::now();
    assert_eq!(schema.smallest(), None);
    assert!(schema.validate(&json!({"x": {}})).is_err());
    assert!(schema.validate(&json!({"x": "a"})).is_ok());
    assert!(
        started.elapsed() < std::time::Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    // Two levels of the same fan-out build 21 values, within the budget.
    let mut shallow = fanned();
    shallow["$defs"]["d2"] = json!({"type": "object"});
    let shallow = compiled(shallow);
    let smallest = shallow.smallest().expect("a shallow fan-out has one");
    assert_eq!(smallest["x"]["a"]["b"], json!({}));
}

/// A schema whose `$defs` `d0`..`d4` each require four properties that
/// `$ref` the next one, and whose `d5` is a `const` string of `bytes`
/// bytes: a walk within its node budget copies the `const` 1,024 times.
/// `x` may also be a string, so `{"x": "a"}` passes.
pub(crate) fn fanned_const(bytes: usize) -> Value {
    let mut defs = serde_json::Map::new();
    for at in 0..5 {
        let next = json!({"$ref": format!("#/$defs/d{}", at + 1)});
        defs.insert(
            format!("d{at}"),
            json!({
                "type": "object",
                "required": ["a", "b", "c", "d"],
                "properties": {"a": next, "b": next, "c": next, "d": next}
            }),
        );
    }
    defs.insert("d5".to_owned(), json!({"const": "k".repeat(bytes)}));
    json!({
        "type": "object",
        "required": ["x"],
        "properties": {"x": {"anyOf": [{"$ref": "#/$defs/d0"}, {"type": "string"}]}},
        "$defs": defs
    })
}

#[test]
fn a_schema_whose_fanned_refs_copy_a_large_const_has_no_smallest_input_and_a_small_one_has_one() {
    let schema = compiled(fanned_const(256 * 1024));
    let started = std::time::Instant::now();
    assert_eq!(schema.smallest(), None);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    assert!(schema.validate(&json!({"x": "a"})).is_ok());
    // A single const that prints past the refusal's budget gives none
    // either, and a short one is the smallest input.
    let long = compiled(
        json!({"type": "object", "required": ["a"], "properties": {"a": {"const": "k".repeat(2_000)}}}),
    );
    assert_eq!(long.smallest(), None);
    let short =
        compiled(json!({"type": "object", "required": ["a"], "properties": {"a": {"const": "k"}}}));
    assert_eq!(short.smallest(), Some(&json!({"a": "k"})));
}

#[test]
fn a_placeholder_reads_only_the_first_320_characters_of_a_long_description() {
    // A description whose words start past the cap gives an empty
    // placeholder; an ordinary one gives the same placeholder as before.
    let late = format!("{}late words", " ".repeat(4 * 1024 * 1024));
    let schema = compiled(json!({
        "type": "object",
        "required": ["a", "b"],
        "properties": {
            "a": {"type": "string", "description": late},
            "b": {"type": "string", "description": "What it holds.\n\nMore about it."}
        }
    }));
    assert_eq!(
        *schema.smallest().unwrap(),
        json!({"a": "<>", "b": "<What it holds.>"})
    );
}

#[test]
fn a_fanned_schema_whose_leaf_has_a_long_whitespace_description_finishes_quickly() {
    let mut schema = fanned_const(0);
    schema["$defs"]["d5"] = json!({"type": "string", "description": " ".repeat(8 * 1024 * 1024)});
    let schema = compiled(schema);
    let started = std::time::Instant::now();
    assert_eq!(schema.smallest(), None);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_ref_longer_than_1024_bytes_or_nesting_past_32_has_no_smallest_input() {
    let named = "r".repeat(1_025);
    let long = compiled(json!({
        "type": "object",
        "required": ["a"],
        "properties": {"a": {"$ref": format!("#/$defs/{named}")}},
        "$defs": {named: {"type": "string"}}
    }));
    assert_eq!(long.smallest(), None);
    let nested = |levels: usize| {
        let mut deep = json!({"type": "string"});
        for _ in 0..levels {
            deep = json!({"type": "array", "minItems": 1, "items": deep});
        }
        compiled(json!({"type": "object", "required": ["a"], "properties": {"a": deep}}))
    };
    assert_eq!(nested(40).smallest(), None);
    let shallow = nested(2);
    assert_eq!(*shallow.smallest().unwrap(), json!({"a": [["<a>"]]}));
}

/// A schema whose property `a` takes the `type` list `kinds` through a
/// `$ref` to `x-kinds`, a key the meta-schema does not check, so the
/// compiler takes a list of any length there.
fn typed_through_a_ref(kinds: &[Value]) -> Value {
    json!({
        "type": "object",
        "required": ["a"],
        "properties": {"a": {"$ref": "#/x-kinds"}},
        "x-kinds": {"type": kinds}
    })
}

#[test]
fn the_compiler_refuses_a_type_list_longer_than_the_json_types_where_it_checks_one() {
    let mut kinds = vec![json!("null"); 8];
    kinds.push(json!("string"));
    let checked = json!({"type": "object", "properties": {"a": {"type": kinds}}});
    assert!(Schema::compile(checked).is_err());
    assert!(Schema::compile(typed_through_a_ref(&kinds)).is_ok());
}

#[test]
fn the_smallest_input_reads_only_the_first_8_entries_of_a_type_list() {
    // Past the eighth entry the list names a string, which the walk never
    // reads, so `a` holds null.
    let mut kinds = vec![json!("null"); 8];
    kinds.push(json!("string"));
    let schema = compiled(typed_through_a_ref(&kinds));
    assert_eq!(*schema.smallest().unwrap(), json!({"a": null}));
    let short = compiled(typed_through_a_ref(&[json!("null"), json!("string")]));
    assert_eq!(*short.smallest().unwrap(), json!({"a": "<a>"}));
}

#[test]
fn a_required_name_past_the_budget_ends_the_walk_before_its_schema_is_visited() {
    let long = "n".repeat(super::MAX_PRINTED);
    let schema = |name: &str| {
        compiled(json!({
            "type": "object",
            "required": [name],
            "properties": {name: {
                "type": "object",
                "required": ["a"],
                "properties": {"a": {"type": "string"}}
            }}
        }))
    };
    // Only the root is visited: the name is counted, and fails the budget,
    // before the walk looks it up or visits its schema.
    assert_eq!(schema(&long).walked(), (None, 1, Vec::new()));
    let (built, visits, _) = schema("n").walked();
    assert_eq!(built, Some(json!({"n": {"a": "<a>"}})));
    assert_eq!(visits, 3);
}

#[test]
fn a_placeholder_reads_at_most_1501_characters_of_a_pattern_prefix() {
    let node = json!({"type": "string", "pattern": format!("^{}", "a".repeat(1024 * 1024))});
    let built = super::placeholder(node.as_object().unwrap(), Some("p"));
    let prefix = "a".repeat(super::MAX_PRINTED + 1);
    assert_eq!(built.shown, format!("{prefix}<p>"));
    assert_eq!(built.parts, ["p".to_owned(), prefix]);
}

#[test]
fn an_exclusive_minimum_of_the_largest_integer_has_no_smallest_input_and_still_refuses() {
    let schema = compiled(json!({
        "type": "object",
        "required": ["n"],
        "properties": {"n": {"type": "integer", "exclusiveMinimum": i64::MAX}}
    }));
    assert_eq!(schema.smallest(), None);
    let refused = schema.validate(&json!({"n": "x"})).unwrap_err();
    assert!(
        refused
            .to_string()
            .starts_with("fails its schema at \"/n\": "),
        "{refused}"
    );
    // Its twin one below the largest integer has a smallest input.
    let twin = compiled(json!({
        "type": "object",
        "required": ["n"],
        "properties": {"n": {"type": "integer", "exclusiveMinimum": i64::MAX - 1}}
    }));
    assert_eq!(twin.smallest(), Some(&json!({"n": i64::MAX})));
}

#[test]
fn each_placeholder_keeps_its_parts_without_brackets_and_a_scan_that_changes_one_masks_it() {
    let described = format!("Holds {} and more.", "word ".repeat(30));
    let schema = compiled(json!({
        "type": "object",
        "required": ["a", "b"],
        "properties": {
            "a": {"type": "string", "pattern": "^local_", "description": described},
            "b": {"type": "string", "description": "Short."}
        }
    }));
    let whole = described.split_whitespace().collect::<Vec<_>>().join(" ");
    let shown: String = whole.chars().take(79).chain(['…']).collect();
    assert_eq!(
        schema.smallest_placeholders(),
        [
            super::Placeholder {
                shown: format!("local_<{shown}>"),
                parts: vec![whole.clone(), "local_".to_owned()],
            },
            super::Placeholder {
                shown: "<Short.>".to_owned(),
                parts: vec!["Short.".to_owned()],
            },
        ]
    );
    let Err(crate::RecordError::Invalid { mut faults, .. }) = schema.validate(&json!({})) else {
        panic!("not refused");
    };
    let mut read = Vec::new();
    faults.texts(&mut |text| read.push(text.clone()));
    assert!(read.contains(&whole), "{read:?}");
    assert!(read.contains(&"Short.".to_owned()), "{read:?}");
    assert_eq!(
        faults.smallest,
        Some(json!({"a": format!("local_<{shown}>"), "b": "<Short.>"}))
    );
    faults.texts(&mut |text| {
        if text.contains("word word") {
            *text = "*".to_owned();
        }
    });
    assert_eq!(faults.smallest, Some(json!({"a": "<*>", "b": "<Short.>"})));
    // A part changed once keeps its change, so a second scan reads it as
    // changed already and changes nothing more.
    let mut again = Vec::new();
    faults.texts(&mut |text| again.push(text.clone()));
    assert!(again.contains(&"*".to_owned()), "{again:?}");
    assert!(!again.contains(&whole), "{again:?}");
}
