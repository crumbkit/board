use super::*;
use crate::{Kind, LogicalPath, Role, canonical_json, pointer};

const BLOB: &str = "0123456789abcdef0123456789abcdef01234567";

fn uri(text: &str) -> BoardUri {
    text.parse().unwrap()
}

fn record(target: &str) -> Value {
    serde_json::json!({
        "$type": "board/foreign/v1",
        "target": target,
        "blob": BLOB,
        "seen": "2026-12-05T10:00:00Z",
    })
}

#[test]
fn a_board_uri_names_a_board_by_id_or_remote_and_a_path_and_other_text_is_refused() {
    for text in [
        "board://~05h8xgjwbwbkphmq0aqfj1kzy6/projects/board",
        "board://crumbkit/board/docs/plan.md",
    ] {
        assert_eq!(uri(text).as_str(), text);
    }
    for text in [
        "https://example.com/projects/board",
        "board://",
        "board://~05h8xgjwbwbkphmq0aqfj1kzy6",
        "board://~05h8xgjwbwbkphmq0aqfj1kzy6/",
        "board:///projects/board",
    ] {
        assert!(text.parse::<BoardUri>().is_err(), "{text} was admitted");
    }
}

#[test]
fn a_board_uri_is_made_from_a_board_id_or_a_remote_and_a_logical_path() {
    let id: crate::BoardId = "05h8xgjwbwbkphmq0aqfj1kzy6".parse().unwrap();
    let path: LogicalPath = "/projects/board".parse().unwrap();
    assert_eq!(
        BoardUri::of_id(&id, &path).unwrap().as_str(),
        "board://~05h8xgjwbwbkphmq0aqfj1kzy6/projects/board"
    );
    assert_eq!(
        BoardUri::of_remote("crumbkit/board", &path)
            .unwrap()
            .as_str(),
        "board://crumbkit/board/projects/board"
    );
    assert!(BoardUri::of_id(&id, &LogicalPath::root()).is_err());
}

#[test]
fn the_slug_is_the_last_segment_without_its_extension_and_eight_hex_digits_of_the_targets_hash() {
    let plan = uri("board://crumbkit/board/docs/plan.md");
    let slug = slug(&plan);
    let (name, hash) = slug.split_once('-').unwrap();
    assert_eq!(name, "plan");
    assert_eq!(hash.len(), 8);
    assert!(hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(slug, super::slug(&plan), "one target gives one slug");
    let other = uri("board://crumbkit/other/docs/plan.md");
    assert_ne!(slug, super::slug(&other), "two targets give two slugs");
    assert!(super::slug(&uri("board://crumbkit/board/projects/board")).starts_with("board-"));
}

#[test]
fn a_foreign_record_reads_from_its_fields_and_writes_them_back() {
    let read = ForeignRecord::from_value(&record("board://crumbkit/board/projects/board")).unwrap();
    assert_eq!(
        read.target().as_str(),
        "board://crumbkit/board/projects/board"
    );
    assert_eq!(read.blob().to_string(), BLOB);
    assert_eq!(read.seen(), "2026-12-05T10:00:00Z");
    assert_eq!(
        read.to_value(),
        record("board://crumbkit/board/projects/board")
    );
}

#[test]
fn a_foreign_record_made_at_a_moment_holds_it_in_utc_to_the_second_and_reads_back_the_same() {
    let at = crate::moment("2026-12-05T11:00:00.75+01:00").unwrap();
    let blob = ObjectId::from_hex(BLOB).unwrap();
    let made = ForeignRecord::new(uri("board://crumbkit/board/projects/board"), blob, at);
    assert_eq!(made.seen(), "2026-12-05T10:00:00Z");
    assert_eq!(ForeignRecord::from_value(&made.to_value()).unwrap(), made);
}

#[test]
fn a_foreign_record_with_a_bad_uri_blob_or_time_or_an_extra_field_is_refused_and_its_twin_reads() {
    let good = record("board://crumbkit/board/projects/board");
    assert!(ForeignRecord::from_value(&good).is_ok());
    let mut bad = Vec::new();
    for (field, value) in [
        ("target", serde_json::json!("/projects/board")),
        ("blob", serde_json::json!("abc")),
        ("seen", serde_json::json!("yesterday")),
        ("seen", serde_json::json!("2026-12-05T10:00:00+01:00")),
        ("extra", serde_json::json!(1)),
        ("$type", serde_json::json!("board/foreign/v2")),
    ] {
        let mut changed = good.clone();
        changed[field] = value;
        bad.push(changed);
    }
    for value in bad {
        assert!(
            ForeignRecord::from_value(&value).is_err(),
            "{value} was admitted"
        );
    }
}

#[test]
fn a_foreign_record_is_a_record_of_a_known_type_and_no_pointer() {
    let bytes = canonical_json(&record("board://crumbkit/board/projects/board"));
    let classified = Role::Json.classify(Some(bytes.as_bytes()));
    assert_eq!((classified.kind(), classified.code), (Kind::Record, None));
    assert!(
        FOREIGN_TYPE
            .parse::<crate::RecordType>()
            .unwrap()
            .is_known()
    );
    assert_eq!(pointer(bytes.as_bytes()).unwrap(), None);
}

/// The committed schema holds, byte for byte, the canonical JSON of the
/// schema the struct generates. `SNAPSHOTS=overwrite` rewrites it.
#[expect(
    clippy::disallowed_methods,
    reason = "the schema file is a golden, selected and written as crumbkit-test's are"
)]
#[test]
fn the_committed_schema_is_what_the_foreign_record_struct_generates() {
    let file =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("types/board/foreign/v1.schema.json");
    let generated = canonical_json(&foreign_schema());
    if std::env::var("SNAPSHOTS").as_deref() == Ok("overwrite") {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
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
