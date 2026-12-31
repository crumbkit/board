use std::cell::RefCell;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use starlark::environment::GlobalsBuilder;
use starlark::eval::Evaluator;
use starlark::starlark_module;
use starlark::values::none::NoneType;

use super::*;
use crate::MAX_CEILING;

/// Lines a test builtin records into the run's host state.
type Notes = RefCell<Vec<String>>;

#[starlark_module]
fn notes(builder: &mut GlobalsBuilder) {
    fn note(text: &str, eval: &mut Evaluator) -> starlark::Result<NoneType> {
        host::<Notes>(eval)?.borrow_mut().push(text.to_owned());
        Ok(NoneType)
    }
}

const SOURCE: &str = "def f(input):\n    note(input['text'])\n    return {}\n";

/// A plugin's starlark source that does ordinary work well inside every limit.
const NORMAL: &str = "\
def f(input):
    d = {}
    for i in range(1000):
        d['k%d' % i] = {'n': i, 'tags': ['a', 'b']}
    return {'count': len(d), 'echo': input['echo']}
";

fn run(source: &str, limits: &Limits) -> Result<Value, RunError> {
    let program = Program::parse("probe.star", source, limits).map_err(RunError::Code)?;
    Runtime::new()
        .run(&program, "f", &json!({"echo": "hi"}), &(), limits)
        .map(|returned| returned.output)
}

#[test]
fn a_builtin_writes_into_the_host_state_the_run_was_given() {
    let limits = Limits::default();
    let program = Program::parse("notes.star", SOURCE, &limits).expect("parses");
    let state = Notes::default();
    let runtime = Runtime::with(notes);
    let returned = runtime.run(&program, "f", &json!({"text": "kept"}), &state, &limits);
    assert_eq!(returned.map(|r| r.output), Ok(json!({})));
    assert_eq!(state.into_inner(), vec!["kept".to_owned()]);
}

#[test]
fn a_builtin_given_host_state_of_another_type_fails_the_run() {
    let limits = Limits::default();
    let program = Program::parse("notes.star", SOURCE, &limits).expect("parses");
    let runtime = Runtime::with(notes);
    let error = runtime
        .run(&program, "f", &json!({"text": "lost"}), &7_u8, &limits)
        .expect_err("the builtin finds no notes");
    assert_eq!(error.code().as_str(), "board::plugin::run_failed");
    assert!(error.to_string().contains("host state"), "{error}");
}

#[test]
fn a_board_plugin_sees_the_four_reference_codes_as_tree_codes_in_order() {
    let limits = Limits::default();
    let source = "def f(input):\n    return {'codes': TREE_CODES}\n";
    let program = Program::parse("codes.star", source, &limits).expect("parses");
    let returned = Runtime::board().run(&program, "f", &json!({}), &(), &limits);
    let codes = [
        "board::ref::dangling",
        "board::ref::unreadable",
        "board::ref::wrong_type",
        "board::ref::through_mount",
    ];
    assert_eq!(returned.map(|r| r.output), Ok(json!({ "codes": codes })));
}

#[test]
fn a_plugin_that_defines_its_own_tree_codes_reads_its_own() {
    let limits = Limits::default();
    let source = "TREE_CODES = ['mine']\n\ndef f(input):\n    return {'codes': TREE_CODES}\n";
    let program = Program::parse("codes.star", source, &limits).expect("parses");
    let returned = Runtime::board().run(&program, "f", &json!({}), &(), &limits);
    assert_eq!(returned.map(|r| r.output), Ok(json!({ "codes": ["mine"] })));
}

#[test]
fn a_loop_past_the_2_s_deadline_is_refused_and_the_next_run_passes() {
    let source = "\
def f(input):
    n = 0
    for i in range(2000000000):
        n = i % 7
    return {'n': n}
";
    let started = Instant::now();
    let error = run(source, &Limits::default()).expect_err("the loop is stopped");
    assert_eq!(
        error.code().as_str(),
        "board::plugin::run_deadline",
        "{error}"
    );
    let took = started.elapsed();
    assert!(took >= Duration::from_secs(2), "stopped after {took:?}");
    assert!(took < Duration::from_secs(10), "stopped after {took:?}");
    let output = run(NORMAL, &Limits::default()).expect("the normal run passes");
    assert_eq!(output, json!({"count": 1000, "echo": "hi"}));
}

#[test]
fn a_loop_that_ends_before_the_deadline_returns() {
    let source = "\
def f(input):
    n = 0
    for i in range(1000):
        n = i % 7
    return {'n': n}
";
    assert_eq!(run(source, &Limits::default()), Ok(json!({"n": 999 % 7})));
}

#[test]
fn a_loop_past_a_deadline_equal_to_the_ceiling_is_refused_for_the_deadline_and_a_short_one_returns()
{
    let limits = Limits {
        deadline: Duration::from_millis(300),
        wall: Duration::from_millis(300),
        ..Limits::default()
    };
    let looping = "\
def f(input):
    n = 0
    for i in range(2000000000):
        n = i % 7
    return {'n': n}
";
    let error = run(looping, &limits).expect_err("the loop is stopped");
    assert!(
        matches!(error, RunError::Deadline { .. }),
        "evaluation alone used the time, so the deadline refuses it: {error}"
    );
    let short = "def f(input):\n    return {'n': 1}\n";
    assert_eq!(run(short, &limits), Ok(json!({"n": 1})));
}

#[test]
fn a_capability_timeout_raises_the_deadline_up_to_30_s_and_sets_the_ceiling_up_to_an_hour() {
    let limits = Limits::default();
    assert_eq!(
        (limits.deadline, limits.wall),
        (Duration::from_secs(2), Duration::from_secs(30))
    );
    let raised = Limits::default().with_timeout(Duration::from_secs(10));
    assert_eq!(
        (raised.deadline, raised.wall),
        (Duration::from_secs(10), Duration::from_secs(10))
    );
    let long = Limits::default().with_timeout(Duration::from_secs(300));
    assert_eq!(
        (long.deadline, long.wall),
        (Duration::from_secs(30), Duration::from_secs(300))
    );
    let capped = Limits::default().with_timeout(Duration::from_secs(7200));
    assert_eq!(capped.wall, MAX_CEILING);
    assert_eq!(MAX_CEILING, Duration::from_secs(3600));
    let lower = Limits::default().with_timeout(Duration::from_millis(1));
    assert_eq!(
        (lower.deadline, lower.wall),
        (Duration::from_secs(2), Duration::from_secs(2))
    );
}

#[test]
fn recursion_past_200_frames_is_refused_as_failed_and_recursion_within_them_returns() {
    let source = "\
def down(n):
    if n == 0:
        return 0
    return 1 + down(n - 1)

def f(input):
    return {'depth': down(input['depth'])}
";
    let limits = Limits::default();
    let program = Program::parse("deep.star", source, &limits).expect("parses");
    let runtime = Runtime::new();
    let deep = runtime.run(&program, "f", &json!({"depth": 500}), &(), &limits);
    let error = deep.expect_err("500 frames is too deep");
    assert_eq!(
        error.code().as_str(),
        "board::plugin::run_failed",
        "{error}"
    );
    assert!(error.to_string().contains("stack"), "{error}");
    let shallow = runtime.run(&program, "f", &json!({"depth": 150}), &(), &limits);
    assert_eq!(shallow.map(|r| r.output), Ok(json!({"depth": 150})));
}

#[test]
fn source_over_256_kib_is_invalid_and_source_at_256_kib_parses() {
    let limits = Limits::default();
    let body = "def f(input):\n    return {}\n";
    let at = format!("{body}{}", "#".repeat(256 * 1024 - body.len()));
    assert_eq!(at.len(), 256 * 1024);
    assert!(Program::parse("at.star", &at, &limits).is_ok());
    let over = format!("{at}#");
    let error = Program::parse("over.star", &over, &limits).expect_err("too large");
    assert_eq!(error.code().as_str(), "board::plugin::code_invalid");
    assert!(error.to_string().contains("262145"), "{error}");
}

#[test]
fn a_syntax_error_is_invalid_and_names_its_line_and_valid_source_parses() {
    let limits = Limits::default();
    let error = Program::parse("bad.star", "def f(input):\n    return {\n\n", &limits)
        .expect_err("does not parse");
    assert_eq!(error.code().as_str(), "board::plugin::code_invalid");
    assert!(error.line().is_some(), "{error}");
    assert!(Program::parse("good.star", "def f(input):\n    return {}\n", &limits).is_ok());
}

#[test]
fn load_is_refused_as_invalid_and_the_same_code_without_it_parses() {
    let limits = Limits::default();
    let error = Program::parse(
        "load.star",
        "load('x.star', 'y')\ndef f(input):\n    return {}\n",
        &limits,
    )
    .expect_err("load is refused");
    assert_eq!(error.code().as_str(), "board::plugin::code_invalid");
    assert!(Program::parse("noload.star", "def f(input):\n    return {}\n", &limits).is_ok());
}

#[test]
fn a_function_the_code_does_not_define_is_invalid_and_one_it_defines_runs() {
    let limits = Limits::default();
    let program = Program::parse(
        "one.star",
        "def f(input):\n    return {'ok': True}\n",
        &limits,
    )
    .expect("parses");
    let runtime = Runtime::new();
    let missing = runtime.run(&program, "g", &json!({}), &(), &limits);
    assert_eq!(
        missing.map_err(|e| e.code().as_str()),
        Err("board::plugin::code_invalid")
    );
    let defined = runtime.run(&program, "f", &json!({}), &(), &limits);
    assert_eq!(defined.map(|r| r.output), Ok(json!({"ok": true})));
}

#[test]
fn a_starlark_error_is_failed_and_names_its_line() {
    let source = "def f(input):\n    x = {}\n    return x['missing']\n";
    let error = run(source, &Limits::default()).expect_err("fails");
    assert_eq!(error.code().as_str(), "board::plugin::run_failed");
    assert_eq!(error.line(), Some(3), "{error}");
}

#[test]
fn output_over_the_output_limit_is_refused_and_output_at_it_returns() {
    let limits = Limits {
        output_bytes: 20,
        ..Limits::default()
    };
    // {"s":"xxxxxxxxxxxxx"} is 21 bytes; with 12 x it is 20.
    let at = "def f(input):\n    return {'s': 'x' * 12}\n";
    assert_eq!(run(at, &limits), Ok(json!({"s": "x".repeat(12)})));
    let over = "def f(input):\n    return {'s': 'x' * 13}\n";
    let error = run(over, &limits).expect_err("too large");
    assert_eq!(error.code().as_str(), "board::plugin::run_output");
}

#[test]
fn print_goes_to_the_returned_lines_and_not_to_stderr() {
    let limits = Limits::default();
    let program = Program::parse(
        "p.star",
        "def f(input):\n    print('hello', 1)\n    return {}\n",
        &limits,
    )
    .expect("parses");
    let returned = Runtime::new()
        .run(&program, "f", &json!({}), &(), &limits)
        .expect("runs");
    assert_eq!(returned.printed, vec!["hello 1".to_owned()]);
}

#[test]
fn a_value_json_cannot_hold_is_failed_and_a_dict_of_json_values_returns() {
    let error = run("def f(input):\n    return {'f': f}\n", &Limits::default())
        .expect_err("a function is not JSON");
    assert_eq!(error.code().as_str(), "board::plugin::run_failed");
    let ok = run(
        "def f(input):\n    return {'n': 1.5, 'l': [None, True]}\n",
        &Limits::default(),
    );
    assert_eq!(ok, Ok(json!({"n": 1.5, "l": [null, true]})));
}

#[test]
fn json_encode_and_decode_of_an_ordinary_value_round_trip() {
    let source = "\
def f(input):
    text = json.encode({'a': [1, 2.5, None, True], 'b': 'x'})
    return {'text': text, 'back': json.decode(text)}
";
    assert_eq!(
        run(source, &Limits::default()),
        Ok(json!({
            "text": "{\"a\":[1,2.5,null,true],\"b\":\"x\"}",
            "back": {"a": [1, 2.5, null, true], "b": "x"},
        }))
    );
}

/// `main` with the one sibling `deep.star` holding `sibling`, run with
/// `f` within the default limits.
fn run_with_sibling(main: &str, sibling: &str) -> Result<Value, RunError> {
    let limits = Limits::default();
    let mut fetch = |file: &str| Ok((file == "deep.star").then(|| sibling.to_owned()));
    let program = Program::parse_with("/plugins/deep/main.star", main, &limits, &mut fetch)
        .map_err(RunError::Code)?;
    Runtime::new()
        .run(&program, "f", &json!({}), &(), &limits)
        .map(|returned| returned.output)
}

/// Top-level code that recurses `depth` frames deep and keeps the depth
/// as `DEPTH`.
fn deep_top_level(depth: usize) -> String {
    format!(
        "def down(n):\n    if n == 0:\n        return 0\n    return 1 + down(n - 1)\n\nDEPTH = down({depth})\n"
    )
}

#[test]
fn a_siblings_top_level_gets_the_same_200_frames_as_main_stars_and_past_them_is_refused() {
    let in_main = format!(
        "{}\ndef f(input):\n    return {{'depth': DEPTH}}\n",
        deep_top_level(150)
    );
    let main = "load('deep.star', 'DEPTH')\n\ndef f(input):\n    return {'depth': DEPTH}\n";
    assert_eq!(run_with_sibling(&in_main, ""), Ok(json!({"depth": 150})));
    assert_eq!(
        run_with_sibling(main, &deep_top_level(150)),
        Ok(json!({"depth": 150}))
    );
    let error = run_with_sibling(main, &deep_top_level(500)).expect_err("500 frames is too deep");
    assert!(error.to_string().contains("stack"), "{error}");
}

#[test]
fn a_set_holding_tuples_nested_past_128_levels_is_refused_as_too_deep() {
    let nested_set = |wraps: usize| {
        format!(
            "def f(input):\n    x = (1,)\n    for i in range({wraps}):\n        x = tuple([x])\n    return {{'s': set([x])}}\n"
        )
    };
    // Outer dict (depth 0) -> set (depth 1) -> 127 nested tuples (depths 2..=128).
    let error = run(&nested_set(126), &Limits::default()).expect_err("129 levels is too deep");
    assert!(
        matches!(error, RunError::Depth { limit: 128, .. }),
        "{error}"
    );
    assert_eq!(error.code().as_str(), "board::plugin::run_depth");
    // 125 wraps give 126 nested tuples (depths 2..=127), within the 128-level limit.
    let ok = run(&nested_set(125), &Limits::default()).expect("128 levels returns");
    assert!(ok["s"].is_array());
}

#[test]
fn json_decode_refuses_out_of_range_numbers_and_keeps_private_number_keys() {
    let with_default = "def f(input):\n    return {'v': json.decode('1e999', None)}\n";
    assert_eq!(
        run(with_default, &Limits::default()),
        Ok(json!({"v": null}))
    );
    let without_default = "def f(input):\n    return {'v': json.decode('1e999')}\n";
    let error = run(without_default, &Limits::default()).expect_err("1e999 fails without default");
    assert_eq!(
        error.code().as_str(),
        "board::plugin::run_failed",
        "{error}"
    );
    let spoof = r#"
def f(input):
    return {'v': json.decode('{"$serde_json::private::Number":"1"}')}
"#;
    assert_eq!(
        run(spoof, &Limits::default()),
        Ok(json!({"v": {"$serde_json::private::Number": "1"}}))
    );
}
