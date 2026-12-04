use super::*;

fn classified(path: &str, text: &str) -> (Kind, Option<Code>) {
    let classified = classify(path, Some(text.as_bytes()));
    (classified.kind(), classified.code)
}

#[test]
fn a_record_type_is_namespace_kind_and_version() {
    for admitted in ["lr/task/v1", "a-1/b-2/v10", "board/config/v1"] {
        assert_eq!(admitted.parse::<RecordType>().unwrap().as_str(), admitted);
    }
    for refused in [
        "lr/task",
        "lr/task/1",
        "lr/task/v0",
        "lr/task/v01",
        "LR/task/v1",
        "lr/ta_sk/v1",
        "lr//v1",
        "/task/v1",
        "lr/task/v1/x",
        "lr/task/v",
        "lr/task/v1a",
    ] {
        let error = refused.parse::<RecordType>().unwrap_err();
        assert_eq!(error.code(), Code::RecordBadType, "{refused}");
    }
}

#[test]
fn a_record_type_names_its_schema_path() {
    let record_type: RecordType = "lr/task/v2".parse().unwrap();
    assert_eq!(
        record_type.schema_path(),
        ".board/types/lr/task/v2.schema.json"
    );
    assert!(!record_type.is_reserved());
    assert!(
        "board/mount/v1"
            .parse::<RecordType>()
            .unwrap()
            .is_reserved()
    );
}

#[test]
fn a_record_types_namespace_is_its_first_part() {
    for (record_type, namespace) in [("lr/task/v1", "lr"), ("board-x/mount/v1", "board-x")] {
        let record_type: RecordType = record_type.parse().unwrap();
        assert_eq!(record_type.namespace(), namespace);
    }
}

#[test]
fn a_schema_path_names_its_record_type_and_any_other_path_names_none() {
    let record_type: RecordType = "lr/task/v2".parse().unwrap();
    assert_eq!(
        RecordType::of_schema(&record_type.schema_path()),
        Some(record_type)
    );
    for other in [
        ".board/types/lr/task/v2.json",
        "types/lr/task/v2.schema.json",
        ".board/types/lr/task.schema.json",
    ] {
        assert_eq!(RecordType::of_schema(other), None, "{other}");
    }
}

#[test]
fn a_record_type_deserializes_under_the_same_rules() {
    let admitted: RecordType = serde_json::from_str(r#""lr/task/v1""#).unwrap();
    assert_eq!(admitted.as_str(), "lr/task/v1");
    assert!(serde_json::from_str::<RecordType>(r#""lr/task""#).is_err());
}

#[test]
fn only_json_files_are_read() {
    assert!(is_json_file("work/x.json"));
    assert!(!is_json_file("notes.md"));
    assert!(!is_json_file("x.JSON"));
    assert_eq!(classify("notes.md", None), Classified::ok(Content::File));
    assert_eq!(
        classify("notes.md", Some(b"[a](a.md)")),
        Classified::ok(Content::File)
    );
}

#[test]
fn markdown_with_a_type_in_its_frontmatter_is_a_record() {
    let record = classify(
        "tasks/a.md",
        Some(b"---\n$type: lr/task/v1\ndue: 2026-10-26\n---\n# A\n"),
    );
    assert_eq!(record.code, None);
    let Content::Record {
        record_type, value, ..
    } = record.content
    else {
        panic!("{record:?} is not a record");
    };
    assert_eq!(record_type.as_str(), "lr/task/v1");
    assert_eq!(
        value,
        serde_json::json!({"$type": "lr/task/v1", "due": "2026-10-26"})
    );
}

#[test]
fn markdown_without_a_type_in_its_frontmatter_is_a_file() {
    for text in [
        "# A\n",
        "---\ntitle: A\n---\n",
        "---\n- a\n---\n",
        "---\n---\n",
        "---\n$type: lr/task/v1\n",
    ] {
        assert_eq!(classified("a.md", text), (Kind::File, None), "{text:?}");
    }
}

#[test]
fn typed_markdown_frontmatter_that_does_not_parse_degrades_the_file_and_untyped_is_ok() {
    assert_eq!(
        classified("a.md", "---\n$type: lr/task/v1\ntitle: [\n---\n"),
        (Kind::File, Some(Code::FrontmatterParse))
    );
    assert_eq!(
        classified("a.md", "---\ntitle: [\n---\n"),
        (Kind::File, None)
    );
    assert_eq!(
        classified("a.md", "---\n$type: lr/task/v1\nn: .inf\n---\n"),
        (Kind::File, Some(Code::FrontmatterUnsupported))
    );
    assert_eq!(
        Role::Markdown
            .parse_error(b"---\n$type: lr/task/v1\na: 1\na: 1\n---\n")
            .map(|(code, _)| code),
        Some(Code::FrontmatterParse)
    );
    assert_eq!(
        Role::Markdown.parse_error(b"---\n$type: lr/task/v1\na: 1\n---\n"),
        None
    );
}

#[test]
fn markdown_with_a_bad_or_board_type_is_a_degraded_record() {
    assert_eq!(
        classified("a.md", "---\n$type: task\n---\n"),
        (Kind::Record, Some(Code::RecordBadType))
    );
    assert_eq!(
        classified("a.md", "---\n$type: board/mount/v1\npath: /x\n---\n"),
        (Kind::Record, Some(Code::RecordUnknownType))
    );
}

#[test]
fn claimed_frontmatter_without_a_type_key_is_a_bad_type_and_its_typed_twin_is_a_record() {
    // `$type:` with no space is a plain scalar, and `|` makes the block one string.
    for text in ["---\n$type:lr/task/v1\n---\n", "---\n|\n$type: x\n---\n"] {
        assert_eq!(
            classified("a.md", text),
            (Kind::Record, Some(Code::RecordBadType)),
            "{text:?}"
        );
    }
    assert_eq!(
        classified("a.md", "---\n$type: lr/task/v1\n---\n"),
        (Kind::Record, None)
    );
}

#[test]
fn a_json_object_with_a_type_string_is_a_record() {
    let record = classify("x.json", Some(br#"{"$type": "lr/task/v1", "title": "t"}"#));
    assert_eq!(record.code, None);
    let Content::Record {
        record_type, value, ..
    } = record.content
    else {
        panic!("{record:?} is not a record");
    };
    assert_eq!(record_type.as_str(), "lr/task/v1");
    assert_eq!(value["title"], "t");
    assert_eq!(
        classified("x.json", r#"{"title": "t"}"#),
        (Kind::Json, None)
    );
    assert_eq!(
        classified("x.json", r#"[{"$type": "lr/task/v1"}]"#),
        (Kind::Json, None)
    );
}

#[test]
fn a_type_that_is_not_a_well_formed_string_is_a_bad_type() {
    assert_eq!(
        classified("x.json", r#"{"$type": "lr/task/v1"}"#),
        (Kind::Record, None)
    );
    for bad in [
        r#"{"$type": 1}"#,
        r#"{"$type": "task"}"#,
        r#"{"$type": null}"#,
    ] {
        assert_eq!(
            classified("x.json", bad),
            (Kind::Record, Some(Code::RecordBadType)),
            "{bad}"
        );
    }
}

#[test]
fn a_board_type_board_does_not_define_is_unknown() {
    assert_eq!(
        classified("x.json", r#"{"$type": "board/config/v1"}"#),
        (Kind::Record, None)
    );
    assert_eq!(
        classified("x.json", r#"{"$type": "board/plugin-manifest/v1"}"#),
        (Kind::Record, None)
    );
    assert_eq!(
        classified("x.json", r#"{"$type": "board/widget/v1"}"#),
        (Kind::Record, Some(Code::RecordUnknownType))
    );
}

#[test]
fn a_plugins_record_is_a_known_board_type_and_a_later_version_is_unknown() {
    assert_eq!(
        classified(
            "plugins/sweep/plugin.json",
            r#"{"$type": "board/plugin/v1"}"#
        ),
        (Kind::Record, None)
    );
    assert_eq!(
        classified(
            "plugins/sweep/plugin.json",
            r#"{"$type": "board/plugin/v9"}"#
        ),
        (Kind::Record, Some(Code::RecordUnknownType))
    );
}

#[test]
fn a_ui_type_board_does_not_define_is_unknown_and_one_it_defines_is_a_record() {
    assert_eq!(
        classified("x.json", r#"{"$type": "ui/chart/v1"}"#),
        (Kind::Record, Some(Code::RecordUnknownType))
    );
    assert_eq!(
        classified("x.json", r#"{"$type": "ui/view/v1"}"#),
        (Kind::Record, None)
    );
    assert!(!"uix/view/v1".parse::<RecordType>().unwrap().is_reserved());
}

#[test]
fn a_pointer_record_is_a_pointer_and_an_invalid_one_is_degraded() {
    let link = classify(
        "l.json",
        Some(br#"{"$type": "board/mount/v1", "path": "/x"}"#),
    );
    assert_eq!(link.code, None);
    assert!(matches!(
        link.content,
        Content::Pointer { pointer: Pointer::Link(ref path), .. } if path.as_str() == "/x"
    ));
    assert_eq!(
        classified(
            "l.json",
            r#"{"$type": "board/mount/v1", "path": "/x", "extra": 1}"#
        ),
        (Kind::Pointer, Some(Code::MountInvalid))
    );
}

#[test]
fn a_schema_is_a_json_file_under_the_types_directory() {
    let schema = r#"{"type": "object"}"#;
    assert_eq!(
        classified(".board/types/lr/task/v1.schema.json", schema),
        (Kind::Schema, None)
    );
    assert_eq!(
        classified("types/lr/task/v1.schema.json", schema),
        (Kind::Json, None)
    );
    assert_eq!(
        classified(".board/types/lr/task/v1.json", schema),
        (Kind::Json, None)
    );
}

#[test]
fn a_schema_for_the_reserved_board_namespace_is_invalid() {
    let schema = r#"{"type": "object"}"#;
    assert_eq!(
        classified(".board/types/lr/mount/v1.schema.json", schema),
        (Kind::Schema, None)
    );
    assert_eq!(
        classified(".board/types/board/mount/v1.schema.json", schema),
        (Kind::Schema, Some(Code::SchemaInvalid))
    );
}

#[test]
fn a_file_that_does_not_parse_keeps_its_kind_and_takes_the_parse_code() {
    assert_eq!(
        classified("x.json", "{"),
        (Kind::Json, Some(Code::JsonParse))
    );
    assert_eq!(
        classified(".board/types/lr/t/v1.schema.json", r#"{"a": 1, "a": 1}"#),
        (Kind::Schema, Some(Code::JsonDuplicateKey))
    );
    let oversized = classify("x.json", None);
    assert_eq!(
        (oversized.kind(), oversized.code),
        (Kind::Json, Some(Code::JsonTooLarge))
    );
}

#[test]
fn a_plain_json_file_may_hold_comments_and_trailing_commas() {
    assert_eq!(classified("x.json", r#"{"a": [1]}"#), (Kind::Json, None));
    assert_eq!(
        classified("x.json", "// editor settings\n{\"a\": [1,], /* one */\n}"),
        (Kind::Json, None)
    );
}

#[test]
fn a_record_or_schema_with_a_comment_takes_the_parse_code() {
    assert_eq!(
        classified("x.json", r#"{"$type": "lr/task/v1"}"#),
        (Kind::Record, None)
    );
    assert_eq!(
        classified("x.json", "// a task\n{\"$type\": \"lr/task/v1\"}"),
        (Kind::Json, Some(Code::JsonParse))
    );
    let schema = ".board/types/lr/t/v1.schema.json";
    assert_eq!(
        classified(schema, r#"{"type": "object"}"#),
        (Kind::Schema, None)
    );
    assert_eq!(
        classified(schema, "// a task\n{\"type\": \"object\"}"),
        (Kind::Schema, Some(Code::JsonParse))
    );
}

#[test]
fn the_board_configuration_is_a_record() {
    assert_eq!(
        classified(
            ".board/board.json",
            r#"{"$type": "board/config/v1", "plugins": []}"#
        ),
        (Kind::Record, None)
    );
}

#[test]
fn bolero_classifying_any_bytes_never_panics_and_unparsed_content_has_a_code() {
    bolero::check!().for_each(|bytes: &[u8]| {
        for path in ["x.json", "x.md"] {
            let classified = classify(path, Some(bytes));
            if matches!(classified.content, Content::Unparsed(_)) {
                assert!(classified.code.is_some());
            }
        }
    });
}

#[test]
fn a_path_gives_the_role_its_bytes_are_read_in() {
    assert_eq!(Role::of("notes/a.md"), Some(Role::Markdown));
    assert_eq!(Role::of("notes/a.MD"), None);
    assert_eq!(Role::of("notes.txt"), None);
    assert_eq!(Role::of("x.JSON"), None);
    assert_eq!(Role::of("tasks/a.json"), Some(Role::Json));
    assert_eq!(
        Role::of(".board/types/lr/task/v1.schema.json"),
        Some(Role::Schema)
    );
    assert_eq!(
        Role::of(".board/types/board/x/v1.schema.json"),
        Some(Role::ReservedSchema)
    );
    assert_eq!(
        Role::of(".board/types/ui/x/v1.schema.json"),
        Some(Role::ReservedSchema)
    );
    assert_eq!(
        Role::of(".board/types/uix/x/v1.schema.json"),
        Some(Role::Schema)
    );
}

#[test]
fn the_same_bytes_are_read_differently_in_each_role() {
    let bytes = br#"{"$type": "lr/task/v1"}"#;
    assert_eq!(Role::Json.classify(Some(bytes)).kind(), Kind::Record);
    assert_eq!(Role::Schema.classify(Some(bytes)).kind(), Kind::Schema);
    assert_eq!(Role::Schema.classify(Some(bytes)).code, None);
    assert_eq!(
        Role::ReservedSchema.classify(Some(bytes)).code,
        Some(Code::SchemaInvalid)
    );
}

const ID: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";

#[test]
fn a_json_record_s_id_is_taken_out_of_its_value() {
    let text = format!(r#"{{"$id": "{ID}", "$type": "lr/task/v1", "title": "t"}}"#);
    let record = classify("x.json", Some(text.as_bytes()));
    assert_eq!(record.code, None);
    let Content::Record { id, value, .. } = record.content else {
        panic!("{record:?} is not a record");
    };
    assert_eq!(id.map(String::from).as_deref(), Some(ID));
    assert_eq!(
        value,
        serde_json::json!({"$type": "lr/task/v1", "title": "t"})
    );
    let twin = classify("x.json", Some(br#"{"$type": "lr/task/v1", "title": "t"}"#));
    let Content::Record {
        id, value: twin, ..
    } = twin.content
    else {
        panic!("the twin is not a record");
    };
    assert_eq!((id, twin), (None, value));
}

#[test]
fn a_markdown_record_s_id_is_taken_out_of_its_frontmatter() {
    let text = format!("---\n$id: {ID}\n$type: lr/task/v1\ndue: x\n---\n# A\n");
    let record = classify("a.md", Some(text.as_bytes()));
    assert_eq!(record.code, None);
    let Content::Record { id, value, .. } = record.content else {
        panic!("{record:?} is not a record");
    };
    assert_eq!(id.map(String::from).as_deref(), Some(ID));
    assert_eq!(
        value,
        serde_json::json!({"$type": "lr/task/v1", "due": "x"})
    );
}

#[test]
fn a_pointer_s_id_is_taken_out_before_the_pointer_is_read() {
    let text = format!(r#"{{"$id": "{ID}", "$type": "board/mount/v1", "path": "/x"}}"#);
    let pointer = classify("p.json", Some(text.as_bytes()));
    assert_eq!(pointer.code, None, "{pointer:?}");
    let Content::Pointer { id, value, .. } = pointer.content else {
        panic!("{pointer:?} is not a pointer");
    };
    assert_eq!(id.map(String::from).as_deref(), Some(ID));
    assert!(value.get("$id").is_none());
}

#[test]
fn a_malformed_id_degrades_the_record_and_a_well_formed_twin_does_not() {
    for bad in [r#""01H8""#, "1", "null", r#"["x"]"#] {
        let text = format!(r#"{{"$id": {bad}, "$type": "lr/task/v1"}}"#);
        assert_eq!(
            classified("x.json", &text),
            (Kind::Record, Some(Code::IdMalformed)),
            "{bad}"
        );
        let text = format!("---\n$id: {bad}\n$type: lr/task/v1\n---\n");
        assert_eq!(
            classified("a.md", &text),
            (Kind::Record, Some(Code::IdMalformed)),
            "{bad}"
        );
    }
    let text = format!(r#"{{"$id": "{ID}", "$type": "lr/task/v1"}}"#);
    assert_eq!(classified("x.json", &text), (Kind::Record, None));
}

#[test]
fn plain_json_keeps_an_id_key_as_data() {
    let text = format!(r#"{{"$id": "{ID}", "title": "t"}}"#);
    let plain = classify("x.json", Some(text.as_bytes()));
    let Content::Json { value } = plain.content else {
        panic!("{plain:?} is not plain JSON");
    };
    assert_eq!(value["$id"], ID);
}
