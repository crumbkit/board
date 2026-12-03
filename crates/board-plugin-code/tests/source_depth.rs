//! Source that nests too deep for starlark's parser and compiler is refused
//! before it is lowered, compiled or run. Every shape is refused at 100,000
//! levels, or as many as fit the source limit, and admitted 10 levels deep.
//! Source as deep as the limit allows parses and checks within half the
//! stack of a 2 MiB test thread, and runs within a quarter of the worker's
//! 8 MiB, in a debug or a release build. Source that the first gate passes
//! parses at the size limit within a quarter of the parse thread's stack.

use board_plugin_code::{HostState, Limits, PARSE_STACK, Program, Runtime};
use serde_json::json;
use starlark::syntax::{AstModule, Dialect};

/// The function body that nests a shape `n` times.
type Shape = fn(usize) -> String;

/// `open` `n` times, then `middle`, then `close` `n` times, returned.
fn nested(open: &str, middle: &str, close: &str, n: usize) -> String {
    format!("    return {}{middle}{}\n", open.repeat(n), close.repeat(n))
}

/// Each shape that nests, by name.
const SHAPES: [(&str, Shape); 32] = [
    ("brackets", |n| {
        format!("    return {{'x': {}{}}}\n", "[".repeat(n), "]".repeat(n))
    }),
    ("parentheses", |n| nested("(", "1", ")", n)),
    ("dicts", |n| nested("{1: ", "1", "}", n)),
    ("tuples", |n| nested("(1, ", "1", ")", n)),
    ("call arguments", |n| nested("str(", "1", ")", n)),
    ("sum", |n| format!("    return 1{}\n", "+1".repeat(n))),
    ("unary minus", |n| nested("-", "1", "", n)),
    ("unary minus spaced", |n| nested("- ", "1", "", n)),
    ("unary plus", |n| nested("+", "1", "", n)),
    ("bitwise not", |n| nested("~", "1", "", n)),
    ("not", |n| nested("not ", "True", "", n)),
    ("not parentheses", |n| nested("not (", "True", ")", n)),
    ("and", |n| nested("True and ", "True", "", n)),
    ("attributes", |n| {
        format!("    return input{}\n", ".a".repeat(n))
    }),
    ("calls", |n| format!("    return len{}\n", "()".repeat(n))),
    ("subscripts", |n| {
        format!("    return input{}\n", "[0]".repeat(n))
    }),
    ("conditionals", |n| nested("1 if input else ", "1", "", n)),
    ("conditions", |n| nested("1 if (", "input", ") else 1", n)),
    ("lambdas", |n| nested("lambda: ", "1", "", n)),
    ("lambdas with parameters", |n| {
        nested("lambda a,b: ", "1", "", n)
    }),
    ("lambdas with default values", |n| {
        nested("lambda a=1, b=1: ", "1", "", n)
    }),
    ("lambdas in default values", |n| {
        nested("lambda a=", "1", ": 1", n)
    }),
    ("lambdas returned by a def", |n| {
        format!(
            "    def g(a, b):\n        return {}1\n    return g\n",
            "lambda a, b: ".repeat(n)
        )
    }),
    ("comprehensions over comprehensions", |n| {
        nested("[x for x in ", "[]", "]", n)
    }),
    ("comprehensions of comprehensions", |n| {
        nested("[", "1", " for x in []]", n)
    }),
    ("assignment targets", |n| {
        format!(
            "    {}a{} = [1]\n    return a\n",
            "[".repeat(n),
            "]".repeat(n)
        )
    }),
    ("elifs", |n| {
        let elifs: String = (1..=n)
            .map(|i| format!("    elif input == {i}:\n        pass\n"))
            .collect::<Vec<_>>()
            .concat();
        format!("    if input == 0:\n        pass\n{elifs}    return 1\n")
    }),
    // The densest forms, in bytes for each level, of the chains the gate
    // does not count.
    ("dense elifs", |n| {
        format!(" if 1:0\n{} return 1\n", " elif 1:0\n".repeat(n))
    }),
    ("dense conditionals", |n| {
        format!("    return {}0\n", "0if 0else ".repeat(n))
    }),
    ("dense lambdas in default values", |n| {
        nested("lambda a=", "0", ":0", n)
    }),
    // The lexer reads `\` CR LF in a string as a line continuation.
    (
        "brackets after a string continued over a Windows line ending",
        |n| nested("'\\\r\n' + str(", "1", ")", n),
    ),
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
        let shallow = Program::parse("shallow.star", &source(shape, 10), &Limits::default());
        assert!(shallow.is_ok(), "{name}: {shallow:?}");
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

/// Shapes the first gate passes at any length, which the parser then reads
/// in full: each, at the size limit, parses within a quarter of
/// [`PARSE_STACK`].
const UNGATED: [&str; 15] = [
    "sum",
    "and",
    "attributes",
    "calls",
    "subscripts",
    "conditionals",
    "lambdas",
    "lambdas with parameters",
    "lambdas with default values",
    "lambdas in default values",
    "lambdas returned by a def",
    "elifs",
    "dense elifs",
    "dense conditionals",
    "dense lambdas in default values",
];

#[test]
fn source_the_first_gate_passes_parses_at_the_size_limit_on_a_quarter_of_the_parse_stack() {
    for (name, shape) in SHAPES {
        if !UNGATED.contains(&name) {
            continue;
        }
        let at_limit = source(shape, deepest_fitting(shape));
        let parsed = on_stack(name, PARSE_STACK / 4, move || {
            let dialect = Dialect {
                enable_load: false,
                ..Dialect::Standard
            };
            let ast = AstModule::parse("limit.star", at_limit, &dialect);
            assert!(ast.is_ok(), "parses");
        });
        assert!(parsed, "{name} parses at the size limit");
    }
}

#[test]
fn source_at_the_size_limit_that_does_not_nest_parses_and_checks() {
    let limit = Limits::default().source_bytes;
    let clause = " for a, b in []";
    let clauses = clause.repeat((limit - 100) / clause.len());
    let item = "-1, ";
    let items = item.repeat((limit - 100) / item.len());
    for (name, body) in [
        (
            "comprehension clauses",
            format!("    return [1{clauses}]\n"),
        ),
        ("list items", format!("    return [{items}]\n")),
    ] {
        let flat = format!("def f(input):\n{body}");
        assert!(flat.len() <= limit, "{name}");
        let program = Program::parse("flat.star", &flat, &Limits::default());
        let program = program.unwrap_or_else(|error| panic!("{name}: {error}"));
        let missing = Runtime::new().missing(&program, &["f"], &Limits::default());
        assert_eq!(missing, Ok(Vec::new()), "{name}");
    }
}

/// An f-string's braces hold an expression, which the parser would read
/// recursively. The dialect refuses f-strings, and the lexer refuses the
/// opening quote, so the parser never reads the braces: an f-string at the
/// size limit, with its brackets closed or not, is refused as invalid at
/// its line and parses on a 1 MiB stack. The same brackets in a plain
/// string parse.
#[test]
fn f_strings_at_the_size_limit_are_refused_as_invalid_at_their_line_on_a_small_stack() {
    let limit = Limits::default().source_bytes;
    let head = "def f(input):\n    return f\"{";
    let unclosed = format!("{head}{}", "(".repeat(limit - head.len()));
    let n = (limit - head.len() - 4) / 2;
    let balanced = format!("{head}{}1{}}}\"\n", "(".repeat(n), ")".repeat(n));
    for (name, at_limit) in [("unclosed", unclosed), ("balanced", balanced)] {
        assert!(at_limit.len() <= limit, "{name}");
        let parsed = at_limit.clone();
        let refused = on_stack(name, 1 << 20, move || {
            let dialect = Dialect {
                enable_load: false,
                ..Dialect::Standard
            };
            let error = AstModule::parse("limit.star", parsed, &dialect).expect_err("refused");
            assert!(error.to_string().contains("f-strings"), "{error}");
        });
        assert!(refused, "{name} is refused on 1 MiB");
        let error = Program::parse("limit.star", &at_limit, &Limits::default()).expect_err(name);
        assert_eq!(
            error.code(),
            "board::plugin::code_invalid",
            "{name}: {error}"
        );
        assert_eq!(error.line(), Some(2), "{name}: {error}");
    }
    let plain = format!(
        "def f(input):\n    return \"{{{}\"\n",
        "(".repeat(limit - 40)
    );
    let program = Program::parse("plain.star", &plain, &Limits::default());
    assert!(program.is_ok(), "{program:?}");
}
