use super::*;

#[test]
fn a_parse_thread_that_cannot_start_is_a_resource_refusal_and_one_that_starts_parses() {
    let limits = Limits::default();
    // No machine can reserve a petabyte of stack for one thread.
    let error = parse_on("main.star", "x = 1\n", &limits, 1 << 50).expect_err("not started");
    assert_eq!(error.code(), "board::plugin::parser_unavailable", "{error}");
    assert_eq!(error.line(), None);
    assert!(error.to_string().contains("main.star"), "{error}");
    assert!(error.to_string().contains("thread"), "{error}");
    let parsed = parse_on("main.star", "x = 1\n", &limits, PARSE_STACK);
    assert!(parsed.is_ok(), "{parsed:?}");
}
