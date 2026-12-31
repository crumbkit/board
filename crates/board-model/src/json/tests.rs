use serde_json::json;

use super::*;

fn code(bytes: &[u8]) -> Code {
    parse_json(bytes).unwrap_err().code()
}

#[test]
fn a_json_document_parses_to_its_value() {
    let value = parse_json(br#"{"b": [1, 2.5, "x", null, true], "a": {}}"#).unwrap();
    assert_eq!(value, json!({"a": {}, "b": [1, 2.5, "x", null, true]}));
}

#[test]
fn a_document_over_16_mib_is_too_large() {
    let fits = format!("\"{}\"", "a".repeat(MAX_RECORD_BYTES - 2));
    assert!(parse_json(fits.as_bytes()).is_ok());
    let over = format!("\"{}\"", "a".repeat(MAX_RECORD_BYTES - 1));
    assert_eq!(code(over.as_bytes()), Code::JsonTooLarge);
}

#[test]
fn a_document_must_be_utf8() {
    assert!(parse_json("\"é\"".as_bytes()).is_ok());
    assert_eq!(code(b"\"\xe9\""), Code::JsonNotUtf8);
}

#[test]
fn git_conflict_markers_are_named_as_a_bad_merge() {
    let clean = "{\n  \"a\": 1\n}\n";
    assert!(parse_json(clean.as_bytes()).is_ok());
    for conflicted in [
        "{\n<<<<<<< HEAD\n  \"a\": 1\n=======\n  \"a\": 2\n>>>>>>> other\n}\n",
        "{\n=======\n}\n",
        "{\n||||||| base\n}\n",
    ] {
        assert_eq!(
            code(conflicted.as_bytes()),
            Code::JsonMergeConflict,
            "{conflicted}"
        );
    }
    let error = parse_json(b"{\n<<<<<<< HEAD\n}").unwrap_err();
    assert_eq!(
        error.to_string(),
        "json holds a git conflict marker on line 2"
    );
}

#[test]
fn a_marker_inside_a_string_is_not_a_conflict() {
    assert!(parse_json(br#"{"a": "<<<<<<< not a marker"}"#).is_ok());
}

#[test]
fn text_that_is_not_one_json_document_does_not_parse() {
    assert!(parse_json(b"[1]").is_ok());
    for bad in [&b"[1"[..], b"[1] [2]", b"", b"{'a': 1}", b"[1,]"] {
        assert_eq!(
            code(bad),
            Code::JsonParse,
            "{}",
            String::from_utf8_lossy(bad)
        );
    }
}

#[test]
fn a_byte_order_mark_is_refused() {
    assert!(parse_json(b"{}").is_ok());
    assert_eq!(code(b"\xef\xbb\xbf{}"), Code::JsonParse);
}

#[test]
fn nesting_past_serde_jsons_limit_does_not_parse() {
    let fits = format!("{}{}", "[".repeat(100), "]".repeat(100));
    assert!(parse_json(fits.as_bytes()).is_ok());
    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    assert_eq!(code(deep.as_bytes()), Code::JsonParse);
}

#[test]
fn a_duplicate_key_at_any_depth_is_refused() {
    assert!(parse_json(br#"{"a": 1, "b": {"c": 1, "d": [{"e": 1, "f": 2}]}}"#).is_ok());
    for duplicated in [
        &br#"{"a": 1, "a": 2}"#[..],
        br#"{"b": {"c": 1, "c": 1}}"#,
        br#"{"d": [{"e": 1, "e": 2}]}"#,
    ] {
        assert_eq!(
            code(duplicated),
            Code::JsonDuplicateKey,
            "{}",
            String::from_utf8_lossy(duplicated)
        );
    }
    let error = parse_json(br#"{"a": 1, "a": 2}"#).unwrap_err();
    assert_eq!(
        error.to_string(),
        r#"json repeats the key "a" in one object"#
    );
}

#[test]
fn a_syntax_error_wins_over_a_duplicate_key() {
    assert_eq!(code(br#"{"a": 1, "a": 2"#), Code::JsonParse);
}

#[test]
fn bolero_any_bytes_parse_to_a_value_that_parses_back_to_itself() {
    bolero::check!().for_each(|bytes: &[u8]| {
        if let Ok(value) = parse_json(bytes) {
            let again = serde_json::to_vec(&value).unwrap();
            assert_eq!(parse_json(&again).unwrap(), value);
        }
    });
}

#[test]
fn a_number_parses_back_to_the_same_value_after_printing() {
    // Found by fuzzing: an integer too large for u64 parses as a float, and
    // serde_json's default float parse is not exactly rounded, so this read
    // back as 3.3032288278647182e22 instead of 3.3032288278647186e22.
    for number in ["0.1", "1e308", "5e-324", "123456789012345678"] {
        let value = parse_json(number.as_bytes()).unwrap();
        let printed = serde_json::to_vec(&value).unwrap();
        assert_eq!(parse_json(&printed).unwrap(), value, "{number}");
    }
}

#[test]
fn a_number_that_cannot_be_held_exactly_is_refused_and_its_twin_is_admitted() {
    for (refused, admitted) in [
        ("18446744073709551616", "18446744073709551615"),
        ("-9223372036854775809", "-9223372036854775808"),
        ("33032288278647188139631", "3.3032288278647186e22"),
        ("0.30000000000000000001", "0.3"),
        ("9007199254740993.0", "9007199254740992.0"),
        ("2.5e-324", "5e-324"),
        ("1.00000000000000000001", "1.00000000000000000000"),
    ] {
        let lossy = parse_json(refused.as_bytes()).unwrap_err();
        assert_eq!(lossy.code(), Code::JsonLossyNumber, "{refused}");
        assert_eq!(
            lossy.to_string(),
            format!("number {refused} cannot be held exactly")
        );
        assert!(parse_json(admitted.as_bytes()).is_ok(), "{admitted}");
    }
}

#[test]
fn a_number_inside_a_string_is_not_a_number() {
    assert!(parse_json(br#"{"18446744073709551616": "1e999 \" 2.5e-324"}"#).is_ok());
    assert_eq!(
        code(br#"{"a": "\"", "b": 18446744073709551616}"#),
        Code::JsonLossyNumber
    );
}

#[test]
fn canonical_output_matches_its_golden_bytes() {
    for (input, output) in [
        (
            &include_bytes!("golden/nesting.in.json")[..],
            &include_bytes!("golden/nesting.out.json")[..],
        ),
        (
            include_bytes!("golden/numbers.in.json"),
            include_bytes!("golden/numbers.out.json"),
        ),
        (
            include_bytes!("golden/strings.in.json"),
            include_bytes!("golden/strings.out.json"),
        ),
    ] {
        let canonical = canonical_json(&parse_json(input).unwrap());
        assert_eq!(
            canonical.as_str(),
            String::from_utf8(output.to_vec()).unwrap()
        );
    }
}

#[test]
fn canonical_output_has_no_byte_order_mark_and_ends_in_one_newline() {
    let canonical = canonical_json(&parse_json(b"{}").unwrap());
    assert_eq!(canonical.as_bytes(), b"{}\n");
}

#[test]
fn bolero_canonical_output_reads_back_as_the_same_value_and_bytes() {
    bolero::check!().for_each(|bytes: &[u8]| {
        if let Ok(value) = parse_json(bytes) {
            let canonical = canonical_json(&value);
            let again = parse_json(canonical.as_bytes()).unwrap();
            assert_eq!(again, value);
            assert_eq!(canonical_json(&again), canonical);
        }
    });
}

#[test]
fn either_of_two_equally_short_decimals_is_held_and_a_longer_one_is_refused() {
    // Found by fuzzing: each admitted input reads to a double that lies
    // exactly halfway between two shortest decimals, such as .25 between .2
    // and .3. Rust's formatter picks one and serde_json prints the other, so
    // the parse refused what canonical output wrote. One more digit makes a
    // decimal longer than the shortest, and that is still refused. So is an
    // equally short decimal that is not a tie: 9007199254740993.0 reads to
    // exactly 9007199254740992, which is 1 from it and 0 from ...992.
    for (refused, admitted) in [
        (
            &b"[777777777778788.31\t]"[..],
            &b"[777777777778788.3\t]"[..],
        ),
        (
            b"[\n\n[6060,626260000000002.31e-0]\n\n\n\n]\n\n\n",
            b"[\n\n[6060,626260000000002.3e-0]\n\n\n\n]\n\n\n",
        ),
        (b"-1133512531312535.31", b"-1133512531312535.30"),
        (b"1111111111111111.31", b"1111111111111111.3"),
        (b"9007199254740993.0", b"9007199254740992.0"),
    ] {
        assert_eq!(code(refused), Code::JsonLossyNumber);
        let value = parse_json(admitted).unwrap();
        assert_eq!(
            parse_json(&serde_json::to_vec(&value).unwrap()).unwrap(),
            value
        );
        let canonical = canonical_json(&value);
        let again = parse_json(canonical.as_bytes()).unwrap();
        assert_eq!(again, value);
        assert_eq!(canonical_json(&again), canonical);
    }
}

#[test]
fn commented_json_drops_comments_and_trailing_commas_but_keeps_strings() {
    let text = "// settings\n{\"a\": \"// x /* y */\", \"b\": [1, /* one */],\n\"c\": \"q\\\"//\", // c\n}";
    let value = parse_commented_json(text.as_bytes()).unwrap();
    assert_eq!(value, json!({"a": "// x /* y */", "b": [1], "c": "q\"//"}));
}

#[test]
fn commented_json_still_refuses_what_strict_json_refuses() {
    let commented = |text: &str| parse_commented_json(text.as_bytes()).map_err(|e| e.code());
    assert!(commented("{\"a\": 1 /* x */}").is_ok());
    assert_eq!(commented("{\"a\": 1 /* x }"), Err(Code::JsonParse));
    assert!(commented("{\"a\": 1, // x\n\"b\": 2}").is_ok());
    assert_eq!(
        commented("{\"a\": 1, // x\n\"a\": 2}"),
        Err(Code::JsonDuplicateKey)
    );
    assert!(commented("[1,]").is_ok());
    assert_eq!(commented("[1,,]"), Err(Code::JsonParse));
    assert!(commented("{\"a\": [1,],}").is_ok());
    assert_eq!(commented("{\"a\": [,],}"), Err(Code::JsonParse));
    assert_eq!(commented("{,}"), Err(Code::JsonParse));
    assert!(commented("{} // x").is_ok());
    assert_eq!(commented("{} /"), Err(Code::JsonParse));
}

#[test]
fn serde_json_private_number_key_stays_an_object_and_round_trips() {
    for raw in [
        r#"{"$serde_json::private::Number": "42"}"#,
        r#"{"$serde_json::private::Number": "hello"}"#,
        r#"{"$serde_json::private::Number": "9007199254740993.0"}"#,
        r#"{"$serde_json::private::Number": "1", "y": 2}"#,
    ] {
        let value = parse_json(raw.as_bytes()).unwrap_or_else(|e| panic!("{raw}: {e}"));
        assert!(value.is_object(), "{raw} -> {value:?}");
        let canonical = canonical_json(&value);
        let again = parse_json(canonical.as_bytes()).unwrap();
        assert_eq!(again, value, "{raw}");
        assert_eq!(canonical_json(&again), canonical, "{raw}");
    }
}

#[test]
fn an_out_of_range_number_is_a_parse_error_and_beats_a_duplicate_key() {
    assert_eq!(code(b"1e999"), Code::JsonParse);
    assert_eq!(code(br#"{"a": 1, "a": 2, "b": 1e999}"#), Code::JsonParse);
}

#[test]
fn negative_zero_keeps_its_sign_as_a_float() {
    let value = parse_json(b"-0").unwrap();
    assert_eq!(canonical_json(&value).as_str(), "-0.0\n");
    assert_eq!(parse_json(b"-0.0").unwrap(), value);
}
