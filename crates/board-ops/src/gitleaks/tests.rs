//! The version check and the check token.

use super::{Checked, LEAD, OLDEST, Reported, version};

#[test]
fn a_version_reads_with_or_without_its_v_and_orders_by_number() {
    assert_eq!(version("8.30.1"), Some((8, 30, 1)));
    assert_eq!(version("v8.19.0\n"), Some((8, 19, 0)));
    assert!(version("8.18.4") < Some(OLDEST));
    assert!(version("8.26.1") < Some(OLDEST));
    assert!(version("8.27.0") >= Some(OLDEST));
    assert_eq!(version("dev"), None);
}

fn finding(line: u64) -> Reported {
    Reported {
        rule: "github-pat".to_owned(),
        commit: None,
        file: String::new(),
        line,
        end_line: line,
        start_column: 0,
        end_column: 0,
    }
}

/// The check token, the last line of what gitleaks reads.
fn token(checked: &Checked) -> String {
    let text = String::from_utf8(checked.bytes().to_vec()).unwrap();
    text.lines().last().unwrap().to_owned()
}

#[test]
fn a_checked_input_sits_between_the_lead_and_a_fresh_token_on_a_line_of_its_own() {
    for (input, line) in [(&b"one\ntwo\n"[..], 4), (b"one\ntwo", 4), (b"", 2)] {
        let checked = Checked::new(input).unwrap();
        let bytes = checked.bytes();
        assert!(bytes.starts_with(LEAD.as_bytes()));
        assert!(bytes[LEAD.len()..].starts_with(input));
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        assert_eq!(text.lines().count(), line, "{input:?}");
        let token = token(&checked);
        assert_eq!(token.len(), 40);
        assert_eq!(&token[..4], ["gh", "p_"].concat());
        assert!(token[4..].bytes().all(|byte| byte.is_ascii_alphanumeric()));
        assert_ne!(token, self::token(&Checked::new(input).unwrap()));
    }
}

#[test]
fn findings_drop_the_token_and_number_lines_after_the_lead_and_a_report_without_it_is_none() {
    let checked = Checked::new(b"one\ntwo\n").unwrap();
    let found = checked.found(vec![finding(3), finding(4)]).unwrap();
    assert_eq!(found, [finding(2)]);
    assert_eq!(checked.found(vec![finding(4)]), Some(Vec::new()));
    assert_eq!(checked.found(vec![finding(3)]), None);
    assert_eq!(checked.found(Vec::new()), None);
}
