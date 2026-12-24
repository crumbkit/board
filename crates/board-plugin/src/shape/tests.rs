//! The shapes generate the schemas the shape rules ask for.
#![expect(dead_code, reason = "these types exist only for their schemas")]

use schemars::JsonSchema;
use serde_json::json;

use super::*;

#[derive(JsonSchema)]
struct Task;

impl Record for Task {
    const TYPE: &'static str = "tasks/task/v2";
}

#[derive(JsonSchema)]
struct Note;

impl Record for Note {
    const TYPE: &'static str = "notes/note/v1";
}

/// Accepts either a task or a note.
enum Either {}

impl Accepts for Either {
    const TYPES: &'static [&'static str] = &[Task::TYPE, Note::TYPE];
}

#[derive(JsonSchema)]
struct Inner {
    /// Somewhere.
    place: Ref,
}

#[derive(JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
enum Mood {
    Calm,
}

#[derive(JsonSchema)]
#[serde(deny_unknown_fields)]
struct Sample {
    #[serde(rename = "$type")]
    tag: Tag<Task>,
    task: Ref<Task>,
    note: Ref<Note>,
    either: Ref<Either>,
    anything: Option<Ref>,
    inner: Option<Inner>,
    #[serde(default)]
    after: Vec<Ref<Task>>,
    mood: Option<Mood>,
    count: Option<u16>,
}

#[derive(JsonSchema)]
struct Output {
    next: Option<String>,
    inner: Option<Inner>,
}

fn sample() -> Value {
    schema_of::<Sample>(SchemaSettings::draft2020_12())
}

#[test]
fn a_tag_is_its_record_type_as_a_constant() {
    assert_eq!(
        sample()["properties"]["$type"],
        json!({"type": "string", "const": "tasks/task/v2"})
    );
}

#[test]
fn a_tag_writes_its_record_type_and_reads_only_that_type() {
    assert_eq!(
        serde_json::to_value(Tag::<Task>::default()).unwrap(),
        json!("tasks/task/v2")
    );
    assert!(serde_json::from_value::<Tag<Task>>(json!("tasks/task/v2")).is_ok());
    let refused = serde_json::from_value::<Tag<Task>>(json!("tasks/task/v1")).unwrap_err();
    assert_eq!(
        refused.to_string(),
        r#"$type is "tasks/task/v1", not "tasks/task/v2""#
    );
}

#[test]
fn a_reference_names_one_type_several_or_none_and_two_types_share_no_definition() {
    let properties = &sample()["properties"];
    let reference = |types: Value| {
        let mut schema = json!({"type": "string", "format": "board-ref"});
        if !types.is_null() {
            schema["x-board-type"] = types;
        }
        schema
    };
    assert_eq!(properties["task"], reference(json!("tasks/task/v2")));
    assert_eq!(properties["note"], reference(json!("notes/note/v1")));
    assert_eq!(
        properties["either"],
        reference(json!(["tasks/task/v2", "notes/note/v1"]))
    );
    assert_eq!(properties["anything"], reference(Value::Null));
    let defs = sample().get("$defs").cloned().unwrap_or_default();
    let names: Vec<&str> = defs
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(names, ["Inner"]);
}

#[test]
fn a_tag_or_reference_at_a_schema_root_is_titled_by_its_shape() {
    let title = |schema: Value| schema["title"].clone();
    let settings = SchemaSettings::draft2020_12;
    assert_eq!(
        (
            title(schema_of::<Tag<Task>>(settings())),
            title(schema_of::<Ref>(settings()))
        ),
        (json!("Tag"), json!("Ref"))
    );
}

#[test]
fn a_list_of_references_puts_the_reference_in_items() {
    let after = &sample()["properties"]["after"];
    assert_eq!(after["type"], "array");
    assert_eq!(
        after["items"],
        json!({"type": "string", "format": "board-ref", "x-board-type": "tasks/task/v2"})
    );
}

#[test]
fn an_optional_field_is_left_out_of_required_and_admits_no_null() {
    let schema = sample();
    let required = &schema["required"];
    assert_eq!(required, &json!(["$type", "task", "note", "either"]));
    let properties = &schema["properties"];
    assert_eq!(properties["inner"], json!({"$ref": "#/$defs/Inner"}));
    assert_eq!(
        properties["mood"],
        json!({"type": "string", "enum": ["calm"]})
    );
    assert_eq!(
        properties["count"],
        json!({"type": "integer", "minimum": 0, "maximum": 65535})
    );
    assert!(!schema.to_string().contains("null"), "{schema}");
}

#[test]
fn a_field_an_output_always_holds_keeps_null_and_an_optional_one_loses_it() {
    let output = schema_of::<Output>(SchemaSettings::draft2020_12().for_serialize());
    assert_eq!(output["required"], json!(["next", "inner"]));
    assert_eq!(
        output["properties"]["next"]["type"],
        json!(["string", "null"])
    );
    assert_eq!(
        output["properties"]["inner"]["anyOf"],
        json!([{"$ref": "#/$defs/Inner"}, {"type": "null"}])
    );
}

/// The generated schema compiles in Board, finds each reference with the
/// types it accepts, and refuses null where the twin without it is admitted.
#[test]
fn board_finds_each_reference_and_refuses_null_in_an_optional_field() {
    let schema = board_validate::Schema::compile(sample()).unwrap();
    let record = json!({
        "$type": "tasks/task/v2",
        "task": "/t",
        "note": "/n",
        "either": "/e",
        "inner": {"place": "/p"},
        "after": ["/a"],
    });
    schema.validate(&record).unwrap();
    let found: Vec<(String, usize)> = (schema.references(&record).into_iter())
        .map(|reference| {
            (
                reference.pointer,
                reference.accepts.map_or(0, |types| types.len()),
            )
        })
        .collect();
    let expected = [
        ("/after/0", 1),
        ("/either", 2),
        ("/inner/place", 0),
        ("/note", 1),
        ("/task", 1),
    ];
    assert_eq!(
        found,
        expected.map(|(pointer, types)| (pointer.to_owned(), types))
    );
    let mut nulled = record;
    nulled["inner"] = Value::Null;
    assert_eq!(
        schema.validate(&nulled).unwrap_err().code(),
        board_model::Code::RecordInvalid
    );
}

#[derive(JsonSchema)]
struct Noted {
    /// Why it matters.
    #[schemars(with = "Prose")]
    why: String,
    /// When it is due.
    #[schemars(with = "Date")]
    due: String,
}

#[test]
fn a_prose_field_is_marked_as_prose_and_a_date_field_is_a_date() {
    let properties = &schema_of::<Noted>(SchemaSettings::draft2020_12())["properties"];
    assert_eq!(
        properties["why"],
        json!({"description": "Why it matters.", "type": "string", "x-board-prose": true})
    );
    assert_eq!(
        properties["due"],
        json!({"description": "When it is due.", "type": "string", "format": "date"})
    );
}

#[test]
fn the_registry_holds_each_shared_shape_by_name_as_a_field_using_it_sees_it() {
    let registry = registry();
    assert_eq!(
        registry.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "Actor",
            "AgentName",
            "BoardId",
            "BoardPath",
            "BoardUri",
            "CapabilityTarget",
            "CodeName",
            "CommitName",
            "Date",
            "DifferenceRef",
            "Digest",
            "DottedVersion",
            "Glob",
            "HostPath",
            "LogicalGlob",
            "MarkdownPath",
            "ObjectId",
            "PathKey",
            "PathTemplate",
            "Pattern",
            "Person",
            "Pinned",
            "ProgramName",
            "Prose",
            "Remote",
            "Repository",
            "SessionId",
            "Slug",
            "Subject",
            "Summary",
            "Timestamp",
            "TypeName",
            "Url"
        ]
    );
    let properties = &schema_of::<Noted>(SchemaSettings::draft2020_12())["properties"];
    let mut why = properties["why"].clone();
    why.as_object_mut().unwrap().remove("description");
    assert_eq!(registry["Prose"], why);
}

#[test]
fn a_summary_of_25_words_on_one_line_is_admitted_and_one_of_26_words_or_two_lines_is_refused() {
    let schema = json!({
        "type": "object",
        "properties": {"summary": registry()["Summary"].clone()},
    });
    let schema = board_validate::Schema::compile(schema).unwrap();
    let summary = |text: &str| json!({ "summary": text });
    let words = |count: usize| vec!["word"; count].join(" ");
    assert_eq!(SUMMARY_WORDS, 25);
    for (refused, admitted) in [
        (words(SUMMARY_WORDS + 1), words(SUMMARY_WORDS)),
        ("Two\nlines.".to_owned(), "One line.".to_owned()),
        (" Leading space.".to_owned(), "No leading space.".to_owned()),
        (String::new(), "One.".to_owned()),
    ] {
        assert_eq!(
            schema.validate(&summary(&refused)).unwrap_err().code(),
            board_model::Code::RecordInvalid,
            "{refused:?}"
        );
        schema.validate(&summary(&admitted)).unwrap();
    }
}

/// The committed `shapes.json` holds, byte for byte, the canonical JSON of
/// the registry. `SNAPSHOTS=overwrite` rewrites the file.
#[expect(
    clippy::disallowed_methods,
    reason = "shapes.json is a golden, selected and written as crumbkit-test's are"
)]
#[test]
fn the_committed_shapes_file_is_the_registry() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("shapes.json");
    let generated = board_model::canonical_json(&Value::Object(registry()));
    if std::env::var("SNAPSHOTS").as_deref() == Ok("overwrite") {
        std::fs::write(&file, generated.as_bytes()).unwrap();
    }
    let committed = std::fs::read(&file).unwrap();
    assert!(
        committed == generated.as_bytes(),
        "{} differs from shape::registry(); run this test with SNAPSHOTS=overwrite:\n{}",
        file.display(),
        String::from_utf8_lossy(generated.as_bytes())
    );
}

/// Board's validator refuses each URL without a lower-case `http` or `https`
/// scheme or without a host, and admits its twin.
#[test]
fn a_url_without_a_host_or_a_web_scheme_is_refused_and_its_twin_is_admitted() {
    let schema =
        board_validate::Schema::compile(schema_of::<Url>(SchemaSettings::draft2020_12())).unwrap();
    let code = |text: &str| schema.validate(&json!(text)).err().map(|e| e.code());
    let invalid = Some(board_model::Code::RecordInvalid);
    for (refused, admitted) in [
        ("https://", "https://a"),
        ("http://u@", "http://u@h"),
        ("https://:80", "https://h:80"),
        ("https://u@:80/x", "https://u@[::1]:80/x"),
        ("HTTPS://example.com", "https://example.com"),
        ("ftp://example.com/x", "https://example.com/x"),
        ("/pull/1", "https://example.com/pull/1"),
        ("https://a b", "http://localhost:8080/x"),
    ] {
        assert_eq!((refused, code(refused)), (refused, invalid));
        assert_eq!((admitted, code(admitted)), (admitted, None));
    }
}

/// Board's validator refuses a digest that is not sha256: and 64 lowercase hex digits
/// and an empty glob, and admits each one's twin.
#[test]
fn a_digest_without_its_prefix_or_lowercase_hex_and_an_empty_glob_are_refused_and_their_twins_are_admitted()
 {
    let compiled = |schema| board_validate::Schema::compile(schema).unwrap();
    let digest = compiled(schema_of::<Digest>(SchemaSettings::draft2020_12()));
    let glob = compiled(schema_of::<Glob>(SchemaSettings::draft2020_12()));
    let code = |schema: &board_validate::Schema, text: &str| {
        schema.validate(&json!(text)).err().map(|e| e.code())
    };
    let invalid = Some(board_model::Code::RecordInvalid);
    let lower = "0123456789abcdef".repeat(4);
    for refused in [
        lower.clone(),
        format!("sha256:{}", lower.to_uppercase()),
        format!("sha256:{}", &lower[1..]),
        format!("sha256:{lower}0"),
        format!("SHA256:{lower}"),
    ] {
        assert_eq!(code(&digest, &refused), invalid, "{refused}");
    }
    assert_eq!(code(&digest, &format!("sha256:{lower}")), None);
    assert_eq!(code(&glob, ""), invalid);
    assert_eq!(code(&glob, "*"), None);
}

/// A logical glob starts at the board's root, as a logical path does.
#[test]
fn a_logical_glob_without_a_leading_slash_is_refused_and_one_with_it_is_admitted() {
    let schema = schema_of::<LogicalGlob>(SchemaSettings::draft2020_12());
    let glob = board_validate::Schema::compile(schema).unwrap();
    let code = |text: &str| glob.validate(&json!(text)).err().map(|e| e.code());
    assert_eq!(code("repos/x/**"), Some(board_model::Code::RecordInvalid));
    assert_eq!(code("/repos/x/**"), None);
}

/// A board path input starts at the board's root, is marked as a board
/// path so `board call` reads a relative flag from the current directory,
/// and is inlined where a field uses it.
#[test]
fn a_board_path_without_a_leading_slash_is_refused_and_one_with_it_is_admitted() {
    #[derive(JsonSchema)]
    struct Paths {
        #[schemars(with = "Vec<BoardPath>")]
        uses: Vec<String>,
    }
    let schema = schema_of::<BoardPath>(SchemaSettings::draft2020_12());
    assert_eq!(
        schema,
        json!({"title": "BoardPath", "type": "string", "pattern": "^/", "format": "board-path"})
    );
    let code = refusal_of::<BoardPath>();
    assert_eq!(
        code(json!("changes/x")),
        Some(board_model::Code::RecordInvalid)
    );
    assert_eq!(code(json!("/changes/x")), None);
    let properties = &schema_of::<Paths>(SchemaSettings::draft2020_12())["properties"];
    assert_eq!(
        properties["uses"]["items"],
        json!({"type": "string", "pattern": "^/", "format": "board-path"})
    );
}

/// A Markdown path input is a board path that ends in `.md`.
#[test]
fn a_markdown_path_that_does_not_end_in_md_is_refused_and_one_that_does_is_admitted() {
    let schema = schema_of::<MarkdownPath>(SchemaSettings::draft2020_12());
    assert_eq!(schema["format"], "board-path");
    let code = refusal_of::<MarkdownPath>();
    for refused in ["/notes/a.txt", "notes/a.md", "/notes/amd"] {
        assert_eq!(
            code(json!(refused)),
            Some(board_model::Code::RecordInvalid),
            "{refused}"
        );
    }
    assert_eq!(code(json!("/notes/a.md")), None);
}

/// Compiles the schema of `T` and gives the code each value is refused
/// with, or none when it is admitted.
fn refusal_of<T: JsonSchema>() -> impl Fn(Value) -> Option<board_model::Code> {
    let schema =
        board_validate::Schema::compile(schema_of::<T>(SchemaSettings::draft2020_12())).unwrap();
    move |value| schema.validate(&value).err().map(|error| error.code())
}

/// An actor names at least one of its session, program, person and agent,
/// each in its own grammar, and nothing else.
#[test]
fn an_actor_with_no_part_a_bad_part_or_an_unknown_key_is_refused_and_its_twin_is_admitted() {
    let code = refusal_of::<Actor>();
    let invalid = Some(board_model::Code::RecordInvalid);
    let session = "local_84ccdcef-4c52-487a-9ac6-ebf2f157e440";
    for (refused, admitted) in [
        (json!({}), json!({"program": "codex"})),
        (json!({"session": "84ccdcef"}), json!({"session": session})),
        (
            json!({"program": "Codex nightly scheduler"}),
            json!({"program": "claude-code"}),
        ),
        (json!({"person": "Ana"}), json!({"person": "ana"})),
        (
            json!({"person": "a b@c"}),
            json!({"person": "owner@example.com"}),
        ),
        (
            json!({"agent": 7}),
            json!({"agent": "Codex nightly scheduler"}),
        ),
        (
            json!({"person": "ana", "model": "opus"}),
            json!({"session": session, "program": "claude-code", "person": "ana"}),
        ),
    ] {
        assert_eq!((code(refused.clone()), &refused), (invalid, &refused));
        assert_eq!((code(admitted.clone()), &admitted), (None, &admitted));
    }
}

/// An actor reads and writes only the parts it holds.
#[test]
fn an_actor_writes_only_the_parts_it_holds() {
    let actor = Actor {
        program: Some("codex".into()),
        ..Actor::default()
    };
    assert_eq!(
        serde_json::to_value(&actor).unwrap(),
        json!({"program": "codex"})
    );
    assert_eq!(
        serde_json::from_value::<Actor>(json!({"program": "codex"})).unwrap(),
        actor
    );
    let all = Actor {
        session: Some("local_1".into()),
        person: Some("ana".into()),
        agent: Some("Codex builder".into()),
        ..actor.clone()
    };
    assert_eq!(
        (actor.to_string(), all.to_string()),
        ("codex".into(), "codex, Codex builder, ana, local_1".into())
    );
}

/// A subject is an `owner/name` repository or a board path.
#[test]
fn a_subject_that_is_neither_a_repository_nor_a_path_is_refused_and_its_twin_is_admitted() {
    let code = refusal_of::<Subject>();
    let invalid = Some(board_model::Code::RecordInvalid);
    for (refused, admitted) in [
        ("board", "crumbkit/board"),
        ("Raycast Workspaces", "raycast/extensions"),
        ("crumbkit/board/crates", "/repos/board/crates"),
        ("/", "/repos/board"),
        ("/repos/a b", "nextest-rs/nextest"),
    ] {
        assert_eq!((refused, code(json!(refused))), (refused, invalid));
        assert_eq!((admitted, code(json!(admitted))), (admitted, None));
    }
}

/// An agent name's pattern, compiled by Board's validator without the
/// length bounds, refuses a character exactly when
/// `board_model::is_refused_in_a_name` names it, over every Unicode scalar
/// value. A name is refused when any one character is, so one string of
/// every admitted character between two letters must pass and each refused
/// character must fail alone.
#[test]
fn an_agent_name_refuses_each_character_board_model_refuses_in_a_name_and_admits_every_other() {
    let mut pattern = registry()["AgentName"].clone();
    let keywords = pattern.as_object_mut().unwrap();
    keywords.remove("minLength");
    keywords.remove("maxLength");
    let schema = board_validate::Schema::compile(json!({
        "type": "object",
        "properties": {"agent": pattern},
    }))
    .unwrap();
    let (mut admitted, mut wrongly_admitted) = (String::new(), Vec::new());
    for char in (0..=u32::from(char::MAX)).filter_map(char::from_u32) {
        if !board_model::is_refused_in_a_name(char) {
            admitted.push(char);
        } else if schema.validate(&json!({"agent": char.to_string()})).is_ok() {
            wrongly_admitted.push(char);
        }
    }
    assert_eq!(wrongly_admitted, Vec::<char>::new());
    assert!(admitted.contains('a') && admitted.contains('\u{1f600}'));
    for hidden in [
        '\u{7}',
        '\u{202e}',
        '\u{e0001}',
        '\u{200c}',
        '\u{2029}',
        '\u{ffa0}',
        '\u{fe0f}',
    ] {
        assert!(!admitted.contains(hidden), "{hidden:?}");
    }
    if let Err(error) = schema.validate(&json!({"agent": format!("a{admitted}a")})) {
        let wrongly_refused: Vec<char> = (admitted.chars())
            .filter(|char| {
                schema
                    .validate(&json!({"agent": format!("a{char}a")}))
                    .is_err()
            })
            .collect();
        panic!("{error:?}: {wrongly_refused:?}");
    }
}

/// An agent name holds 1 to 4,096 characters, counted as characters and
/// not bytes, and a hidden character anywhere refuses it.
#[test]
fn an_agent_name_that_is_empty_too_long_or_holds_a_hidden_character_is_refused_and_its_twin_is_admitted()
 {
    let code = refusal_of::<AgentName>();
    let invalid = Some(board_model::Code::RecordInvalid);
    let long = |count: usize| "\u{e9}".repeat(count);
    assert_eq!(AGENT_NAME_CHARS, 4096);
    for (refused, admitted) in [
        (String::new(), "a".to_owned()),
        (long(AGENT_NAME_CHARS + 1), long(AGENT_NAME_CHARS)),
        ("x\u{202e}name".to_owned(), "x name".to_owned()),
        ("night\u{7}ly".to_owned(), "nightly".to_owned()),
        ("lead\u{200d}".to_owned(), "lead".to_owned()),
        ("a\u{2028}b".to_owned(), "a b".to_owned()),
        ("\u{3164}".to_owned(), "\u{d55c}\u{ae00}".to_owned()),
    ] {
        assert_eq!(code(json!(refused)), invalid, "{refused:?}");
        assert_eq!(code(json!(admitted)), None, "{admitted:?}");
    }
}

/// An agent name refuses each character that Unicode lists as
/// default-ignorable, such as a variation selector, at its end as anywhere.
#[test]
fn an_agent_name_that_holds_a_default_ignorable_character_is_refused_and_its_twin_is_admitted() {
    let code = refusal_of::<AgentName>();
    let invalid = Some(board_model::Code::RecordInvalid);
    assert_eq!(code(json!("lead")), None);
    for char in [
        '\u{34f}',
        '\u{17b4}',
        '\u{17b5}',
        '\u{180b}',
        '\u{180d}',
        '\u{180f}',
        '\u{2065}',
        '\u{fe00}',
        '\u{fe0f}',
        '\u{fff0}',
        '\u{fff8}',
        '\u{e0000}',
        '\u{e0002}',
        '\u{e0080}',
        '\u{e0100}',
        '\u{e01ef}',
        '\u{e0fff}',
    ] {
        assert_eq!(code(json!(format!("lead{char}"))), invalid, "{char:?}");
    }
}

/// An agent name does not start or end with white space, so a name of white
/// space alone is refused too. A space inside a name stays.
#[test]
fn an_agent_name_that_starts_or_ends_with_white_space_is_refused_and_its_twin_is_admitted() {
    let code = refusal_of::<AgentName>();
    let invalid = Some(board_model::Code::RecordInvalid);
    for (refused, admitted) in [
        (" lead", "lead"),
        ("lead ", "le ad"),
        (" ", "a"),
        ("\u{a0}", "a\u{a0}b"),
        ("\u{3000}lead", "lead\u{3000}x"),
        ("lead\u{2003}", "x\u{2003}lead"),
    ] {
        assert_eq!(code(json!(refused)), invalid, "{refused:?}");
        assert_eq!(code(json!(admitted)), None, "{admitted:?}");
    }
}

/// A program is a bare file name, which `PATH` finds, or an absolute path.
#[test]
fn a_program_that_is_a_relative_path_or_holds_a_space_is_refused_and_its_twin_is_admitted() {
    let code = refusal_of::<ProgramName>();
    let invalid = Some(board_model::Code::RecordInvalid);
    for (refused, admitted) in PROGRAM_CASES {
        assert_eq!((refused, code(json!(refused))), (refused, invalid));
        assert_eq!((admitted, code(json!(admitted))), (admitted, None));
    }
}

/// Each program name the shape refuses, beside a twin it admits.
const PROGRAM_CASES: [(&str, &str); 7] = [
    ("bin/git", "git"),
    ("git log", "/usr/bin/git"),
    ("", "gitleaks"),
    (".", ".git-hook"),
    ("..", "..x"),
    ("/", "/bin/sh"),
    ("git\u{0}", "git-lfs"),
];

/// A manifest's program parses through the shape's own type, so the
/// schema and the parser refuse and admit the same names.
#[test]
fn the_program_name_type_refuses_and_admits_exactly_what_its_schema_does() {
    for (refused, admitted) in PROGRAM_CASES {
        assert!(refused.parse::<ProgramName>().is_err(), "{refused:?}");
        let parsed: ProgramName = admitted.parse().unwrap();
        assert_eq!(parsed.as_str(), admitted);
    }
    // The manifest's `board_plugin::ProgramName` is this type.
    let manifest: crate::ProgramName = "git".parse::<ProgramName>().unwrap();
    assert_eq!(manifest.to_string(), "git");
}

/// A capability target is `<plugin>.<capability>`, as `board call` names
/// one, with each name in lowercase letters, digits and `-`.
#[test]
fn a_capability_target_not_naming_a_plugin_and_capability_is_refused_and_its_twin_is_admitted() {
    let code = refusal_of::<CapabilityTarget>();
    let invalid = Some(board_model::Code::RecordInvalid);
    for (refused, admitted) in TARGET_CASES {
        assert_eq!((refused, code(json!(refused))), (refused, invalid));
        assert_eq!((admitted, code(json!(admitted))), (admitted, None));
    }
}

/// Each capability target the shape refuses, beside a twin it admits.
const TARGET_CASES: [(&str, &str); 6] = [
    ("lint", "lint.handoffs"),
    ("lint.", "tasks.available"),
    (".handoffs", "reading-list.due"),
    ("Lint.handoffs", "v2.run"),
    ("lint.handoffs.extra", "lint.run"),
    ("lint.hand_offs", "a.b"),
];

/// `board call` and `board.call` parse a target with `call::Target`, which
/// refuses and admits what the shape's schema does.
#[test]
fn the_call_target_parser_refuses_and_admits_exactly_what_the_capability_target_schema_does() {
    for (refused, admitted) in TARGET_CASES {
        assert!(
            refused.parse::<crate::call::Target>().is_err(),
            "{refused:?}"
        );
        assert!(
            admitted.parse::<crate::call::Target>().is_ok(),
            "{admitted:?}"
        );
    }
}

/// A repository is `owner/name`, as GitHub names it.
#[test]
fn a_repository_that_is_not_owner_and_name_is_refused_and_its_twin_is_admitted() {
    let code = refusal_of::<Repository>();
    let invalid = Some(board_model::Code::RecordInvalid);
    for (refused, admitted) in [
        ("typescript-standards", "crumbkit/typescript-standards"),
        ("/repos/board", "crumbkit/board"),
        ("crumbkit/board/crates", "TanStack/query"),
        ("a b/c", "llvm/llvm-project"),
    ] {
        assert_eq!((refused, code(json!(refused))), (refused, invalid));
        assert_eq!((admitted, code(json!(admitted))), (admitted, None));
    }
}

/// A remote is a repository's identity form: GitHub's `owner/name` in
/// lower case, or a host with a dot whose last label is letters, and a path
/// of segments of `[A-Za-z0-9._~-]` that do not start with a dot.
#[test]
fn a_remote_not_in_identity_form_is_refused_and_its_twin_is_admitted() {
    let code = refusal_of::<Remote>();
    let invalid = Some(board_model::Code::RecordInvalid);
    for (refused, admitted) in [
        ("CrumbKit/Board", "crumbkit/board"),
        (
            "git@github.com:crumbkit/board.git",
            "gitlab.com/example-org/app",
        ),
        ("https://gitlab.com/group/app", "gitlab.com/group/sub/App"),
        ("/srv/git/app", "example-org/app.js"),
        ("gitlab.com", "gitlab.com/app"),
        ("gitlab.com-work/group/app", "gitlab.com/group/app"),
        ("10.0.0.1/group/app", "git.example.org/group/app"),
        ("gitlab.com/group/.hidden", "gitlab.com/group/app~1.x_y-z"),
        ("gitlab.com/group/app?x=1", "gitlab.com/group/app.js"),
    ] {
        assert_eq!((refused, code(json!(refused))), (refused, invalid));
        assert_eq!((admitted, code(json!(admitted))), (admitted, None));
    }
}

/// A pinned reference names a record and the 40- or 64-digit blob it was
/// read at.
#[test]
fn a_pinned_reference_with_a_short_blob_or_no_record_is_refused_and_its_twin_is_admitted() {
    let code = refusal_of::<Pinned>();
    let invalid = Some(board_model::Code::RecordInvalid);
    let sha1 = "a".repeat(40);
    let sha256 = "b".repeat(64);
    for (refused, admitted) in [
        (
            json!({"record": "/r", "blob": "a".repeat(39)}),
            json!({"record": "/r", "blob": sha1}),
        ),
        (
            json!({"record": "/r", "blob": "b".repeat(50)}),
            json!({"record": "/r", "blob": sha256}),
        ),
        (
            json!({"blob": "a".repeat(40)}),
            json!({"record": "/r", "blob": "a".repeat(40)}),
        ),
    ] {
        assert_eq!((code(refused.clone()), &refused), (invalid, &refused));
        assert_eq!((code(admitted.clone()), &admitted), (None, &admitted));
    }
    let schema = schema_of::<Pinned>(SchemaSettings::draft2020_12());
    assert_eq!(
        schema["properties"]["record"],
        json!({"description": "The record.", "type": "string", "format": "board-ref"})
    );
}

/// The registry holds each object shape as a record schema's `$defs` holds
/// it, so the lint can compare a type's copy with it.
#[test]
fn the_registry_holds_each_object_shape_as_a_record_schemas_defs_holds_it() {
    #[derive(JsonSchema)]
    struct Uses {
        /// Who.
        by: Actor,
        /// What.
        subject: Pinned,
    }
    let schema = schema_of::<Uses>(SchemaSettings::draft2020_12());
    let registry = registry();
    assert_eq!(schema["$defs"]["Actor"], registry["Actor"]);
    assert_eq!(schema["$defs"]["Pinned"], registry["Pinned"]);
    assert!(!registry["Actor"].to_string().contains("null"));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(inline)]
enum Weather {
    Sunny,
    LightRain,
}

/// An open value reads a value its enum knows as `Known`, keeps one it does
/// not know as `Other`, and writes each back as it was read.
#[test]
fn an_open_value_reads_a_known_value_keeps_an_unknown_one_and_writes_both_back() {
    for (text, read) in [
        ("light-rain", Open::Known(Weather::LightRain)),
        ("hail", Open::Other("hail".to_owned())),
        ("LightRain", Open::Other("LightRain".to_owned())),
    ] {
        let value: Open<Weather> = serde_json::from_value(json!(text)).unwrap();
        assert_eq!(value, read, "{text}");
        assert_eq!(serde_json::to_value(&value).unwrap(), json!(text));
    }
    assert_eq!(Open::Known(Weather::Sunny).known(), Some(&Weather::Sunny));
    assert_eq!(Open::<Weather>::Other("hail".to_owned()).known(), None);
}

/// An open value refuses what is not a string, as its enum does, and
/// reads the string twin.
#[test]
fn an_open_value_refuses_a_non_string_and_reads_its_string_twin() {
    for (refused, admitted) in [
        (json!(1), json!("1")),
        (json!(null), json!("null")),
        (json!(["sunny"]), json!("sunny")),
        (json!({"sunny": null}), json!("sunny")),
    ] {
        assert!(
            serde_json::from_value::<Open<Weather>>(refused.clone()).is_err(),
            "{refused}"
        );
        assert!(serde_json::from_value::<Open<Weather>>(admitted).is_ok());
    }
}

/// An open field's schema is its enum's, so wrapping a stored field
/// changes no committed schema.
#[test]
fn an_open_fields_schema_is_its_enums() {
    #[derive(JsonSchema)]
    struct Closed {
        /// The weather.
        weather: Weather,
        /// Yesterday's.
        before: Option<Weather>,
        /// A forecast.
        ahead: Vec<Weather>,
    }
    #[derive(JsonSchema)]
    #[schemars(rename = "Closed")]
    struct Opened {
        /// The weather.
        weather: Open<Weather>,
        /// Yesterday's.
        before: Option<Open<Weather>>,
        /// A forecast.
        ahead: Vec<Open<Weather>>,
    }
    assert_eq!(
        schema_of::<Opened>(SchemaSettings::draft2020_12()),
        schema_of::<Closed>(SchemaSettings::draft2020_12())
    );
    assert_eq!(
        schema_of::<Opened>(SchemaSettings::draft2020_12())["properties"]["weather"],
        json!({"description": "The weather.", "type": "string", "enum": ["sunny", "light-rain"]})
    );
}

/// A type name is a namespace, a kind and a version from 1, as a record's
/// `$type` names it.
#[test]
fn a_type_name_without_three_parts_or_a_version_is_refused_and_its_twin_is_admitted() {
    let code = refusal_of::<TypeName>();
    let invalid = Some(board_model::Code::RecordInvalid);
    for (refused, admitted) in [
        ("changes/flow", "changes/flow/v1"),
        ("changes/flow/v0", "changes/flow/v10"),
        ("Changes/flow/v1", "review/report/v1"),
        ("/changes/flow/v1", "jira/issue/v1"),
    ] {
        assert_eq!((refused, code(json!(refused))), (refused, invalid));
        assert_eq!((admitted, code(json!(admitted))), (admitted, None));
    }
}

/// A timestamp is a date and a time in UTC, as RFC 3339 writes it.
#[test]
fn a_timestamp_without_a_time_or_outside_utc_is_refused_and_its_twin_is_admitted() {
    let code = refusal_of::<Timestamp>();
    let invalid = Some(board_model::Code::RecordInvalid);
    for (refused, admitted) in [
        ("2026-11-06", "2026-11-06T10:15:00Z"),
        ("2026-11-06T10:15:00", "2026-11-06T10:15:00Z"),
        ("2026-11-06T10:15:00+01:00", "2026-11-06T09:15:00.5Z"),
    ] {
        assert_eq!((refused, code(json!(refused))), (refused, invalid));
        assert_eq!((admitted, code(json!(admitted))), (admitted, None));
    }
}

/// A path template is a logical path, placeholders and all, on one line.
#[test]
fn a_path_template_without_a_leading_slash_or_with_a_space_is_refused_and_its_twin_is_admitted() {
    let code = refusal_of::<PathTemplate>();
    let invalid = Some(board_model::Code::RecordInvalid);
    for (refused, admitted) in [
        ("controls/{repo}/ui-paths", "/controls/{repo}/ui-paths"),
        ("/flows/{draft} .json", "/flows/{draft}.json"),
    ] {
        assert_eq!((refused, code(json!(refused))), (refused, invalid));
        assert_eq!((admitted, code(json!(admitted))), (admitted, None));
    }
}

/// A path key is a logical path on one line that holds no placeholder.
#[test]
fn a_path_key_without_a_leading_slash_with_a_space_or_with_a_placeholder_is_refused_and_its_twin_is_admitted()
 {
    let code = refusal_of::<PathKey>();
    let invalid = Some(board_model::Code::RecordInvalid);
    for (refused, admitted) in [
        ("repos/board", "/repos/board"),
        ("/repos/my board", "/repos/my-board"),
        ("/repos/{repo}", "/repos/repo"),
    ] {
        assert_eq!((refused, code(json!(refused))), (refused, invalid));
        assert_eq!((admitted, code(json!(admitted))), (admitted, None));
    }
}

/// A pattern is marked as a regular expression and is never empty.
#[test]
fn an_empty_pattern_is_refused_and_its_twin_is_admitted() {
    let code = refusal_of::<Pattern>();
    assert_eq!(code(json!("")), Some(board_model::Code::RecordInvalid));
    assert_eq!(code(json!("^none\\b")), None);
    let schema = schema_of::<Pattern>(SchemaSettings::draft2020_12());
    assert_eq!(schema["x-board-regex"], true);
}

#[test]
fn a_commit_name_of_7_to_40_hex_digits_is_admitted_and_a_shorter_or_upper_case_one_is_refused() {
    let schema = json!({
        "type": "object",
        "properties": {"head": registry()["CommitName"].clone()},
    });
    let schema = board_validate::Schema::compile(schema).unwrap();
    let head = |text: &str| json!({ "head": text });
    for (refused, admitted) in [
        ("abc123", "abc1234"),
        ("ABC1234", "abc1234"),
        (&"a".repeat(41), &"a".repeat(40)),
    ] {
        assert_eq!(
            schema.validate(&head(refused)).unwrap_err().code(),
            board_model::Code::RecordInvalid,
            "{refused:?}"
        );
        schema.validate(&head(admitted)).unwrap();
    }
}

#[test]
fn a_code_name_of_three_snake_case_parts_is_admitted_and_one_of_two_parts_or_upper_case_is_refused()
{
    let schema = json!({
        "type": "object",
        "properties": {"code": registry()["CodeName"].clone()},
    });
    let schema = board_validate::Schema::compile(schema).unwrap();
    let code = |text: &str| json!({ "code": text });
    for (refused, admitted) in [
        ("rules::degraded", "rules::rule::degraded"),
        ("Rules::rule::degraded", "rules::rule::degraded"),
        ("board::ref::Dangling", "board::ref::dangling"),
        ("rules::rule::degraded::more", "rules::rule::degraded"),
        ("my_plugin::a::b", "my-plugin::a::b"),
    ] {
        assert_eq!(
            schema.validate(&code(refused)).unwrap_err().code(),
            board_model::Code::RecordInvalid,
            "{refused:?}"
        );
        schema.validate(&code(admitted)).unwrap();
    }
}

#[test]
fn a_dotted_version_of_numbers_is_admitted_and_one_with_a_suffix_or_an_empty_part_is_refused() {
    let schema = json!({
        "type": "object",
        "properties": {"version": registry()["DottedVersion"].clone()},
    });
    let schema = board_validate::Schema::compile(schema).unwrap();
    let version = |text: &str| json!({ "version": text });
    for (refused, admitted) in [
        ("1.99.1-rc1", "1.99.1"),
        ("v1.2", "1.2"),
        ("1..2", "1.2"),
        ("1.", "1"),
    ] {
        assert_eq!(
            schema.validate(&version(refused)).unwrap_err().code(),
            board_model::Code::RecordInvalid,
            "{refused:?}"
        );
        schema.validate(&version(admitted)).unwrap();
    }
}

#[test]
fn a_session_id_is_local_then_lowercase_hex_and_dashes() {
    for (text, admitted) in [
        ("local_84ccdcef-4c52", true),
        ("local_9", true),
        ("local_", false),
        ("Local_9", false),
        ("local_9G", false),
        ("cse_9ba4", false),
        ("bogus", false),
    ] {
        assert_eq!(session_id(text), admitted, "{text}");
    }
}

/// The board id shape admits exactly what Board reads as a board's id.
#[test]
fn the_board_id_shape_admits_what_board_reads_as_a_board_id_and_refuses_its_twins() {
    let schema =
        board_validate::Schema::compile(schema_of::<BoardId>(SchemaSettings::draft2020_12()))
            .unwrap();
    for text in [
        "01h8xgjwbwbkphmq0aqfj1kzy6",
        "7zzzzzzzzzzzzzzzzzzzzzzzzz",
        "81h8xgjwbwbkphmq0aqfj1kzy6",
        "01H8XGJWBWBKPHMQ0AQFJ1KZY6",
        "01h8xgjwbwbkphmq0aqfj1kzyu",
        "01h8xgjwbwbkphmq0aqfj1kzy",
    ] {
        assert_eq!(
            schema.validate(&json!(text)).is_ok(),
            text.parse::<board_model::BoardId>().is_ok(),
            "{text}"
        );
    }
}

/// A difference reference names a conformance record and one difference's
/// id in it, a slug, and nothing else.
#[test]
fn a_difference_reference_without_its_record_or_with_a_bad_id_is_refused_and_its_twin_is_admitted()
{
    let code = refusal_of::<DifferenceRef>();
    let invalid = Some(board_model::Code::RecordInvalid);
    let admitted = json!({"conformance": "/changes/t/conformance/1", "difference": "graph-axis"});
    for refused in [
        json!({"difference": "graph-axis"}),
        json!({"conformance": "/changes/t/conformance/1"}),
        json!({"conformance": "/changes/t/conformance/1", "difference": "Graph axis"}),
        json!({"conformance": "/changes/t/conformance/1", "difference": "graph", "element": "x"}),
    ] {
        assert_eq!((code(refused.clone()), &refused), (invalid, &refused));
    }
    assert_eq!(code(admitted.clone()), None);
    let schema = schema_of::<DifferenceRef>(SchemaSettings::draft2020_12());
    assert_eq!(
        schema["properties"]["conformance"]["x-board-type"],
        json!("changes/conformance/v1")
    );
    assert_eq!(
        registry()["DifferenceRef"]["properties"],
        schema["properties"]
    );
}

/// A host path is absolute and normalised: it starts with `/`, has no empty,
/// `.` or `..` segment and no trailing `/`, and Board's check of a string
/// agrees with its schema.
#[test]
fn a_host_path_that_is_relative_or_not_normalised_is_refused_and_its_twin_is_admitted() {
    let code = refusal_of::<HostPath>();
    let invalid = Some(board_model::Code::RecordInvalid);
    for (refused, admitted) in [
        ("Users/o/Code/board", "/Users/o/Code/board"),
        ("/Users/o/Code/board/", "/"),
        ("/Users//o", "/Users/o"),
        ("/Users/./o", "/Users/.o"),
        ("/Users/../o", "/Users/..o/board"),
        ("", "/private/tmp/b"),
    ] {
        assert_eq!((refused, code(json!(refused))), (refused, invalid));
        assert_eq!((admitted, code(json!(admitted))), (admitted, None));
    }
}

#[test]
fn the_tree_codes_keep_their_spellings() {
    assert_eq!(
        TREE_CODES,
        [
            "board::ref::dangling",
            "board::ref::unreadable",
            "board::ref::wrong_type",
            "board::ref::through_mount",
        ]
    );
}
