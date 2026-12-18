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
fn a_recursive_ref_or_a_false_schema_has_no_smallest_input_and_a_plain_ref_is_followed() {
    let recursive = compiled(json!({
        "$defs": {"node": {"type": "object", "required": ["child"], "properties": {"child": {"$ref": "#/$defs/node"}}}},
        "$ref": "#/$defs/node"
    }));
    assert_eq!(recursive.smallest(), None);
    let never = json!({"type": "object", "required": ["n"], "properties": {"n": false}});
    assert_eq!(compiled(never).smallest(), None);
    let plain = compiled(json!({
        "$defs": {"name": {"type": "string", "description": "A name."}},
        "type": "object",
        "required": ["name"],
        "properties": {"name": {"$ref": "#/$defs/name"}}
    }));
    assert_eq!(*plain.smallest().unwrap(), json!({"name": "<A name.>"}));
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

/// A schema whose `$defs` `d0` up to `d<levels - 1>` each require four
/// properties that `$ref` the next one, with no recursion, and whose last
/// is `leaf`: a walk that builds every required value builds 4^levels
/// leaves. `x` may also be a string, so `{"x": "a"}` passes.
fn fanned(levels: usize, leaf: Value) -> Value {
    let mut defs = serde_json::Map::new();
    for at in 0..levels {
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
    defs.insert(format!("d{levels}"), leaf);
    json!({
        "type": "object",
        "required": ["x"],
        "properties": {"x": {"anyOf": [{"$ref": "#/$defs/d0"}, {"type": "string"}]}},
        "$defs": defs
    })
}

/// Whether `schema` has no smallest input, found within a second.
fn none_quickly(schema: Value) -> bool {
    let schema = compiled(schema);
    let started = std::time::Instant::now();
    let none = schema.smallest().is_none() && schema.validate(&json!({"x": "a"})).is_ok();
    none && started.elapsed() < std::time::Duration::from_secs(1)
}

#[test]
fn a_schema_whose_required_refs_fan_out_has_no_smallest_input_and_its_shallow_twin_has_one() {
    assert!(none_quickly(fanned(14, json!({"type": "object"}))));
    // Copies of a large `const`, or of a long blank description, pass the
    // printed budget.
    assert!(none_quickly(fanned(
        5,
        json!({"const": "k".repeat(256 * 1024)})
    )));
    let blank = json!({"type": "string", "description": " ".repeat(8 * 1024 * 1024)});
    assert!(none_quickly(fanned(5, blank)));
    // Two levels of the same fan-out build 21 values, within the budget.
    let shallow = compiled(fanned(2, json!({"type": "object"})));
    let smallest = shallow.smallest().expect("a shallow fan-out has one");
    assert_eq!(smallest["x"]["a"]["b"], json!({}));
    // A single const that prints past the refusal's budget gives none
    // either, and a short one is the smallest input.
    let constant = |text: String| {
        compiled(json!({"type": "object", "required": ["a"], "properties": {"a": {"const": text}}}))
    };
    assert_eq!(constant("k".repeat(2_000)).smallest(), None);
    assert_eq!(
        constant("k".to_owned()).smallest(),
        Some(&json!({"a": "k"}))
    );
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
/// compiler takes a list of any length there, where it refuses one longer
/// than the JSON types under `properties`.
fn typed_through_a_ref(kinds: &[Value]) -> Value {
    json!({
        "type": "object",
        "required": ["a"],
        "properties": {"a": {"$ref": "#/x-kinds"}},
        "x-kinds": {"type": kinds}
    })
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
    assert_eq!(schema(&long).walked(), (None, 1));
    let (built, visits) = schema("n").walked();
    assert_eq!(built, Some(json!({"n": {"a": "<a>"}})));
    assert_eq!(visits, 3);
}

#[test]
fn a_placeholder_reads_at_most_1501_characters_of_a_pattern_prefix() {
    let node = json!({"type": "string", "pattern": format!("^{}", "a".repeat(1024 * 1024))});
    let built = super::placeholder(node.as_object().unwrap(), Some("p")).unwrap();
    let prefix = "a".repeat(super::MAX_PRINTED + 1);
    assert_eq!(built, format!("{prefix}<p>"));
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

/// A schema whose one required property `a` has `property`'s schema.
fn holding(property: &Value) -> Schema {
    compiled(json!({"type": "object", "required": ["a"], "properties": {"a": property}}))
}

#[test]
fn a_placeholder_that_fails_a_type_rule_gives_no_smallest_input() {
    // `0` passes this one, but no string does, so the placeholder the walk
    // builds is no start for the caller.
    let integer_too =
        holding(&json!({"type": ["string", "integer"], "allOf": [{"type": "integer"}]}));
    assert_eq!(integer_too.smallest(), None);
    assert!(integer_too.validate(&json!({"a": 0})).is_ok());
    // No value passes these two.
    let string_and_integer = holding(&json!({"type": "string", "allOf": [{"type": "integer"}]}));
    assert_eq!(string_and_integer.smallest(), None);
    let string_and_not = holding(&json!({"type": "string", "not": {"type": "string"}}));
    assert_eq!(string_and_not.smallest(), None);
    // A free string still has a placeholder.
    let free = holding(&json!({"type": "string"}));
    assert_eq!(free.smallest(), Some(&json!({"a": "<a>"})));
}

#[test]
fn string_lengths_that_no_placeholder_fits_give_no_smallest_input_and_a_tight_one_is_cut() {
    for rules in [
        json!({"type": "string", "maxLength": 0}),
        json!({"type": "string", "maxLength": 1}),
        json!({"type": "string", "minLength": 5, "maxLength": 2}),
        json!({"type": "string", "pattern": "^local_", "maxLength": 7}),
    ] {
        assert_eq!(holding(&rules).smallest(), None, "{rules}");
    }
    // A placeholder longer than `maxLength` is cut to fit it.
    let tight = holding(&json!({
        "type": "string",
        "description": "What the task is, in a line.",
        "maxLength": 10
    }));
    assert_eq!(tight.smallest(), Some(&json!({"a": "<What th…>"})));
    let prefixed = holding(&json!({"type": "string", "pattern": "^local_", "maxLength": 8}));
    assert_eq!(prefixed.smallest(), Some(&json!({"a": "local_<>"})));
}
