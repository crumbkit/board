//! What `journeys.run --secret` saves for a secret whose JSON-escaped
//! form differs from its plain text, and for secrets printed under field
//! names the run itself uses or equal to the names of its variables, or
//! one that a command prints raw inside JSON, where it decodes to other text
//! or is written again in another spelling.

use super::*;

/// A secret holding a quote, a backslash and a line break, as a command
/// prints it inside JSON (`ESCAPED`) and as that text is written inside a
/// JSON file (`TWICE`).
const ODD: &str = "ab\"cd\\ef\ngh";
const ESCAPED: &str = r#"ab\"cd\\ef\ngh"#;
const TWICE: &str = r#"ab\\\"cd\\\\ef\\ngh"#;

/// Whether `text` holds the secret `ODD` in any of its written forms.
fn holds_odd(text: &str) -> bool {
    [ODD, ESCAPED, TWICE].iter().any(|form| text.contains(form))
}

#[test]
fn a_secret_with_a_quote_a_backslash_and_a_line_break_printed_inside_json_is_saved_as_its_name() {
    let journeys = Journeys::new();
    let deep = format!("{}\"{ESCAPED}\"{}", "[".repeat(70), "]".repeat(70));
    let steps = format!(
        "{}{}{}",
        console(
            "1. Read",
            &format!("$ printf '%s\\n' '{{\"o\": {{\"p\": \"{ESCAPED}\"}}}}'"),
            "- json: /o is object\n- keep: k = /o\n",
        ),
        console(
            "2. Deep",
            &format!("$ printf '%s\\n' '{{\"d\": {deep}}}'"),
            "- json: /d is array\n",
        ),
        console("3. Fill", "$ echo '{k}'", "- json: /q = {k}\n")
    );
    let path = journeys.journey("j", "reads", &steps);
    let out = journeys.out("j");
    let secret = format!("t={ODD}");
    let (summary, printed) = journeys.printed_run(&path, &out, &["--secret", &secret]);
    assert_eq!(summary["verdict"], "fail", "{summary}");
    assert_eq!(summary["steps"][0]["verdict"], "pass", "{summary}");
    assert_eq!(summary["steps"][1]["verdict"], "pass", "{summary}");
    let kept = "{\"p\":\"{t}\"}";
    assert_eq!(
        summary["steps"][2]["failed"],
        json!([format!("json: /q = {kept}")])
    );
    assert!(!holds_odd(&printed), "{printed}");
    assert!(!holds_odd(&summary.to_string()), "{summary}");
    assert!(!holds_odd(&out_files(&out)));
    assert!(!holds_odd(&journeys.recorded(&out)));
    let written = steps_file(&out);
    let first = &written["steps"][0];
    assert_eq!(first["checks"][1]["got"], json!([{"p": "{t}"}]), "{first}");
    assert_eq!(
        first["commands"][0]["stdout"],
        "{\"o\": {\"p\": \"{t}\"}}\n"
    );
    assert_eq!(written["vars"]["k"], kept, "{written}");
    let third = &written["steps"][2];
    assert_eq!(third["commands"][0]["command"], format!("echo '{kept}'"));
    assert_eq!(third["commands"][0]["stdout"], format!("{kept}\n"));
    let deep_got = written["steps"][1]["checks"][1]["got"].to_string();
    assert!(deep_got.contains("{t}"), "{deep_got}");
}

#[test]
fn a_secret_printed_under_a_field_named_like_the_runs_own_fields_is_saved_as_its_name() {
    let journeys = Journeys::new();
    let block = format!(
        "$ echo '{{\"o\": {{\"id\": \"{SECRET}\", \"status\": \"{SECRET}\", \"verdict\": \"{SECRET}\"}}}}'"
    );
    let lines = "- json: /o is object\n- keep: o = /o\n";
    let path = journeys.journey("j", "reads", &console("1. Read", &block, lines));
    let out = journeys.out("j");
    let secret = format!("t={SECRET}");
    let (summary, printed) = journeys.printed_run(&path, &out, &["--secret", &secret]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert!(!printed.contains(SECRET), "{printed}");
    assert!(!out_files(&out).contains(SECRET));
    assert!(!journeys.recorded(&out).contains(SECRET));
    let written = steps_file(&out);
    let got = &written["steps"][0]["checks"][1]["got"];
    assert_eq!(
        got,
        &json!([{"id": "{t}", "status": "{t}", "verdict": "{t}"}]),
        "{got}"
    );
    assert_eq!(
        written["vars"]["o"],
        json!({"id": "{t}", "status": "{t}", "verdict": "{t}"}).to_string()
    );
}

#[test]
fn a_secret_equal_to_a_variable_name_leaves_the_names_in_vars_whole() {
    let journeys = Journeys::new();
    let steps = console("1. Keep", "$ echo '{\"a\": \"x\"}'", "- keep: kept = /a\n");
    let path = journeys.journey("j", "reads", &steps);
    let out = journeys.out("j");
    let (summary, _) =
        journeys.printed_run(&path, &out, &["--secret", "s=kept", "--secret", "r=run"]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    let vars = &steps_file(&out)["vars"];
    let mut names: Vec<&String> = vars.as_object().unwrap().keys().collect();
    names.sort();
    assert_eq!(names, ["kept", "run"], "{vars}");
    assert_eq!(vars["kept"], "x", "{vars}");
}

#[test]
fn a_secret_holding_a_json_escape_printed_raw_inside_json_is_saved_as_its_name() {
    let journeys = Journeys::new();
    let raw = r"pa\nss-marker-q7z";
    let block = format!("$ printf '%s\\n' '{{\"o\": \"{raw}\"}}'");
    let lines = "- json: /o is string\n- keep: k = /o\n";
    let path = journeys.journey("j", "reads", &console("1. Read", &block, lines));
    let out = journeys.out("j");
    let secret = format!("t={raw}");
    let (summary, printed) = journeys.printed_run(&path, &out, &["--secret", &secret]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert!(!printed.contains(raw), "{printed}");
    assert!(!out_files(&out).contains(raw));
    assert!(!journeys.recorded(&out).contains(raw));
    let written = steps_file(&out);
    assert_eq!(written["vars"]["k"], "{t}", "{written}");
    assert_eq!(written["steps"][0]["checks"][1]["got"], json!(["{t}"]));
}

#[test]
fn a_secret_inside_the_journeys_changes_word_leaves_it_whole() {
    let journeys = Journeys::new();
    let path = journeys.journey("j", "reads", &echoes_the_token());
    let out = journeys.out("j");
    let secret = format!("t={SECRET}");
    let (summary, _) =
        journeys.printed_run(&path, &out, &["--secret", "x=ead", "--secret", &secret]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert_eq!(steps_file(&out)["changes"], "reads");
}

#[test]
fn a_secret_with_an_escape_in_another_spelling_kept_as_json_text_is_saved_as_its_name() {
    let journeys = Journeys::new();
    let raw = r"ab\u000acd-marker-q7z";
    let respelled = r"ab\ncd-marker-q7z";
    let block = format!("$ printf '%s\\n' '{{\"o\": {{\"p\": \"{raw}\"}}}}'");
    let lines = "- json: /o is object\n- keep: k = /o\n";
    let path = journeys.journey("j", "reads", &console("1. Read", &block, lines));
    let out = journeys.out("j");
    let secret = format!("t={raw}");
    let (summary, printed) = journeys.printed_run(&path, &out, &["--secret", &secret]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    for form in [raw, respelled] {
        assert!(!printed.contains(form), "{printed}");
        assert!(!out_files(&out).contains(form));
        assert!(!journeys.recorded(&out).contains(form));
    }
    let written = steps_file(&out);
    assert_eq!(written["vars"]["k"], "{\"p\":\"{t}\"}", "{written}");
}
