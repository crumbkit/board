//! Source that nests too deep for starlark's parser and compiler is refused
//! before it is parsed. In a debug build, which needs several times the
//! stack of a release build, source that nests as deep as the limit allows
//! parses and checks within half the stack of a 2 MiB test thread, and
//! runs within a quarter of the worker's 8 MiB, so the limit leaves ample
//! stack on the caller's thread and on the worker.

use board_plugin_code::{HostState, Limits, Program, Runtime};
use serde_json::json;

/// The function body that nests a shape `n` times.
type Shape = fn(usize) -> String;

/// Each shape that nests, by name.
const SHAPES: [(&str, Shape); 13] = [
    ("brackets", |n| {
        format!("    return {{'x': {}{}}}\n", "[".repeat(n), "]".repeat(n))
    }),
    ("parentheses", |n| {
        format!("    return {}1{}\n", "(".repeat(n), ")".repeat(n))
    }),
    ("sum", |n| format!("    return 1{}\n", "+1".repeat(n))),
    ("unary minus", |n| {
        format!("    return {}1\n", "-".repeat(n))
    }),
    ("not", |n| format!("    return {}True\n", "not ".repeat(n))),
    ("and", |n| {
        format!("    return {}True\n", "True and ".repeat(n))
    }),
    ("attributes", |n| {
        format!("    return input{}\n", ".a".repeat(n))
    }),
    ("calls", |n| format!("    return len{}\n", "()".repeat(n))),
    ("subscripts", |n| {
        format!("    return input{}\n", "[0]".repeat(n))
    }),
    ("conditionals", |n| {
        format!("    return {}1\n", "1 if input else ".repeat(n))
    }),
    ("lambdas", |n| {
        format!("    return {}1\n", "lambda: ".repeat(n))
    }),
    ("elifs", |n| {
        let elifs: String = (1..=n)
            .map(|i| format!("    elif input == {i}:\n        pass\n"))
            .collect::<Vec<_>>()
            .concat();
        format!("    if input == 0:\n        pass\n{elifs}    return 1\n")
    }),
    ("blocks", |n| {
        let blocks: String = (0..n)
            .map(|i| format!("{}if input:\n", " ".repeat(4 + i)))
            .collect::<Vec<_>>()
            .concat();
        format!("{blocks}{}return 1\n    return 0\n", " ".repeat(4 + n))
    }),
];

fn source(shape: Shape, n: usize) -> String {
    format!("def f(input):\n{}", shape(n))
}

fn too_deep(source: &str) -> bool {
    Program::parse("deep.star", source, &Limits::default())
        .is_err_and(|error| error.code() == "board::plugin::code_deep")
}

#[test]
fn source_nested_100000_levels_deep_is_refused_as_too_deep_with_its_line_and_shallow_source_parses()
{
    for (name, shape) in SHAPES {
        let n = deepest_fitting(shape);
        let deep = source(shape, n);
        let error = Program::parse("deep.star", &deep, &Limits::default()).expect_err(name);
        assert_eq!(error.code(), "board::plugin::code_deep", "{name}: {error}");
        assert!(
            error.line().is_some_and(|line| line >= 2),
            "{name}: {error}"
        );
        assert!(error.to_string().contains("levels deep"), "{name}: {error}");
        assert!(
            Program::parse("shallow.star", &source(shape, 10), &Limits::default()).is_ok(),
            "{name}"
        );
    }
}

/// The most times, up to 100,000, `shape` nests within the source limit.
/// It searches from an estimate, because indented blocks grow with the
/// square of their depth.
fn deepest_fitting(shape: Shape) -> usize {
    let limit = Limits::default().source_bytes;
    let fits = |n| source(shape, n).len() <= limit;
    let per_level = source(shape, 100).len() / 100 + 1;
    let (mut fitting, mut over) = (1, (limit / per_level + 1).min(100_001));
    if fits(over) {
        return over.min(100_000);
    }
    while over - fitting > 1 {
        let middle = fitting + (over - fitting) / 2;
        if fits(middle) {
            fitting = middle;
        } else {
            over = middle;
        }
    }
    fitting
}

/// The most times `shape` nests within the limit.
fn deepest_admitted(shape: Shape) -> usize {
    let (mut admitted, mut refused) = (1, 300);
    assert!(!too_deep(&source(shape, admitted)));
    assert!(too_deep(&source(shape, refused)));
    while refused - admitted > 1 {
        let middle = admitted + (refused - admitted) / 2;
        if too_deep(&source(shape, middle)) {
            refused = middle;
        } else {
            admitted = middle;
        }
    }
    admitted
}

/// Runs `work` on a thread with `stack` bytes of stack, giving whether it
/// ended without a panic; an overflow aborts the test process instead.
fn on_stack(name: &str, stack: usize, work: impl FnOnce() + Send + 'static) -> bool {
    std::thread::Builder::new()
        .name(name.to_owned())
        .stack_size(stack)
        .spawn(work)
        .expect("the thread starts")
        .join()
        .is_ok()
}

#[test]
fn source_as_deep_as_the_limit_allows_checks_on_half_a_test_thread_and_runs_on_a_quarter_of_the_worker()
 {
    for (name, shape) in SHAPES {
        let n = deepest_admitted(shape);
        // Parsing runs on the caller's thread, and so does `board plugin
        // check`'s evaluation of the top level, which compiles the module.
        let deepest = source(shape, n);
        let checked = on_stack(name, 1 << 20, move || {
            let limits = Limits::default();
            let program = Program::parse("at.star", &deepest, &limits).expect("parses");
            let missing = Runtime::new().missing(&program, &["f"], &limits);
            assert_eq!(missing, Ok(Vec::new()));
        });
        assert!(checked, "{name} at {n} checks");
        // A call compiles and runs the function on the 8 MiB worker. Some
        // shapes fail when they run, such as an attribute of an int.
        let deepest = source(shape, n);
        let ran = on_stack(name, 2 << 20, move || {
            let limits = Limits::default();
            let program = Program::parse("at.star", &deepest, &limits).expect("parses");
            let _ = Runtime::new().run(&program, "f", &json!(1), &HostState(()), &limits);
        });
        assert!(ran, "{name} at {n} runs");
    }
}
