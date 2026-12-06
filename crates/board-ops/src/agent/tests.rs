//! An agent's variable is read, and an unset or malformed one is refused in
//! the plugin's namespace.

use super::*;

#[test]
fn an_unset_or_malformed_variable_is_refused_and_an_array_naming_a_program_is_read() {
    let named = |value: Option<&str>| {
        Agent::named(
            "example",
            "EXAMPLE_AGENT",
            value.map(OsString::from).as_ref(),
        )
    };
    assert_eq!(named(None).unwrap_err().code, "example::agent::not_set");
    for value in [
        "claude -p",
        "[]",
        "[\"\"]",
        "[\"claude\", 1]",
        "[\"x\", \"secret\"",
    ] {
        let refused = named(Some(value)).unwrap_err();
        assert_eq!(refused.code, "example::agent::invalid", "{value}");
        assert!(!refused.message.contains("secret"), "{}", refused.message);
    }
    let agent = named(Some(r#"["claude", "--tools", ""]"#)).unwrap();
    assert_eq!(agent.argv, ["claude", "--tools", ""]);
}
