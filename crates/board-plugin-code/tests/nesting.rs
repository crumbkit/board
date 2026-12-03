//! A value nested 100,000 levels deep, of every container kind, run through
//! every builtin and operator that walks a value, ends the run cleanly or
//! returns: it never overflows the stack and aborts the process. Each case
//! has a twin 50 levels deep that runs as the language says. The lower tier
//! runs these, so they run as it does, through `Runtime::serve` on the
//! worker thread, and again through `Runtime::missing` on the caller's
//! thread, which `board plugin check` uses for the module's top level.

use std::panic::{AssertUnwindSafe, catch_unwind};

use board_plugin_code::{Ask, Ended, Limits, Program, Reach, Refusal, Runtime, Serve, Setup, Tier};
use serde_json::{Value, json};
use starlark::environment::Module;
use starlark::values::Value as StarlarkValue;
use starlark::values::memory_limit::{DepthLimitExceeded, set_depth_limit};

/// A host that answers every ask from nothing and echoes a call's input.
struct Echo;

impl Serve for Echo {
    fn answer(&mut self, ask: Ask) -> Result<Value, Refusal> {
        match ask {
            Ask::Call { input, .. } => Ok(json!({"echo": input})),
            Ask::ReadOnly { .. } => Ok(json!(true)),
            Ask::Context => Ok(json!({})),
            Ask::Records { .. } => Ok(json!([])),
            Ask::Get { .. } | Ask::Refs { .. } => Ok(Value::Null),
        }
    }
}

/// Each container kind, as the expression that wraps `x` once more on
/// round `i`.
const CONTAINERS: [(&str, &str); 5] = [
    ("list", "[x]"),
    ("dict", "{'a': x}"),
    ("tuple", "(x,)"),
    ("struct", "struct(a = x)"),
    (
        "mixed",
        "[x] if i % 4 == 0 else ({'a': x} if i % 4 == 1 else ((x,) if i % 4 == 2 else struct(a = x)))",
    ),
];

/// Each builtin and operator that walks a value, as the statement that
/// uses `x`, and `y`, built the same way, where it compares two.
const OPERATIONS: [(&str, &str); 17] = [
    ("str", "z = str(x)"),
    ("repr", "z = repr(x)"),
    ("print", "print(x)"),
    ("percent", "z = '%s %r' % (x, x)"),
    ("format", "z = '{}'.format(x)"),
    ("dict key", "z = {x: 1}"),
    ("in dict", "z = x in {}"),
    ("set", "z = set([x])"),
    ("equals", "z = x == y"),
    ("less", "z = x < y"),
    ("sorted", "z = sorted([x, y])"),
    ("json.encode", "z = json.encode(x)"),
    (
        "board.put",
        "board.put('/plugins/deep/data/a', {'$type': 'lr/note/v1', 'x': x})",
    ),
    ("board.call", "z = board.call('tasks.available', {'x': x})"),
    (
        "refuse",
        "refuse('deep::run::refused', 'no', None, fields = {'x': x})",
    ),
    ("output", "return {'x': x}"),
    (
        "time.latest",
        "z = time.latest({'cron': '0 9 * * *', 'tz': 'UTC', 'x': x}, 0)",
    ),
];

/// Plugin code that nests `x` and `y` `levels` deep with `wrap`, then runs
/// `then` on line 7.
fn source(wrap: &str, levels: usize, then: &str) -> String {
    let wrapped = wrap.replace('x', "y");
    format!(
        "def f(input):\n    x = None\n    y = None\n    for i in range({levels}):\n        x = {wrap}\n        y = {wrapped}\n    {then}\n    return {{}}\n"
    )
}

fn serve(source: &str) -> Result<Value, Ended> {
    let program = Program::parse("deep.star", source, &Limits::default()).expect("parses");
    let setup = Setup {
        reach: Reach {
            name: "deep".to_owned(),
            tier: Tier::Lower,
            writes: vec!["lr/note/v1".to_owned()],
            mounts: Vec::new(),
        },
        clock: json!({}),
    };
    // A debug build takes longer than the 2 s deadline to build 100,000
    // levels of structs twice.
    let limits = Limits::default().with_timeout(std::time::Duration::from_secs(30));
    Runtime::board()
        .serve(&program, "f", &json!({}), setup, &limits, &mut Echo)
        .map(|finished| finished.output)
}

/// Whether `ended` is a refusal that says the walk went too deep: the depth
/// limit, or starlark's own recursion limit on equality and comparison.
fn too_deep(ended: &Ended) -> bool {
    ended.code() == "board::plugin::run_depth"
        || (ended.code() == "board::plugin::run_failed"
            && ended.to_string().contains("Too many recursion levels"))
}

/// A refusal of a value 50 levels deep that the language gives whatever
/// the depth, such as hashing a list, which is unhashable.
fn semantic(ended: &Ended) -> bool {
    ended.code() == "deep::run::refused"
        || (ended.code() == "board::plugin::run_failed"
            && !too_deep(ended)
            && !ended.to_string().contains("panicked"))
}

#[test]
fn every_operation_on_every_container_100000_levels_deep_refuses_cleanly_and_50_deep_runs() {
    let mut wrong = Vec::new();
    for (kind, wrap) in CONTAINERS {
        for (name, then) in OPERATIONS {
            match serve(&source(wrap, 100_000, then)) {
                Err(ended) if too_deep(&ended) || semantic(&ended) => {}
                other => wrong.push(format!("{kind} / {name} at 100,000: {other:?}")),
            }
            match serve(&source(wrap, 50, then)) {
                Ok(_) => {}
                Err(ended) if semantic(&ended) => {}
                Err(ended) => {
                    wrong.push(format!("{kind} / {name} at 50: {} {ended}", ended.code()));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_value_100000_levels_deep_is_refused_as_too_deep_by_each_operation_that_writes_or_prints_it() {
    let walking = [
        "str",
        "repr",
        "print",
        "percent",
        "format",
        "json.encode",
        "board.put",
        "board.call",
        "refuse",
        "output",
        "time.latest",
    ];
    for (kind, wrap) in CONTAINERS {
        for (name, then) in OPERATIONS.iter().filter(|(name, _)| walking.contains(name)) {
            let ended = serve(&source(wrap, 100_000, then)).expect_err("too deep");
            assert_eq!(
                ended.code(),
                "board::plugin::run_depth",
                "{kind} / {name}: {ended}"
            );
            // The output is written once the function has returned, so its
            // refusal has no line; every other names line 7.
            let line = (*name != "output").then_some(7);
            assert_eq!(ended.line(), line, "{kind} / {name}: {ended}");
        }
    }
}

#[test]
fn debug_formatting_a_value_100000_levels_deep_unwinds_at_the_depth_limit_and_50_deep_formats() {
    // Debug runs on an 8 MiB thread, as on the worker, where 100,000
    // levels without the depth limit overflow the stack and abort.
    let formatted = std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(|| {
            Module::with_temp_heap(|module| {
                let heap = module.heap();
                let mut deep = StarlarkValue::new_none();
                let mut shallow = StarlarkValue::new_none();
                for level in 0..100_000 {
                    deep = heap.alloc(vec![deep]);
                    if level < 50 {
                        shallow = heap.alloc(vec![shallow]);
                    }
                }
                set_depth_limit(Some(128));
                let unwound = catch_unwind(AssertUnwindSafe(|| format!("{deep:?}")));
                let formatted = format!("{shallow:?}");
                set_depth_limit(None);
                let payload = unwound.expect_err("the depth limit unwinds");
                (
                    payload
                        .downcast_ref::<DepthLimitExceeded>()
                        .map(|e| e.limit),
                    formatted,
                )
            })
        })
        .expect("the thread starts")
        .join()
        .expect("the thread ends without a panic");
    assert_eq!(formatted.0, Some(128));
    assert_eq!(formatted.1.matches("None").count(), 1, "{}", formatted.1);
}

#[test]
fn hashing_a_tuple_or_struct_100000_levels_deep_is_refused_as_too_deep_and_50_deep_hashes() {
    for (kind, wrap) in [("tuple", "(x,)"), ("struct", "struct(a = x)")] {
        for then in ["z = {x: 1}", "z = x in {}", "z = set([x])"] {
            let ended = serve(&source(wrap, 100_000, then)).expect_err("too deep");
            assert_eq!(
                ended.code(),
                "board::plugin::run_depth",
                "{kind} / {then}: {ended}"
            );
            assert_eq!(ended.line(), Some(7), "{kind} / {then}: {ended}");
            assert!(serve(&source(wrap, 50, then)).is_ok(), "{kind} / {then}");
        }
    }
}

/// Plugin code whose top level builds a value `levels` deep with `wrap`,
/// passes a garbage collection, and runs `then` on the value.
fn top_level(wrap: &str, levels: usize, then: &str) -> String {
    format!(
        "def build():\n    x = None\n    for i in range({levels}):\n        x = {wrap}\n    return x\n\nX = build()\nPADDING = [0] * 100000\nY = 1\n{then}\n\ndef f(input):\n    return {{}}\n"
    )
}

#[test]
fn a_module_top_level_that_holds_a_value_100000_levels_deep_is_refused_cleanly_and_50_deep_checks()
{
    let thens = ["Z = 1", "Z = str(X)", "Z = {X: 1}", "Z = X == X"];
    for (kind, wrap) in CONTAINERS {
        for then in thens {
            let deep = top_level(wrap, 100_000, &then.replace("X == X", "X == build()"));
            let program = Program::parse("top.star", &deep, &Limits::default()).expect("parses");
            let limits = Limits::default().with_timeout(std::time::Duration::from_secs(30));
            match Runtime::board().missing(&program, &["f"], &limits) {
                Ok(missing) => assert!(missing.is_empty(), "{kind} / {then}"),
                Err(error) => assert!(
                    matches!(
                        error.code(),
                        "board::plugin::run_depth" | "board::plugin::run_failed"
                    ) && !error.to_string().contains("panicked"),
                    "{kind} / {then}: {error}"
                ),
            }
            let shallow = top_level(wrap, 50, &then.replace("X == X", "X == build()"));
            let program = Program::parse("top.star", &shallow, &Limits::default()).expect("parses");
            let checked = Runtime::board().missing(&program, &["f"], &limits);
            match checked {
                Ok(missing) => assert!(missing.is_empty(), "{kind} / {then}"),
                Err(error) => assert!(
                    error.code() == "board::plugin::run_failed"
                        && !error.to_string().contains("depth")
                        && !error.to_string().contains("recursion"),
                    "{kind} / {then} at 50: {error}"
                ),
            }
        }
    }
}
