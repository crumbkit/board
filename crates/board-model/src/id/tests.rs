use super::*;

#[test]
fn an_id_is_26_lowercase_crockford_characters_of_128_bits() {
    let id = RecordId::from_bits(0);
    assert_eq!(id.as_str(), "00000000000000000000000000");
    let id = RecordId::from_bits(u128::MAX);
    assert_eq!(id.as_str(), "7zzzzzzzzzzzzzzzzzzzzzzzzz");
    let id = RecordId::from_bits(0x0123_4567_89ab_cdef_fedc_ba98_7654_3210);
    assert_eq!(id.as_str().len(), ID_CHARS);
    assert_eq!(id.as_str().parse::<RecordId>(), Ok(id.clone()));
    assert_eq!(id.bits(), 0x0123_4567_89ab_cdef_fedc_ba98_7654_3210);
}

#[test]
fn every_bit_pattern_reads_back_as_itself() {
    for bits in [
        1,
        31,
        32,
        1 << 64,
        u128::MAX - 1,
        0x8000_0000_0000_0000_0000_0000_0000_0000,
    ] {
        let id = RecordId::from_bits(bits);
        assert_eq!(id.as_str().parse::<RecordId>().unwrap().bits(), bits);
    }
}

#[test]
fn text_that_is_not_a_canonical_id_is_malformed() {
    let good = "01h8xgjwbwbkphmq0aqfj1kzy6";
    assert!(good.parse::<RecordId>().is_ok());
    for refused in [
        "",
        "01h8xgjwbwbkphmq0aqfj1kzy",
        "01h8xgjwbwbkphmq0aqfj1kzy60",
        "01H8XGJWBWBKPHMQ0AQFJ1KZY6",
        "01h8xgjwbwbkphmq0aqfj1kzyi",
        "01h8xgjwbwbkphmq0aqfj1kzyl",
        "01h8xgjwbwbkphmq0aqfj1kzyo",
        "01h8xgjwbwbkphmq0aqfj1kzyu",
        "81h8xgjwbwbkphmq0aqfj1kzy6",
        "01h8xgjwbwbkphmq0aqfj1kz-6",
    ] {
        let error = refused.parse::<RecordId>().unwrap_err();
        assert_eq!(error.code(), Code::IdMalformed, "{refused:?}");
    }
}

#[test]
fn an_id_serializes_as_its_text_and_deserializes_under_the_same_rules() {
    let id: RecordId = serde_json::from_str(r#""01h8xgjwbwbkphmq0aqfj1kzy6""#).unwrap();
    assert_eq!(
        serde_json::to_string(&id).unwrap(),
        r#""01h8xgjwbwbkphmq0aqfj1kzy6""#
    );
    assert!(serde_json::from_str::<RecordId>(r#""01H8XGJWBWBKPHMQ0AQFJ1KZY6""#).is_err());
}

#[test]
fn only_a_record_type_other_than_the_config_takes_an_id() {
    assert!(takes_id(&"lr/task/v1".parse().unwrap()));
    assert!(takes_id(&"board/mount/v1".parse().unwrap()));
    assert!(!takes_id(&crate::CONFIG_TYPE.parse().unwrap()));
}

#[test]
fn a_record_read_without_its_id_parses_as_a_type_that_denies_unknown_fields_and_one_with_it_does_not()
 {
    let held = serde_json::json!({"$type": "board/repo/v1", "remote": "example-org/lib", "$id": "01h8xgjwbwbkphmq0aqfj1kzy6"});
    assert!(crate::Repo::from_value(&held).is_err());
    let read = record_without_id(held.to_string().as_bytes()).unwrap();
    assert_eq!(
        read,
        serde_json::json!({"$type": "board/repo/v1", "remote": "example-org/lib"})
    );
    assert!(crate::Repo::from_value(&read).is_ok());
    // A record without an id, or holding a malformed one, reads the same.
    let plain = r#"{"$type": "board/repo/v1", "remote": "example-org/lib"}"#;
    assert_eq!(record_without_id(plain.as_bytes()).unwrap(), read);
    let malformed = r#"{"$type": "board/repo/v1", "remote": "example-org/lib", "$id": 3}"#;
    assert_eq!(record_without_id(malformed.as_bytes()).unwrap(), read);
    assert!(record_without_id(b"not json").is_err());
}

#[test]
fn a_board_id_reads_and_spells_as_a_record_id_does() {
    let id: BoardId = "01h8xgjwbwbkphmq0aqfj1kzy6".parse().unwrap();
    assert_eq!(id.as_str(), "01h8xgjwbwbkphmq0aqfj1kzy6");
    assert_eq!(id.to_string(), "01h8xgjwbwbkphmq0aqfj1kzy6");
    let drawn = BoardId::from_bytes([0xab; 16]);
    assert_eq!(drawn.as_str().len(), ID_CHARS);
    assert_eq!(drawn.as_str().parse::<BoardId>(), Ok(drawn.clone()));
    assert_eq!(
        serde_json::to_string(&id).unwrap(),
        r#""01h8xgjwbwbkphmq0aqfj1kzy6""#
    );
}

#[test]
fn text_that_is_not_a_canonical_id_is_no_board_id_and_says_so_by_its_key() {
    for refused in [
        "",
        "team",
        "01H8XGJWBWBKPHMQ0AQFJ1KZY6",
        "81h8xgjwbwbkphmq0aqfj1kzy6",
    ] {
        let error = refused.parse::<BoardId>().unwrap_err();
        assert!(error.to_string().starts_with("`board_id`"), "{error}");
        assert!(serde_json::from_value::<BoardId>(serde_json::json!(refused)).is_err());
    }
}
