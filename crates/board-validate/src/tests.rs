use board_model::LogicalPath;
use serde_json::json;

use super::*;

fn compile_code(schema: Value) -> Code {
    Schema::compile(schema).unwrap_err().code()
}

fn task_schema() -> Schema {
    Schema::compile(json!({
        "type": "object",
        "required": ["title"],
        "properties": {
            "title": {"type": "string"},
            "parent": {"type": "string", "format": "board-ref", "x-board-type": "lr/project/v1"}
        }
    }))
    .unwrap()
}

fn path(text: &str) -> LogicalPath {
    text.parse().unwrap()
}

#[test]
fn a_schema_must_be_json_schema_2020_12() {
    assert!(Schema::compile(json!({"$schema": DRAFT_2020_12, "type": "object"})).is_ok());
    assert!(Schema::compile(json!({"type": "object"})).is_ok());
    let older = json!({"$schema": "http://json-schema.org/draft-07/schema#", "type": "object"});
    assert_eq!(compile_code(older), Code::SchemaInvalid);
}

#[test]
fn a_schema_that_does_not_compile_is_invalid() {
    assert!(Schema::compile(json!({"type": "string"})).is_ok());
    assert_eq!(compile_code(json!({"type": 5})), Code::SchemaInvalid);
}

#[test]
fn x_board_type_must_name_record_types() {
    assert!(Schema::compile(json!({"x-board-type": "lr/task/v1"})).is_ok());
    assert!(
        Schema::compile(json!({"properties": {"a": {"x-board-type": ["lr/a/v1", "lr/b/v2"]}}}))
            .is_ok()
    );
    for bad in [json!("task"), json!(["lr/a/v1", 1]), json!(7)] {
        let schema = json!({"properties": {"a": {"x-board-type": bad}}});
        assert_eq!(compile_code(schema), Code::SchemaInvalid, "{bad}");
    }
}

#[test]
fn a_schema_never_fetches_a_remote_ref() {
    let local = json!({"$defs": {"t": {"type": "string"}}, "$ref": "#/$defs/t"});
    assert!(Schema::compile(local).is_ok());
    for remote in [
        json!({"$ref": "https://example.com/schema.json"}),
        json!({"$ref": "file:///etc/schema.json"}),
    ] {
        assert_eq!(
            compile_code(remote.clone()),
            Code::SchemaInvalid,
            "{remote}"
        );
    }
}

#[test]
fn patterns_run_on_a_linear_time_engine() {
    let linear = json!({"type": "string", "pattern": "^(a+)+$"});
    let schema = Schema::compile(linear).unwrap();
    // A backtracking engine takes exponential time on this; a linear one
    // answers at once.
    let attack = format!("{}b", "a".repeat(10_000));
    assert!(schema.validate(&json!(attack)).is_err());
    // Look-around needs backtracking, which the linear engine refuses.
    assert_eq!(
        compile_code(json!({"pattern": "^(?=a)a$"})),
        Code::SchemaInvalid
    );
}

#[test]
fn a_record_that_fails_its_schema_names_where() {
    let schema = task_schema();
    assert!(schema.validate(&json!({"title": "t"})).is_ok());
    let error = schema.validate(&json!({"title": 1})).unwrap_err();
    assert_eq!(error.code(), Code::RecordInvalid);
    assert!(matches!(error, RecordError::Invalid { ref pointer, .. } if pointer == "/title"));
    assert_eq!(
        error.fields(),
        Fields {
            pointer: Some("/title".to_owned()),
            ..Fields::default()
        }
    );
}

/// A schema built into Board, compiled when first used, admits, refuses,
/// lists and counts as the same schema compiled at once.
#[test]
fn a_schema_compiled_later_answers_as_one_compiled_at_once() {
    let now = task_schema();
    let later = Schema::later(now.document().clone()).unwrap();
    assert_eq!(later.document(), now.document());
    for record in [
        json!({"title": "t"}),
        json!({"title": 5}),
        json!({"parent": 1}),
        json!({"title": "t", "parent": "projects/p"}),
        json!({"title": "t", "extra": true}),
    ] {
        let reason = |schema: &Schema| schema.validate(&record).map_err(|error| error.reason());
        assert_eq!(reason(&later), reason(&now), "{record}");
        let listed = |schema: &Schema| schema.listed(&record).map_err(|error| error.lines());
        assert_eq!(listed(&later), listed(&now), "{record}");
        assert_eq!(later.failures(&record), now.failures(&record), "{record}");
        assert_eq!(
            later.unexpected(&record),
            now.unexpected(&record),
            "{record}"
        );
    }
    assert_eq!(later.smallest(), now.smallest());
}

/// A schema built into Board that does not compile is a broken build, which
/// Board's tests find; Board stops at its first use.
#[test]
#[should_panic(expected = "tests compile it")]
fn a_schema_compiled_later_that_does_not_compile_stops_at_its_first_use() {
    let broken = Schema::later(json!({"type": 5})).unwrap();
    let _ = broken.validate(&json!({}));
}

/// The first use runs every check [`Schema::compile`] runs, such as the
/// record types `x-board-type` names, and not only the validator's build.
#[test]
#[should_panic(expected = "tests compile it")]
fn a_schema_compiled_later_is_checked_as_compile_checks_it() {
    let property = json!({"type": "string", "x-board-type": "not a type"});
    let document = json!({"type": "object", "properties": {"p": property}});
    assert!(Schema::compile_document(document.clone()).is_ok());
    let unchecked = Schema::later(document).unwrap();
    let _ = unchecked.validate(&json!({}));
}

#[test]
fn a_failure_says_why_in_at_most_200_characters_and_counts_every_failure() {
    let schema = task_schema();
    let valid = json!({"title": "t"});
    assert!(schema.validate(&valid).is_ok());
    assert_eq!(schema.failures(&valid), 0);
    let wrong = json!({"title": 5});
    assert_eq!(
        schema.validate(&wrong).unwrap_err().reason(),
        r#"fails its schema at "/title": 5 is not of type "string""#
    );
    assert_eq!(schema.failures(&wrong), 1);
    let long = json!({"title": ["x".repeat(300)]});
    assert_eq!(
        schema.validate(&long).unwrap_err().reason(),
        r#"fails its schema at "/title": it is an array of 1 items; give a string"#
    );
    assert_eq!(schema.failures(&json!({"parent": 1})), 2);
    let malformed = json!({"title": "t", "parent": "projects/p"});
    assert_eq!(
        schema.validate(&malformed).unwrap_err().reason(),
        r#"holds a reference at "/parent": "projects/p" is not a logical path"#
    );
}

#[test]
fn a_failure_reads_as_a_predicate_for_its_caller_to_give_a_subject() {
    let schema = task_schema();
    assert!(
        schema
            .validate(&json!({"title": "t", "parent": "/p"}))
            .is_ok()
    );
    for (record, message) in [
        (
            json!({"title": 5}),
            r#"fails its schema at "/title": 5 is not of type "string""#,
        ),
        (
            json!({}),
            r#"fails its schema at its root: "title" is a required property"#,
        ),
        (
            json!({"title": "t", "parent": "projects/p"}),
            r#"holds a reference at "/parent": "projects/p" is not a logical path"#,
        ),
    ] {
        assert_eq!(
            schema.validate(&record).unwrap_err().to_string(),
            message,
            "{record}"
        );
    }
}

#[test]
fn a_string_that_fails_another_format_is_invalid_and_not_a_malformed_reference() {
    let schema = Schema::compile(json!({
        "type": "object",
        "properties": {"due": {"type": "string", "format": "date"}},
    }))
    .unwrap();
    assert!(schema.validate(&json!({"due": "2026-01-01"})).is_ok());
    let error = schema.validate(&json!({"due": "2026-13-01"})).unwrap_err();
    assert_eq!(error.code(), Code::RecordInvalid);
}

/// The shapes lint treats `x-board-prose` as an annotation, so a plugin
/// input that gains it admits what it did.
#[test]
fn a_prose_mark_admits_every_string_and_a_min_length_beside_it_still_refuses_an_empty_one() {
    let marked = Schema::compile(json!({
        "type": "object",
        "properties": {"note": {"type": "string", "x-board-prose": true}},
    }))
    .unwrap();
    assert!(marked.validate(&json!({"note": ""})).is_ok());
    let bounded = Schema::compile(json!({
        "type": "object",
        "properties": {"note": {"type": "string", "minLength": 1, "x-board-prose": true}},
    }))
    .unwrap();
    assert!(bounded.validate(&json!({"note": "a"})).is_ok());
    let error = bounded.validate(&json!({"note": ""})).unwrap_err();
    assert_eq!(error.code(), Code::RecordInvalid);
}

#[test]
fn the_first_failure_in_sorted_order_is_reported() {
    let schema = Schema::compile(json!({
        "properties": {"a": {"type": "string"}, "b": {"type": "string"}, "c": {"type": "string"}}
    }))
    .unwrap();
    for _ in 0..3 {
        let error = schema
            .validate(&json!({"c": 1, "a": 1, "b": 1}))
            .unwrap_err();
        assert!(matches!(error, RecordError::Invalid { ref pointer, .. } if pointer == "/a"));
    }
}

#[test]
fn a_reference_that_is_not_a_logical_path_is_malformed() {
    let schema = task_schema();
    assert!(
        schema
            .validate(&json!({"title": "t", "parent": "/projects/p"}))
            .is_ok()
    );
    let error = schema
        .validate(&json!({"title": "t", "parent": "projects/p"}))
        .unwrap_err();
    assert_eq!(error.code(), Code::RefMalformed);
    assert!(
        matches!(error, RecordError::MalformedReference { ref pointer, ref value } if pointer == "/parent" && *value == json!("projects/p"))
    );
    assert_eq!(
        error.fields(),
        Fields {
            pointer: Some("/parent".to_owned()),
            ..Fields::default()
        }
    );
}

#[test]
fn a_malformed_reference_names_its_value_as_json_whatever_its_type() {
    for (value, message) in [
        (
            json!("a//b"),
            r#"holds a reference at "/see": "a//b" is not a logical path"#,
        ),
        (
            json!(5),
            r#"holds a reference at "/see": 5 is not a logical path"#,
        ),
        (
            json!(["a"]),
            r#"holds a reference at "/see": ["a"] is not a logical path"#,
        ),
    ] {
        let error = RecordError::MalformedReference {
            pointer: "/see".to_owned(),
            value,
        };
        assert_eq!(error.to_string(), message);
    }
}

#[test]
fn references_carry_their_pointer_path_and_accepted_types() {
    let schema = task_schema();
    let references = schema.references(&json!({"title": "t", "parent": "/projects/p"}));
    assert_eq!(
        references,
        [Reference {
            pointer: "/parent".to_owned(),
            path: path("/projects/p"),
            accepts: Some(vec!["lr/project/v1".parse().unwrap()]),
            local: false,
        }]
    );
    assert_eq!(schema.references(&json!({"title": "t"})), Vec::new());
}

#[test]
fn a_reference_whose_schema_says_x_board_local_is_marked_local_and_its_neighbour_is_not() {
    let schema = Schema::compile(json!({
        "type": "object",
        "properties": {
            "refs": {"type": "array", "items": {"type": "string", "format": "board-ref", "x-board-local": true}},
            "brief": {"type": "string", "format": "board-ref"}
        }
    }))
    .unwrap();
    let found = schema.references(&json!({"refs": ["/a"], "brief": "/b"}));
    let local: Vec<(&str, bool)> = (found.iter())
        .map(|reference| (reference.pointer.as_str(), reference.local))
        .collect();
    assert_eq!(local, [("/brief", false), ("/refs/0", true)]);
}

#[test]
fn a_reference_with_a_fragment_names_the_path_before_it_and_its_twin_without_one_is_unchanged() {
    let schema = task_schema();
    let parent = |value: &str| schema.references(&json!({"title": "t", "parent": value}));
    let found = |value: &str| {
        vec![Reference {
            pointer: "/parent".to_owned(),
            path: path(value),
            accepts: Some(vec!["lr/project/v1".parse().unwrap()]),
            local: false,
        }]
    };
    let anchored = json!({"title": "t", "parent": "/changes/x#design-conformance"});
    assert!(schema.validate(&anchored).is_ok());
    assert_eq!(parent("/changes/x#design-conformance"), found("/changes/x"));
    assert_eq!(parent("/changes/x"), found("/changes/x"));
    for bare in ["#x", "/#x", "changes/x#y", "/a//b#y"] {
        let error = schema
            .validate(&json!({"title": "t", "parent": bare}))
            .unwrap_err();
        assert_eq!(error.code(), Code::RefMalformed, "{bare}");
        assert_eq!(parent(bare), Vec::new(), "{bare}");
    }
}

#[test]
fn references_are_found_through_the_searched_keywords_in_document_order() {
    let reference = json!({"type": "string", "format": "board-ref"});
    let schema = Schema::compile(json!({
        "$defs": {"ref": reference},
        "properties": {
            "direct": reference,
            "list": {"items": {"$ref": "#/$defs/ref"}},
            "pair": {"prefixItems": [reference, {"type": "string"}]},
            "map": {"patternProperties": {"^r-": reference}, "additionalProperties": {"$ref": "#/$defs/ref"}},
            "both": {"allOf": [reference]}
        }
    }))
    .unwrap();
    let record = json!({
        "direct": "/d",
        "list": ["/l0", "/l1", "/l2", "/l3", "/l4", "/l5", "/l6", "/l7", "/l8", "/l9", "/l10"],
        "pair": ["/p", "/not-a-reference"],
        "map": {"r-x": "/rx", "other": "/o"},
        "both": "/b"
    });
    assert!(schema.validate(&record).is_ok());
    let found: Vec<String> = schema
        .references(&record)
        .into_iter()
        .map(|reference| reference.pointer)
        .collect();
    let mut expected = vec!["/both".to_owned(), "/direct".to_owned()];
    expected.extend((0..=10).map(|index| format!("/list/{index}")));
    expected.extend(["/map/other", "/map/r-x", "/pair/0"].map(str::to_owned));
    assert_eq!(found, expected);
}

/// A schema with a reference under `keyword`, and its twin with the
/// reference under `allOf`, or behind a `$ref` for `$dynamicRef`.
fn placed(keyword: &str) -> (Value, Value) {
    let reference = json!({"type": "string", "format": "board-ref"});
    let hidden = match keyword {
        "anyOf" | "oneOf" => json!({keyword: [reference, {"type": "null"}]}),
        "dependentSchemas" => json!({"dependentSchemas": {"a": {"properties": {"r": reference}}}}),
        "$dynamicRef" => json!({"$dynamicRef": "#/$defs/reference"}),
        _ => json!({keyword: reference}),
    };
    let searched = if keyword == "$dynamicRef" {
        json!({"$ref": "#/$defs/reference"})
    } else {
        json!({"allOf": [reference]})
    };
    let defs = json!({"reference": reference});
    (
        json!({"$defs": defs, "properties": {"r": hidden}}),
        json!({"$defs": defs, "properties": {"r": searched}}),
    )
}

#[test]
fn a_reference_under_a_keyword_board_never_searches_is_refused_and_its_searched_twin_admitted() {
    for keyword in [
        "anyOf",
        "oneOf",
        "not",
        "if",
        "then",
        "else",
        "dependentSchemas",
        "contains",
        "propertyNames",
        "unevaluatedItems",
        "unevaluatedProperties",
        "$dynamicRef",
    ] {
        let (hidden, searched) = placed(keyword);
        let refused = Schema::compile(hidden).unwrap_err();
        assert!(
            matches!(refused, SchemaError::HiddenReference { keyword: named } if named == keyword),
            "{keyword}: {refused}"
        );
        assert_eq!(refused.code(), Code::SchemaInvalid);
        let schema = Schema::compile(searched).unwrap();
        assert_eq!(schema.references(&json!({"r": "/x"})).len(), 1, "{keyword}");
    }
}

#[test]
fn a_keyword_holding_the_wrong_shape_is_refused_by_the_compile_and_never_searched_for_references() {
    let reference = json!({"type": "string", "format": "board-ref"});
    for (keyword, misshapen, shaped) in [
        ("anyOf", reference.clone(), json!([{"type": "string"}])),
        ("not", json!([reference]), json!({"type": "string"})),
    ] {
        let refused = Schema::compile(json!({"properties": {"r": {keyword: misshapen}}}));
        let refused = refused.unwrap_err();
        assert!(
            matches!(refused, SchemaError::Compile { .. }),
            "{keyword}: {refused}"
        );
        Schema::compile(json!({"properties": {"r": {keyword: shaped}}})).unwrap();
    }
}

#[test]
fn a_reference_reached_through_a_ref_under_any_of_is_refused_and_the_bare_ref_admitted() {
    let defs = json!({"S": {"properties": {"r": {"type": "string", "format": "board-ref"}}}});
    let nullable = json!({
        "$defs": defs,
        "properties": {"s": {"anyOf": [{"$ref": "#/$defs/S"}, {"type": "null"}]}}
    });
    let refused = Schema::compile(nullable).unwrap_err();
    assert!(
        matches!(refused, SchemaError::HiddenReference { keyword: "anyOf" }),
        "{refused}"
    );
    let bare = Schema::compile(json!({"$defs": defs, "properties": {"s": {"$ref": "#/$defs/S"}}}))
        .unwrap();
    assert_eq!(bare.references(&json!({"s": {"r": "/x"}})).len(), 1);
}

#[test]
fn a_ref_cycle_under_any_of_ends_and_is_refused_and_its_bare_twin_admitted() {
    let defs = json!({"L": {"properties": {
        "next": {"$ref": "#/$defs/L"},
        "r": {"type": "string", "format": "board-ref"}
    }}});
    let hidden = json!({"$defs": defs, "properties": {"l": {"anyOf": [{"$ref": "#/$defs/L"}]}}});
    assert!(matches!(
        Schema::compile(hidden).unwrap_err(),
        SchemaError::HiddenReference { keyword: "anyOf" }
    ));
    let bare = Schema::compile(json!({"$defs": defs, "properties": {"l": {"$ref": "#/$defs/L"}}}))
        .unwrap();
    let record = json!({"l": {"r": "/a", "next": {"r": "/b"}}});
    assert_eq!(bare.references(&record).len(), 2);
}

#[test]
fn a_property_named_like_a_keyword_may_hold_a_reference() {
    let reference = json!({"type": "string", "format": "board-ref"});
    let schema =
        Schema::compile(json!({"properties": {"anyOf": reference, "if": reference}})).unwrap();
    assert_eq!(
        schema.references(&json!({"anyOf": "/a", "if": "/b"})).len(),
        2
    );
}

#[test]
fn a_ref_cycle_in_a_schema_ends() {
    let schema = Schema::compile(json!({
        "$defs": {"loop": {"allOf": [{"$ref": "#/$defs/loop"}]}},
        "$ref": "#/$defs/loop"
    }))
    .unwrap();
    assert_eq!(schema.references(&json!({"a": "/x"})), Vec::new());
}

#[test]
fn a_schema_whose_branches_multiply_without_bound_is_refused_at_compile() {
    let exploding = json!({"allOf": [{"$ref": "#"}, {"$ref": "#"}]});
    assert_eq!(compile_code(exploding), Code::SchemaInvalid);
    let nested = json!({"properties": {"a": {"allOf": [{"$ref": "#/properties/a"}, {"$ref": "#/properties/a"}]}}});
    assert_eq!(compile_code(nested), Code::SchemaInvalid);
}

#[test]
fn a_deep_but_linear_schema_is_admitted() {
    // A chain of 30 `$defs`, each a `$ref` to the next, ending in a reference.
    let mut defs = serde_json::Map::new();
    for index in 0..30 {
        defs.insert(
            format!("d{index}"),
            json!({"$ref": format!("#/$defs/d{}", index + 1)}),
        );
    }
    defs.insert(
        "d30".to_owned(),
        json!({"type": "string", "format": "board-ref"}),
    );
    let chain =
        Schema::compile(json!({"$defs": defs, "properties": {"r": {"$ref": "#/$defs/d0"}}}))
            .unwrap();
    let record = json!({"r": "/x"});
    assert!(chain.validate(&record).is_ok());
    assert_eq!(chain.references(&record).len(), 1);
    // Wide but flat: 200 branches, each a leaf.
    let wide: Vec<Value> = (0..200).map(|_| json!({"type": "object"})).collect();
    assert!(Schema::compile(json!({"allOf": wide})).is_ok());
}

/// A schema whose `$defs` chain `depth` levels deep, each level applying the
/// next through `level`.
fn nested(depth: usize, level: Level) -> Value {
    let mut defs = serde_json::Map::new();
    for index in 0..depth {
        defs.insert(
            format!("d{index}"),
            level(json!({"$ref": format!("#/$defs/d{}", index + 1)})),
        );
    }
    defs.insert(format!("d{depth}"), json!({"type": "string"}));
    json!({"$defs": defs, "properties": {"r": {"$ref": "#/$defs/d0"}}})
}

/// Turns a `$ref` to the next level into one level's keywords.
type Level = fn(Value) -> Value;

const LEVELS: [(&str, Level); 6] = [
    ("oneOf", |next| json!({"oneOf": [next, next]})),
    ("anyOf", |next| json!({"anyOf": [next, next]})),
    (
        "if/then/else",
        |next| json!({"if": next, "then": next, "else": next}),
    ),
    (
        "not",
        |next| json!({"allOf": [{"not": next}, {"not": {"not": next}}]}),
    ),
    (
        "dependentSchemas",
        |next| json!({"dependentSchemas": {"a": next, "b": next}}),
    ),
    ("$dynamicRef", |next| {
        let target = next["$ref"].clone();
        json!({"anyOf": [{"$dynamicRef": target}, next]})
    }),
];

#[test]
fn branches_multiplying_through_any_in_place_keyword_are_refused_and_a_shallow_twin_admitted() {
    for (keyword, level) in LEVELS {
        assert_eq!(
            compile_code(nested(16, level)),
            Code::SchemaInvalid,
            "{keyword}"
        );
        assert!(Schema::compile(nested(3, level)).is_ok(), "{keyword}");
    }
}

#[test]
fn a_document_schema_past_the_expansion_limit_compiles_as_a_document_and_not_as_a_record_schema() {
    let deep = nested(16, LEVELS[1].1);
    assert_eq!(compile_code(deep.clone()), Code::SchemaInvalid);
    let document = Schema::compile_document(deep).unwrap();
    assert!(document.validate(&json!({"r": "a"})).is_ok());
    assert!(document.validate(&json!({"r": 1})).is_err());
    let older = json!({"$schema": "http://json-schema.org/draft-07/schema#", "type": "object"});
    assert_eq!(
        Schema::compile_document(older).unwrap_err().code(),
        Code::SchemaInvalid
    );
}

#[test]
fn refusing_an_exploding_schema_stops_after_the_bound_at_each_start() {
    for (keyword, level) in LEVELS {
        let schema = nested(22, level);
        let mut count = 0;
        assert!(
            !references::within_expansion(&schema, &schema["$defs"]["d0"], 0, &mut count),
            "{keyword}"
        );
        assert_eq!(count, references::MAX_EXPANSION + 1, "{keyword}");
        let schema = nested(3, level);
        let mut count = 0;
        assert!(references::within_expansion(
            &schema,
            &schema["$defs"]["d0"],
            0,
            &mut count
        ));
        assert!(count <= references::MAX_EXPANSION, "{keyword}: {count}");
    }
}

#[test]
fn a_reference_that_is_not_a_json_pointer_is_refused_and_a_pointer_twin_admitted() {
    let anchored = json!({
        "$defs": {"leaf": {"$anchor": "leaf", "type": "string"}},
        "properties": {"r": {"$ref": "#leaf"}}
    });
    assert_eq!(compile_code(anchored), Code::SchemaInvalid);
    let pointed = json!({
        "$defs": {"leaf": {"$anchor": "leaf", "type": "string"}},
        "properties": {"r": {"$ref": "#/$defs/leaf"}}
    });
    assert!(Schema::compile(pointed).is_ok());
}

/// [`nested`], reached from `r` through `hops` single-`$ref` steps.
fn behind_hops(depth: usize, hops: usize) -> Value {
    let mut schema = nested(depth, LEVELS[0].1);
    for index in 0..hops {
        let next = if index + 1 == hops {
            "#/$defs/d0".to_owned()
        } else {
            format!("#/$defs/h{}", index + 1)
        };
        schema["$defs"][format!("h{index}")] = json!({"$ref": next});
    }
    schema["properties"]["r"] = json!({"$ref": "#/$defs/h0"});
    schema
}

#[test]
fn a_ladder_past_the_ref_limit_is_still_refused_from_its_own_start_and_a_shallow_twin_admitted() {
    let hops = 33;
    let deep = behind_hops(22, hops);
    // From `r`, the search gives up following `$ref`s before the ladder, so
    // only starting at every subschema finds it.
    let mut count = 0;
    assert!(references::within_expansion(
        &deep,
        &deep["properties"]["r"],
        0,
        &mut count
    ));
    assert_eq!(compile_code(deep), Code::SchemaInvalid);
    assert!(Schema::compile(behind_hops(3, hops)).is_ok());
}

#[test]
fn a_key_a_pattern_matches_only_under_rust_rules_is_no_reference_and_its_ascii_twin_is() {
    let schema = Schema::compile(json!({
        "patternProperties": {"^\\d+$": {"type": "string", "format": "board-ref"}}
    }))
    .unwrap();
    for (key, marked) in [("3", true), ("٣", false)] {
        let pointers: Vec<String> = schema
            .references(&json!({key: "/x"}))
            .into_iter()
            .map(|reference| reference.pointer)
            .collect();
        let expected: Vec<String> = if marked {
            vec![format!("/{key}")]
        } else {
            Vec::new()
        };
        assert_eq!(pointers, expected, "{key}");
        // The validator agrees: only a marked key's value must be a path.
        let checked = schema.validate(&json!({key: "not a path!"})).is_err();
        assert_eq!(checked, marked, "{key}");
    }
}

/// A listed refusal as text prints it: its first line, then each line
/// after it two spaces in.
fn printed(error: &RecordError) -> String {
    let (first, rest) = error.lines();
    rest.iter()
        .fold(first, |text, line| format!("{text}\n  {line}"))
}

/// A task schema whose fields say what they hold, as a plugin's do.
fn described_task() -> Schema {
    Schema::compile(json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["$type", "title", "status"],
        "properties": {
            "$type": {"const": "tasks/task/v3"},
            "title": {"type": "string", "description": "What the task is, in a line."},
            "status": {"enum": ["open", "done", "dropped"]},
            "refs": {"type": "array", "items": {"type": "string"}}
        }
    }))
    .unwrap()
}

/// The faults `schema` lists for `record`, by pointer and fix.
fn fixes(schema: Value, record: &Value) -> Vec<(String, String)> {
    let error = Schema::compile(schema).unwrap().listed(record).unwrap_err();
    let RecordError::Invalid {
        faults: Some(faults),
        ..
    } = error
    else {
        panic!("{error}");
    };
    (faults.listed.into_iter())
        .map(|fault| (fault.pointer, fault.fix))
        .collect()
}

#[test]
fn three_faults_are_listed_in_path_order_each_with_how_to_fix_it() {
    let schema = described_task();
    let record = json!({"$type": "tasks/task/v3", "title": 42, "status": "doing", "priority": 1});
    let error = schema.listed(&record).unwrap_err();
    assert_eq!(error.code(), Code::RecordInvalid);
    assert_eq!(
        printed(&error),
        "fails its schema in 3 places:\n  \
         at its root: drop \"priority\"; tasks/task/v3 takes \"$type\", \"refs\", \"status\", \"title\"\n  \
         at \"/status\": \"doing\" is not allowed; use one of \"open\", \"done\", \"dropped\"\n  \
         at \"/title\": 42 is an integer; give a string: What the task is, in a line."
    );
    // JSON keeps the first fault's pointer and adds each fault.
    let fields = error.fields();
    assert_eq!(fields.pointer.as_deref(), Some(""));
    let pointers: Vec<&str> = (fields.faults.iter())
        .map(|fault| fault.pointer.as_str())
        .collect();
    assert_eq!(pointers, ["", "/status", "/title"]);
    assert_eq!(error.first().1, 2);
    // `validate`, which `board check` and the index read, says what main says.
    let checked = schema.validate(&record).unwrap_err();
    assert!(
        checked
            .to_string()
            .starts_with("fails its schema at its root: Additional properties are not allowed"),
        "{checked}"
    );
    assert_eq!(checked.fields().faults, []);
    // Its admitted twin.
    let fixed = json!({"$type": "tasks/task/v3", "title": "42", "status": "open"});
    assert!(schema.listed(&fixed).is_ok());
}

#[test]
fn one_fault_is_said_on_its_first_line() {
    let error = described_task()
        .listed(&json!({"$type": "tasks/task/v3", "title": "t", "status": "doing"}))
        .unwrap_err();
    assert_eq!(
        error.lines(),
        (
            "fails its schema at \"/status\": \"doing\" is not allowed; use one of \"open\", \"done\", \"dropped\"".to_owned(),
            Vec::new()
        )
    );
    assert_eq!(error.to_string(), error.lines().0);
}

#[test]
fn ten_faults_list_eight_and_count_ten() {
    let names: Vec<String> = (0..10).map(|n| format!("f{n}")).collect();
    let properties: serde_json::Map<String, Value> = (names.iter())
        .map(|name| (name.clone(), json!({"type": "string"})))
        .collect();
    let schema = Schema::compile(json!({"type": "object", "properties": properties})).unwrap();
    let record: serde_json::Map<String, Value> =
        names.iter().map(|name| (name.clone(), json!(1))).collect();
    let error = schema.listed(&Value::Object(record)).unwrap_err();
    let message = printed(&error);
    assert!(
        message.starts_with("fails its schema in 10 places:\n"),
        "{message}"
    );
    assert!(message.ends_with("\n  and 2 more"), "{message}");
    assert_eq!(error.fields().faults.len(), MAX_FAULTS);
    assert_eq!(
        error.to_string().matches("; at ").count() + 1,
        MAX_FAULTS,
        "{error}"
    );
}

#[test]
fn faults_that_would_pass_1500_characters_are_counted_and_not_listed() {
    let long = "d".repeat(400);
    let properties: serde_json::Map<String, Value> = (0..6)
        .map(|n| {
            (
                format!("f{n}"),
                json!({"type": "string", "description": long}),
            )
        })
        .collect();
    let schema = Schema::compile(json!({"type": "object", "properties": properties})).unwrap();
    let record: serde_json::Map<String, Value> =
        (0..6).map(|n| (format!("f{n}"), json!(1))).collect();
    let error = schema.listed(&Value::Object(record)).unwrap_err();
    let (first, rest) = error.lines();
    let length = first.chars().count()
        + rest
            .iter()
            .map(|line| 3 + line.chars().count())
            .sum::<usize>();
    assert!(length <= MAX_REFUSAL, "{length}");
    assert_eq!(rest.len(), 4, "{rest:?}");
    assert_eq!(rest.last().map(String::as_str), Some("and 3 more"));
}

#[test]
fn errors_that_many_subschemas_report_alike_are_one_fault_and_a_refusal_stays_quick() {
    // 250 identical branches under a recursive `$ref` make the validator
    // report the leaf string about 25,000 times.
    let branches = vec![json!({"type": "array"}); 250];
    let schema = Schema::compile(json!({
        "$ref": "#/$defs/n",
        "$defs": {"n": {"allOf": branches, "properties": {"a": {"$ref": "#/$defs/n"}}}}
    }))
    .unwrap();
    let mut record = json!("x".repeat(100_000));
    for _ in 0..100 {
        record = json!({"a": record});
    }
    let started = std::time::Instant::now();
    let error = schema.listed(&record).unwrap_err();
    let took = started.elapsed();
    let RecordError::Invalid {
        faults: Some(faults),
        ..
    } = &error
    else {
        panic!("{error}");
    };
    // One fault at each of the 101 places: the root and each `a`.
    assert_eq!((faults.listed.len(), faults.total), (MAX_FAULTS, 101));
    assert!(error.to_string().len() <= MAX_REFUSAL + 100, "{error}");
    assert!(took < std::time::Duration::from_secs(1), "{took:?}");
}

#[test]
fn a_fault_past_the_first_under_a_long_key_is_counted_and_not_listed() {
    let schema = Schema::compile(json!({
        "type": "object",
        "additionalProperties": {"type": "object", "additionalProperties": {"type": "string"}}
    }))
    .unwrap();
    let long = "K".repeat(MAX_REFUSAL + 1);
    let inner = json!({"a": 1, "b": 1, "c": 1});
    let found = |record: &Value| {
        let RecordError::Invalid {
            faults: Some(faults),
            ..
        } = schema.listed(record).unwrap_err()
        else {
            panic!("not invalid");
        };
        let pointers: Vec<String> = faults
            .listed
            .into_iter()
            .map(|fault| fault.pointer)
            .collect();
        (pointers, faults.total)
    };
    let (pointers, total) = found(&json!({ long.clone(): inner, "short": {"a": 1} }));
    assert_eq!(pointers, [format!("/{long}/a"), "/short/a".to_owned()]);
    assert_eq!(total, 4);
    // Its twin with a short key lists every fault.
    let (pointers, total) = found(&json!({"k": inner, "short": {"a": 1}}));
    assert_eq!((pointers.len(), total), (4, 4));
}

#[test]
fn two_patterns_at_one_pointer_are_two_faults() {
    let found = fixes(
        json!({"allOf": [{"pattern": "^a"}, {"pattern": "b$"}]}),
        &json!("x"),
    );
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found[0].1.contains("^a") && found[1].1.contains("b$"),
        "{found:?}"
    );
}

#[test]
fn two_enums_at_one_pointer_are_two_faults() {
    let found = fixes(
        json!({"allOf": [{"enum": ["a", "b"]}, {"enum": ["b", "c"]}]}),
        &json!("d"),
    );
    assert_eq!(
        found,
        [
            (
                String::new(),
                r#""d" is not allowed; use one of "a", "b""#.to_owned()
            ),
            (
                String::new(),
                r#""d" is not allowed; use one of "b", "c""#.to_owned()
            ),
        ]
    );
}

#[test]
fn two_consts_at_one_pointer_are_two_faults() {
    let found = fixes(
        json!({"allOf": [{"const": "a"}, {"const": "b"}]}),
        &json!("x"),
    );
    assert_eq!(
        found,
        [
            (String::new(), r#""x" is not allowed; use "a""#.to_owned()),
            (String::new(), r#""x" is not allowed; use "b""#.to_owned()),
        ]
    );
}

#[test]
fn two_equal_enums_or_consts_at_one_pointer_are_one_fault() {
    let found = fixes(
        json!({"allOf": [{"enum": ["a", "b"]}, {"enum": ["a", "b"]}]}),
        &json!("d"),
    );
    assert_eq!(
        found,
        [(
            String::new(),
            r#""d" is not allowed; use one of "a", "b""#.to_owned()
        )]
    );
    let found = fixes(
        json!({"allOf": [{"const": "a"}, {"const": "a"}]}),
        &json!("x"),
    );
    assert_eq!(
        found,
        [(String::new(), r#""x" is not allowed; use "a""#.to_owned())]
    );
}

#[test]
fn two_long_enums_that_differ_past_the_listed_options_are_one_fault_and_a_refusal_stays_quick() {
    let options = |tail: &str| -> Vec<Value> {
        (0..10_000)
            .map(|at| {
                // The first 64 options, more than a fault's fix sentence
                // prints, are alike.
                let differs = if at < 64 { "" } else { tail };
                json!(format!("{at:05}{differs}{}", "o".repeat(200)))
            })
            .collect()
    };
    let schema = Schema::compile(json!({
        "allOf": [{"enum": options("x")}, {"enum": options("y")}]
    }))
    .unwrap();
    let started = std::time::Instant::now();
    let error = schema.listed(&json!("d")).unwrap_err();
    let took = started.elapsed();
    let RecordError::Invalid {
        faults: Some(faults),
        ..
    } = &error
    else {
        panic!("{error}");
    };
    assert_eq!((faults.listed.len(), faults.total), (1, 1), "{error}");
    assert!(took < std::time::Duration::from_secs(1), "{took:?}");
}

#[test]
fn two_enums_whose_lists_differ_only_in_an_option_left_unprinted_are_one_fault() {
    let long = json!("l".repeat(1_400));
    let schema = json!({"allOf": [
        {"enum": [long.clone(), format!("a{}", "o".repeat(200))]},
        {"enum": [long, format!("b{}", "o".repeat(200))]},
    ]});
    let found = fixes(schema, &json!("d"));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].1.ends_with(" and 1 more"), "{found:?}");
}

#[test]
fn two_consts_too_long_to_print_are_one_fault_whatever_their_sizes() {
    let schema = json!({"allOf": [
        {"const": "a".repeat(2_000)},
        {"const": "b".repeat(2_001)},
    ]});
    let found = fixes(schema, &json!("x"));
    assert_eq!(found.len(), 1, "{found:?}");
}

#[test]
fn a_property_name_prints_quoted_and_escaped_on_one_line() {
    let schema = json!({
        "type": "object",
        "properties": {"o": {"type": "object", "properties": {"k": {}}, "additionalProperties": false}}
    });
    for (name, shown) in [
        ("a\nhelp: run x", r#""a\nhelp: run x""#),
        ("`; at \"/b\": fine`", r#""`; at \"/b\": fine`""#),
        ("a\u{202e}b", r#""a\u{202e}b""#),
    ] {
        let found = fixes(schema.clone(), &json!({"o": {name: 1}}));
        assert_eq!(
            found,
            [("/o".to_owned(), format!("drop {shown}; it takes \"k\""))]
        );
    }
    // A description's line break is escaped too.
    let found = fixes(
        json!({"properties": {"q": {"type": "string", "description": "one\ntwo"}}}),
        &json!({"q": 1}),
    );
    assert_eq!(found[0].1, r"1 is an integer; give a string: one\ntwo");
}

#[test]
fn a_nested_object_is_never_named_by_its_own_type() {
    let found = fixes(
        json!({
            "type": "object",
            "properties": {
                "$type": {"const": "t/n/v1"},
                "inner": {"type": "object", "additionalProperties": false, "properties": {"a": {}}}
            }
        }),
        &json!({"$type": "t/n/v1", "inner": {"$type": "tasks/task/v3", "a": 1, "title": "y"}}),
    );
    assert_eq!(
        found,
        [(
            "/inner".to_owned(),
            r#"drop "$type", "title"; it takes "a""#.to_owned()
        )]
    );
}

#[test]
fn an_unevaluated_property_fault_lists_the_properties_of_each_all_of_branch() {
    let found = fixes(
        json!({
            "type": "object",
            "allOf": [{"properties": {"a": {}}}, {"$ref": "#/$defs/d"}],
            "$defs": {"d": {"properties": {"d": {}}}},
            "properties": {"$type": {"const": "lr/u/v1"}, "b": {}},
            "unevaluatedProperties": false
        }),
        &json!({"$type": "lr/u/v1", "c": 1}),
    );
    assert_eq!(
        found[0].1,
        r#"drop "c"; lr/u/v1 takes "$type", "a", "b", "d""#
    );
}

#[test]
fn a_one_of_fault_names_the_properties_that_tell_its_branches_apart_or_says_none() {
    let found = fixes(
        json!({"oneOf": [
            {"type": "object", "required": ["kind", "path"], "properties": {"kind": {"const": "file"}}},
            {"type": "object", "required": ["kind", "url"], "properties": {"kind": {"const": "link"}}}
        ]}),
        &json!({"kind": "other"}),
    );
    assert_eq!(
        found[0].1,
        r#"matches none of the forms its schema allows; they differ in "kind", "path", "url""#
    );
    let found = fixes(
        json!({"oneOf": [{"type": "string"}, {"maxLength": 5}]}),
        &json!("abc"),
    );
    assert_eq!(found[0].1, "matches more than one form its schema allows");
}

#[test]
fn the_smallest_input_is_the_line_a_refusal_drops_first_past_its_budget() {
    let fault = |pointer: &str, fix: String| Fault {
        pointer: pointer.to_owned(),
        fix,
    };
    let mut faults = Faults {
        listed: vec![fault("/a", "x".repeat(720)), fault("/b", "y".repeat(720))],
        total: 2,
        smallest: Some(json!({"a": "<a>"})),
    };
    // Both fault lines fit in 1,500 characters; with the smallest input
    // they would not, so it goes and they stay.
    let (_, lines) = faults.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[1].starts_with("at \"/b\": y"), "{lines:?}");
    // Its twin with a short second fault keeps it as its last line.
    faults.listed[1].fix = "y".to_owned();
    let (_, lines) = faults.lines();
    assert_eq!(lines[2], r#"smallest input: {"a":"<a>"}"#);
    // A note goes before it on its own line, and on one line after "; ".
    let notes = ["dropped /c".to_owned()];
    assert_eq!(
        faults.lines_with(&notes).1[2..],
        ["dropped /c", lines[2].as_str()]
    );
    assert!((faults.said_with(&notes)).ends_with(r#"; dropped /c; smallest input: {"a":"<a>"}"#));
}

#[test]
fn a_record_refused_by_validate_or_listed_names_no_smallest_input_until_asked() {
    let schema = task_schema();
    let refused = schema.listed(&json!({"title": 1})).unwrap_err();
    assert_eq!(refused.lines().1, Vec::<String>::new());
    let named = refused.with_smallest(&schema);
    assert_eq!(named.lines().1, [r#"smallest input: {"title":"<title>"}"#]);
    let checked = schema.validate(&json!({"title": 1})).unwrap_err();
    assert!(
        !checked
            .with_smallest(&schema)
            .to_string()
            .contains("smallest")
    );
}

#[test]
fn a_put_s_smallest_input_names_the_record_s_type_when_its_schema_leaves_it_out() {
    let schema = task_schema();
    let refused = schema.listed(&json!({"title": 1})).unwrap_err();
    let named = refused.with_smallest_record(&schema, "lr/task/v1");
    assert_eq!(
        named.lines().1,
        [r#"smallest input: {"$type":"lr/task/v1","title":"<title>"}"#]
    );
    // A schema that fixes `$type` keeps its own value.
    let typed = Schema::compile(json!({
        "type": "object",
        "required": ["$type"],
        "properties": {"$type": {"const": "lr/job/v1"}}
    }))
    .unwrap();
    let refused = typed.listed(&json!({"$type": 1})).unwrap_err();
    let named = refused.with_smallest_record(&typed, "lr/job/v1");
    assert_eq!(
        named.lines().1,
        [r#"smallest input: {"$type":"lr/job/v1"}"#]
    );
}

/// A token-shaped value of 40 characters, made here so no file holds one.
fn token_shaped() -> String {
    let tail: String = (0..36_u8)
        .map(|at| char::from(b"aZ3kQ9mW2xR7tY5uP1oL8nB4vC6"[usize::from(at % 27)]))
        .collect();
    format!("{}{tail}", ["gh", "p_"].concat())
}

/// Whether `reason` holds any 8 characters of `value` in a row.
fn holds_part(reason: &str, value: &str) -> bool {
    let chars: Vec<char> = value.chars().collect();
    chars
        .windows(8)
        .any(|run| reason.contains(&run.iter().collect::<String>()))
}

#[test]
fn a_long_reason_never_holds_part_of_a_value_and_falls_back_by_type_and_size() {
    let schema = Schema::compile(json!({
        "type": "object",
        "properties": {"n": {"type": "integer"}}
    }))
    .unwrap();
    let token = token_shaped();
    // The token spans characters 195 to 235 of the whole message.
    let prefix = r#"fails its schema at "/n": ""#.chars().count();
    let value = format!("{}{token}", "x".repeat(195 - prefix));
    let error = schema.validate(&json!({"n": value})).unwrap_err();
    let whole = error.to_string();
    assert_eq!(whole.find(&token), Some(195), "{whole}");
    let reason = error.reason();
    assert!(!holds_part(&reason, &token), "{reason}");
    assert_eq!(
        reason,
        format!(
            r#"fails its schema at "/n": it is a string of {} bytes; give an integer"#,
            value.len()
        )
    );
    // Its twin with a short value keeps its reason whole.
    let error = schema.validate(&json!({"n": "short"})).unwrap_err();
    assert_eq!(
        error.reason(),
        r#"fails its schema at "/n": "short" is not of type "integer""#
    );
}

#[test]
fn a_reason_whose_place_is_too_long_gives_only_the_place_or_the_count() {
    let schema =
        Schema::compile(json!({"type": "object", "additionalProperties": {"type": "integer"}}))
            .unwrap();
    let token = token_shaped();
    let name = format!("{}{token}", "k".repeat(150));
    let error = schema.validate(&json!({name.clone(): "v"})).unwrap_err();
    let reason = error.reason();
    assert!(!holds_part(&reason, &token), "{reason}");
    assert_eq!(reason, "fails its schema");
    let two = schema
        .validate(&json!({name: "v", "b": "w"}))
        .unwrap_err()
        .reason();
    assert!(!holds_part(&two, &token), "{two}");
    let mid = schema
        .validate(&json!({"k".repeat(150): ["x".repeat(100)]}))
        .unwrap_err();
    assert_eq!(
        mid.reason(),
        format!(r#"fails its schema at "/{}""#, "k".repeat(150))
    );
}
