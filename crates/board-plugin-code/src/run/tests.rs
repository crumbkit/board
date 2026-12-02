use std::cell::RefCell;

use serde_json::json;
use starlark::environment::GlobalsBuilder;
use starlark::eval::Evaluator;
use starlark::starlark_module;
use starlark::values::none::NoneType;

use super::*;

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

#[test]
fn a_builtin_writes_into_the_host_state_the_run_was_given() {
    let limits = Limits::default();
    let program = Program::parse("notes.star", SOURCE, &limits).expect("parses");
    let state = HostState(Notes::default());
    let runtime = Runtime::with(notes);
    let returned = runtime.run(&program, "f", &json!({"text": "kept"}), &state, &limits);
    assert_eq!(returned.map(|r| r.output), Ok(json!({})));
    assert_eq!(state.0.into_inner(), vec!["kept".to_owned()]);
}

#[test]
fn a_builtin_given_host_state_of_another_type_fails_the_run() {
    let limits = Limits::default();
    let program = Program::parse("notes.star", SOURCE, &limits).expect("parses");
    let runtime = Runtime::with(notes);
    let error = runtime
        .run(
            &program,
            "f",
            &json!({"text": "lost"}),
            &HostState(7_u8),
            &limits,
        )
        .expect_err("the builtin finds no notes");
    assert_eq!(error.code(), "board::plugin::run_failed");
    assert!(error.to_string().contains("host state"), "{error}");
}

#[test]
fn a_run_after_a_memory_refusal_on_the_same_thread_has_the_whole_heap_again() {
    let limits = Limits {
        heap_bytes: 8 << 20,
        ..Limits::default()
    };
    let grow = "def f(input):\n    return {'n': len([i for i in range(input['n'])])}\n";
    let program = Program::parse("grow.star", grow, &limits).expect("parses");
    let runtime = Runtime::new();
    let state = HostState(());
    let over = runtime.run(&program, "f", &json!({"n": 10_000_000}), &state, &limits);
    assert_eq!(over.map_err(|e| e.code()), Err("board::plugin::run_memory"));
    let within = runtime.run(&program, "f", &json!({"n": 100_000}), &state, &limits);
    assert_eq!(within.map(|r| r.output), Ok(json!({"n": 100_000})));
}

#[test]
fn bolero_any_source_is_refused_with_a_code_or_runs_and_never_panics() {
    let limits = Limits {
        heap_bytes: 4 << 20,
        deadline: std::time::Duration::from_millis(50),
        ..Limits::default()
    };
    // The runtime's globals are only read, so a panic cannot leave them torn.
    let runtime = std::panic::AssertUnwindSafe(Runtime::new());
    bolero::check!().for_each(|bytes: &[u8]| {
        let source = String::from_utf8_lossy(bytes);
        let Ok(program) = Program::parse("fuzz.star", &source, &limits) else {
            return;
        };
        if let Err(error) = runtime.run(&program, "f", &json!({}), &HostState(()), &limits) {
            assert!(error.code().starts_with("board::plugin::"), "{error}");
        }
    });
}
