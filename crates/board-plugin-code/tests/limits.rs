//! Each per-call limit refuses plugin code cleanly, and the next run in the
//! same process passes.

use std::time::{Duration, Instant};

use board_plugin_code::{HostState, Limits, Program, RunError, Runtime};
use serde_json::{Value, json};

const PROBES: &str = include_str!("probes.star");

/// Plugin code that does ordinary work well inside every limit.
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
    assert_eq!(error.code(), "board::plugin::run_memory", "{name}: {error}");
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
    assert_eq!(error.code(), "board::plugin::run_deadline", "{error}");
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
fn a_capability_timeout_raises_the_deadline_up_to_30_s() {
    let limits = Limits::default();
    assert_eq!(limits.deadline, Duration::from_secs(2));
    let raised = Limits::default().with_timeout(Duration::from_secs(10));
    assert_eq!(raised.deadline, Duration::from_secs(10));
    let capped = Limits::default().with_timeout(Duration::from_secs(300));
    assert_eq!(capped.deadline, Duration::from_secs(30));
    let lower = Limits::default().with_timeout(Duration::from_millis(1));
    assert_eq!(lower.deadline, Duration::from_secs(2));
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
    assert_eq!(error.code(), "board::plugin::run_failed", "{error}");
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
    assert_eq!(error.code(), "board::plugin::code_invalid");
    assert!(error.to_string().contains("262145"), "{error}");
}

#[test]
fn a_syntax_error_is_invalid_and_names_its_line_and_valid_source_parses() {
    let limits = Limits::default();
    let error = Program::parse("bad.star", "def f(input):\n    return {\n\n", &limits)
        .expect_err("does not parse");
    assert_eq!(error.code(), "board::plugin::code_invalid");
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
    assert_eq!(error.code(), "board::plugin::code_invalid");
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
        missing.map_err(|e| e.code()),
        Err("board::plugin::code_invalid")
    );
    let defined = runtime.run(&program, "f", &json!({}), &host, &limits);
    assert_eq!(defined.map(|r| r.output), Ok(json!({"ok": true})));
}

#[test]
fn a_starlark_error_is_failed_and_names_its_line() {
    let source = "def f(input):\n    x = {}\n    return x['missing']\n";
    let error = run(source, &Limits::default()).expect_err("fails");
    assert_eq!(error.code(), "board::plugin::run_failed");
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
    assert_eq!(error.code(), "board::plugin::run_output");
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

/// Prints `line` 500 times, the line built once on the heap.
fn print_500(line: &str) -> String {
    format!(
        "def f(input):\n    s = {line}\n    for i in range(500):\n        print(s)\n    return 1\n"
    )
}

#[test]
fn printing_a_1_mib_string_500_times_is_refused_for_memory_and_500_short_lines_return() {
    let error = run(&print_500("'a' * (1 << 20)"), &Limits::default())
        .expect_err("the printed text passes the heap cap");
    assert_eq!(error.code(), "board::plugin::run_memory", "{error}");
    assert_eq!(error.line(), Some(4), "{error}");
    assert_next_run_passes();
    let limits = Limits::default();
    let program = Program::parse("p.star", &print_500("'a' * 100"), &limits).expect("parses");
    let returned = Runtime::new()
        .run(&program, "f", &json!({}), &HostState(()), &limits)
        .expect("500 short lines fit");
    assert_eq!(returned.printed.len(), 500);
    assert_eq!(returned.output, json!(1));
}

#[test]
fn a_value_json_cannot_hold_is_failed_and_a_dict_of_json_values_returns() {
    let error = run("def f(input):\n    return {'f': f}\n", &Limits::default())
        .expect_err("a function is not JSON");
    assert_eq!(error.code(), "board::plugin::run_failed");
    let ok = run(
        "def f(input):\n    return {'n': 1.5, 'l': [None, True]}\n",
        &Limits::default(),
    );
    assert_eq!(ok, Ok(json!({"n": 1.5, "l": [null, true]})));
}

/// Runs the probe `name` within `limits`, which must refuse it with `code`
/// well before the deadline and before the JSON it asks for is built.
fn assert_refused_fast_then_next_passes(name: &str, code: &str, limits: &Limits) {
    let started = Instant::now();
    let error = run(&probe(name), limits).expect_err("the probe is refused");
    let took = started.elapsed();
    assert_eq!(error.code(), code, "{name}: {error}");
    assert!(
        took < Duration::from_secs(2),
        "{name} stopped after {took:?}"
    );
    assert_next_run_passes();
}

#[test]
fn output_of_nested_references_is_refused_while_it_is_written_and_the_next_run_passes() {
    let limits = Limits::default();
    assert_refused_fast_then_next_passes(
        "nested_refs_output",
        "board::plugin::run_output",
        &limits,
    );
}

#[test]
fn json_encode_of_nested_references_is_refused_for_memory_and_the_next_run_passes() {
    // The refusal comes once the JSON and the heap pass the cap, so a 16 MiB
    // cap keeps the test quick in a debug build.
    let limits = Limits {
        heap_bytes: 16 << 20,
        ..Limits::default()
    };
    assert_refused_fast_then_next_passes(
        "nested_refs_encode",
        "board::plugin::run_memory",
        &limits,
    );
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
    assert_eq!(over.map_err(|e| e.code()), Err("board::plugin::run_memory"));
    let small = json!({"l": vec!["x"; 100]});
    let within = runtime.run(&program, "f", &small, &HostState(()), &limits);
    assert_eq!(within.map(|r| r.output), Ok(json!({"n": 100})));
}

#[test]
fn json_decode_of_text_too_long_for_the_heap_left_is_refused_before_it_parses_and_shorter_text_decodes()
 {
    let decoding = |elements: usize| {
        format!(
            "def f(input):\n    text = '[' + '0,' * {elements} + '0]'\n    return {{'n': len(json.decode(text))}}\n"
        )
    };
    let error = run(&decoding(3_000_000), &Limits::default()).expect_err("refused");
    assert_eq!(error.code(), "board::plugin::run_memory", "{error}");
    assert_eq!(error.line(), Some(3), "{error}");
    assert_eq!(
        run(&decoding(100_000), &Limits::default()),
        Ok(json!({"n": 100_001}))
    );
    assert_next_run_passes();
}

/// Runs `body` as the function `f`, on the default limits.
fn run_body(body: &str) -> Result<Value, RunError> {
    run(&format!("def f(input):\n{body}"), &Limits::default())
}

/// Builtins that build a Rust buffer for each piece of a string or each
/// item of an iterable before the heap holds the result: each is refused
/// for memory once that buffer would pass the 64 MiB heap cap, and the
/// same call on a small input returns. Without the hold, each of these
/// returned while the process held more than the cap: the split of 4 MiB of
/// commas built 64 MiB of slices beside a 32 MiB list.
const BUFFERS: [(&str, &str, &str); 9] = [
    (
        "split on one byte",
        "    s = ',' * {n}\n    return len(s.split(','))\n",
        "4 << 20",
    ),
    (
        "split on two bytes",
        "    s = ',;' * {n}\n    return len(s.split(',;'))\n",
        "4 << 20",
    ),
    (
        "rsplit",
        "    s = ',' * {n}\n    return len(s.rsplit(','))\n",
        "4 << 20",
    ),
    (
        "splitlines",
        "    s = '\\n' * {n}\n    return len(s.splitlines())\n",
        "6 << 20",
    ),
    (
        "split on whitespace with a limit",
        "    s = 'a ' * {n}\n    return len(s.split(None, 1 << 30))\n",
        "3 << 20",
    ),
    (
        "rsplit on whitespace with a limit",
        "    s = 'a ' * {n}\n    return len(s.rsplit(None, 1 << 30))\n",
        "3 << 20",
    ),
    ("sorted", "    return len(sorted(range({n})))\n", "6 << 20"),
    (
        "sorted with a key",
        "    return len(sorted(range({n}), key = lambda x: -x))\n",
        "6 << 20",
    ),
    (
        "a slice with a step",
        "    s = 'a' * {n}\n    return len(s[::2])\n",
        "20 << 20",
    ),
];

#[test]
fn a_builtin_whose_rust_buffer_would_pass_the_heap_cap_is_refused_for_memory_and_a_small_one_returns()
 {
    let mut wrong = Vec::new();
    for (name, body, n) in BUFFERS {
        let large = run_body(&body.replace("{n}", &format!("({n})")));
        if large.as_ref().err().map(RunError::code) != Some("board::plugin::run_memory") {
            wrong.push(format!("{name}: {large:?}"));
        }
        let small = run_body(&body.replace("{n}", "100"));
        assert!(small.is_ok(), "{name}: {small:?}");
    }
    assert!(
        wrong.is_empty(),
        "not refused for memory:\n{}",
        wrong.join("\n")
    );
    assert_next_run_passes();
}

/// reversed and sorted of a range collect it before they allocate the
/// list, so without the hold reversed(range(1 << 30)) would build 8 GiB in
/// Rust first. It is refused once the buffer passes the cap.
#[test]
fn reversing_or_sorting_a_range_of_a_billion_is_refused_for_memory_and_a_small_range_returns() {
    for call in ["reversed", "sorted"] {
        let error = run_body(&format!("    return len({call}(range(1 << 30)))\n")).expect_err(call);
        assert_eq!(error.code(), "board::plugin::run_memory", "{call}: {error}");
        let small = run_body(&format!("    return len({call}(range(100)))\n"));
        assert_eq!(small.ok(), Some(json!(100)), "{call}");
    }
}

/// The reviewer's measurement: a split of 30 MiB of commas peaked at
/// 607 MB before it was refused. It is still refused, now before the
/// slices are built; the string alone returns.
#[test]
fn a_split_of_30_mib_of_commas_is_refused_for_memory_and_the_string_alone_returns() {
    let error = run_body("    s = ',' * (30 << 20)\n    x = s.split(',')\n    return 1\n")
        .expect_err("refused");
    assert_eq!(error.code(), "board::plugin::run_memory", "{error}");
    let alone = run_body("    s = ',' * (30 << 20)\n    return len(s)\n");
    assert_eq!(alone.ok(), Some(json!(30 << 20)));
}

/// Constant folding may compute `"%s!" % "..."` while it compiles. When the
/// result would pass the cap, the fold's error is discarded and the
/// expression is compiled to run later; at run time it is refused for
/// memory at its line, and the next run passes. With room, it folds and
/// returns.
#[test]
fn a_percent_too_large_to_fold_under_the_heap_cap_is_refused_for_memory_when_it_runs() {
    let literal = "x".repeat(100 << 10);
    let source = format!("def f(input):\n    return len(\"%s!\" % \"{literal}\")\n");
    let small = Limits {
        heap_bytes: 150 << 10,
        ..Limits::default()
    };
    let error = run(&source, &small).expect_err("refused");
    assert_eq!(error.code(), "board::plugin::run_memory", "{error}");
    assert_eq!(error.line(), Some(2), "{error}");
    assert_next_run_passes();
    let output = run(&source, &Limits::default()).expect("runs");
    assert_eq!(output, json!((100 << 10) + 1));
}
