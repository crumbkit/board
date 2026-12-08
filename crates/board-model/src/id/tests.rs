use super::*;

#[test]
fn a_board_id_spells_its_128_bits_as_26_lowercase_crockford_characters() {
    for (bytes, text) in [
        ([0; 16], "00000000000000000000000000"),
        ([0xff; 16], "7zzzzzzzzzzzzzzzzzzzzzzzzz"),
        (1_u128.to_be_bytes(), "00000000000000000000000001"),
        (32_u128.to_be_bytes(), "00000000000000000000000010"),
    ] {
        let id = BoardId::from_bytes(bytes);
        assert_eq!(id.as_str(), text);
        assert_eq!(text.parse::<BoardId>(), Ok(id));
    }
}

#[test]
fn a_board_id_serializes_as_its_text_and_deserializes_under_the_same_rules() {
    let id: BoardId = serde_json::from_str(r#""01h8xgjwbwbkphmq0aqfj1kzy6""#).unwrap();
    assert_eq!(id.to_string(), "01h8xgjwbwbkphmq0aqfj1kzy6");
    assert_eq!(
        serde_json::to_string(&id).unwrap(),
        r#""01h8xgjwbwbkphmq0aqfj1kzy6""#
    );
    assert!(serde_json::from_str::<BoardId>(r#""01H8XGJWBWBKPHMQ0AQFJ1KZY6""#).is_err());
}

#[test]
fn text_that_is_not_a_canonical_id_is_no_board_id_and_says_so_by_its_key() {
    for refused in [
        "",
        "team",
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
        let error = refused.parse::<BoardId>().unwrap_err();
        assert!(error.to_string().starts_with("`board_id`"), "{error}");
        assert!(serde_json::from_value::<BoardId>(serde_json::json!(refused)).is_err());
    }
}
