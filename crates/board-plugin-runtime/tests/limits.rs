//! Each per-call limit refuses a plugin cleanly, and the next run in the
//! same process passes.

use std::time::{Duration, Instant};

use board_plugin_runtime::{HostState, Limits, MAX_CEILING, Program, RunError, Runtime};
use serde_json::{Value, json};

const PROBES: &str = include_str!("probes.star");

/// A plugin's starlark source that does ordinary work well inside every limit.
const NORMAL: &str = "\
def f(input):
    d = {}
    for i in range(1000):
        d['k%d' % i] = {'n': i, 'tags': ['a', 'b']}
    return {'count': len(d), 'echo': input['echo']}
";

fn probe(name: &str) -> String {
    PROBES
        .split("### ")
        .find_map(|block| {
            let (title, source) = block.split_once('\n')?;
            (title.trim() == name).then(|| source.to_owned())
        })
        .expect("tests/probes.star has the probe")
}

fn run(source: &str, limits: &Limits) -> Result<Value, RunError> {
    let program = Program::parse("probe.star", source, limits).map_err(RunError::Code)?;
    let host = HostState(());
    Runtime::new()
        .run(&program, "f", &json!({"echo": "hi"}), &host, limits)
        .map(|returned| returned.output)
}

fn assert_next_run_passes() {
    let output = run(NORMAL, &Limits::default()).expect("the normal run passes");
    assert_eq!(output, json!({"count": 1000, "echo": "hi"}));
}

fn assert_memory_refused_then_next_passes(name: &str) {
    let error = run(&probe(name), &Limits::default()).expect_err("the probe is refused");
    assert_eq!(
        error.code().as_str(),
        "board::plugin::run_memory",
        "{name}: {error}"
    );
    assert_next_run_passes();
}

#[test]
fn a_200_mb_string_repetition_is_refused_for_memory_and_the_next_run_passes() {
    assert_memory_refused_then_next_passes("repeat_200mb");
}

#[test]
fn a_list_grown_by_append_is_refused_for_memory_and_the_next_run_passes() {
    assert_memory_refused_then_next_passes("list_growth");
}

#[test]
fn a_400_mb_list_of_a_range_is_refused_for_memory_and_the_next_run_passes() {
    assert_memory_refused_then_next_passes("range_list_400mb");
}

#[test]
fn a_string_doubled_by_concatenation_is_refused_for_memory_and_the_next_run_passes() {
    assert_memory_refused_then_next_passes("concat_growth");
}

#[test]
fn many_large_strings_held_in_variables_are_refused_for_memory_and_the_next_run_passes() {
    assert_memory_refused_then_next_passes("many_strings_in_vars");
}

#[test]
fn a_dict_comprehension_of_50_million_entries_is_refused_for_memory_and_the_next_run_passes() {
    assert_memory_refused_then_next_passes("dict_growth");
}

#[test]
fn a_set_of_50_million_entries_is_refused_for_memory_and_the_next_run_passes() {
    assert_memory_refused_then_next_passes("set_growth");
}

#[test]
fn a_join_of_a_million_references_is_refused_for_memory_and_the_next_run_passes() {
    assert_memory_refused_then_next_passes("join_refs");
}

#[test]
fn a_replace_that_grows_a_string_thirtyfold_is_refused_for_memory_and_the_next_run_passes() {
    assert_memory_refused_then_next_passes("replace_growth");
}

#[test]
fn a_repr_of_a_million_references_is_refused_for_memory_and_the_next_run_passes() {
    assert_memory_refused_then_next_passes("repr_refs");
}

#[test]
fn a_str_of_a_million_references_is_refused_for_memory_and_the_next_run_passes() {
    assert_memory_refused_then_next_passes("format_refs");
}

#[test]
fn a_tuple_of_50_million_entries_is_refused_for_memory_and_the_next_run_passes() {
    assert_memory_refused_then_next_passes("tuple_growth");
}

#[test]
fn a_list_comprehension_of_50_million_entries_is_refused_for_memory_and_the_next_run_passes() {
    assert_memory_refused_then_next_passes("list_comprehension");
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
    assert_next_run_passes();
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
    let host = HostState(());
    let runtime = Runtime::new();
    let deep = runtime.run(&program, "f", &json!({"depth": 500}), &host, &limits);
    let error = deep.expect_err("500 frames is too deep");
    assert_eq!(
        error.code().as_str(),
        "board::plugin::run_failed",
        "{error}"
    );
    assert!(error.to_string().contains("stack"), "{error}");
    let shallow = runtime.run(&program, "f", &json!({"depth": 150}), &host, &limits);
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
    let host = HostState(());
    let runtime = Runtime::new();
    let missing = runtime.run(&program, "g", &json!({}), &host, &limits);
    assert_eq!(
        missing.map_err(|e| e.code().as_str()),
        Err("board::plugin::code_invalid")
    );
    let defined = runtime.run(&program, "f", &json!({}), &host, &limits);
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
        .run(&program, "f", &json!({}), &HostState(()), &limits)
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

#[test]
fn an_input_over_the_heap_cap_is_refused_for_memory_and_one_within_it_runs() {
    let limits = Limits {
        heap_bytes: 1 << 20,
        ..Limits::default()
    };
    let program = Program::parse(
        "in.star",
        "def f(input):\n    return {'n': len(input['l'])}\n",
        &limits,
    )
    .expect("parses");
    let runtime = Runtime::new();
    let big = json!({"l": vec!["x"; 200_000]});
    let over = runtime.run(&program, "f", &big, &HostState(()), &limits);
    assert_eq!(
        over.map_err(|e| e.code().as_str()),
        Err("board::plugin::run_memory")
    );
    let small = json!({"l": vec!["x"; 100]});
    let within = runtime.run(&program, "f", &small, &HostState(()), &limits);
    assert_eq!(within.map(|r| r.output), Ok(json!({"n": 100})));
}

/// `main` with the one sibling `deep.star` holding `sibling`, run with
/// `f` within the default limits.
fn run_with_sibling(main: &str, sibling: &str) -> Result<Value, RunError> {
    let limits = Limits::default();
    let mut fetch = |file: &str| Ok((file == "deep.star").then(|| sibling.to_owned()));
    let program = Program::parse_with("/plugins/deep/main.star", main, &limits, &mut fetch)
        .map_err(RunError::Code)?;
    Runtime::new()
        .run(&program, "f", &json!({}), &HostState(()), &limits)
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
