//! `load` of a plugin's sibling `.star` files: a module loads a sibling
//! that loads another, each sees the builtins and `programs`, and a cycle,
//! a missing file, a name that is no bare file name and sources over the
//! limit together fail before evaluation, each beside its admitted twin.

use std::collections::BTreeMap;

use serde_json::json;

use super::*;
use crate::program::CodeError;

/// `main.star` with `files` as its siblings, parsed within `limits`, and
/// each name the parse asked for.
fn parsed(
    main: &str,
    files: &[(&str, &str)],
    limits: &Limits,
) -> (Result<Program, CodeError>, Vec<String>) {
    let files: BTreeMap<&str, &str> = files.iter().copied().collect();
    let mut asked = Vec::new();
    let mut fetch = |name: &str| {
        asked.push(name.to_owned());
        Ok(files.get(name).map(|text| (*text).to_owned()))
    };
    let program = Program::parse_with("/plugins/schedules/main.star", main, limits, &mut fetch);
    (program, asked)
}

fn ran(main: &str, files: &[(&str, &str)]) -> Result<Finished, Ended> {
    let limits = Limits::default();
    let program = parsed(main, files, &limits).0.expect("parses");
    let program = program.with_programs(&["echo"]);
    let mut host = Memory::default();
    Runtime::board().serve(&program, "f", &json!({}), setup(), &limits, &mut host)
}

const MAIN: &str = "\
load('rows.star', 'summary', 'program')
load('names.star', 'PATH')

def f(input):
    return {'summary': summary(), 'program': program(), 'path': PATH}
";

const ROWS: &str = "\
load('names.star', 'PATH')

def summary():
    return board.get(PATH)['body']['summary']

def program():
    return programs.echo
";

const NAMES: &str = "PATH = '/schedules/a'\n";

#[test]
fn a_module_loads_a_sibling_that_loads_another_and_each_sees_the_builtins_and_programs() {
    let finished = ran(MAIN, &[("rows.star", ROWS), ("names.star", NAMES)]).expect("runs");
    assert_eq!(
        finished.output,
        json!({"summary": "a", "program": "echo", "path": "/schedules/a"})
    );
}

#[test]
fn a_missing_sibling_fails_at_its_load_line_and_the_folder_holding_it_runs() {
    let (missing, _) = parsed(MAIN, &[("rows.star", ROWS)], &Limits::default());
    let error = missing.expect_err("refused");
    assert_eq!(error.code().as_str(), "board::plugin::code_invalid");
    assert_eq!(error.line(), Some(1));
    assert!(error.to_string().contains("names.star"), "{error}");
    assert!(ran(MAIN, &[("rows.star", ROWS), ("names.star", NAMES)]).is_ok());
}

#[test]
fn a_cycle_of_loads_fails_at_the_load_that_closes_it_and_the_chain_without_it_runs() {
    let a = "load('b.star', 'B')\nA = 1\n";
    let b = "\nload('a.star', 'A')\nB = 2\n";
    let main = "load('a.star', 'A')\n\ndef f(input):\n    return {'a': A}\n";
    let (cycle, _) = parsed(main, &[("a.star", a), ("b.star", b)], &Limits::default());
    let error = cycle.expect_err("refused");
    assert_eq!(error.code().as_str(), "board::plugin::code_invalid");
    assert_eq!(error.line(), Some(2));
    assert!(error.to_string().contains("cycle"), "{error}");
    assert!(error.to_string().contains("b.star"), "{error}");
    let chain = ran(
        main,
        &[
            ("a.star", "load('b.star', 'B')\nA = B\n"),
            ("b.star", "B = 2\n"),
        ],
    );
    assert_eq!(chain.expect("runs").output, json!({"a": 2}));
}

#[test]
fn a_load_of_no_bare_star_file_fails_at_its_line_without_asking_and_a_bare_name_is_asked() {
    for name in ["../x.star", "sub/x.star", "x.py", ".star", "/x.star"] {
        let main = format!("\nload('{name}', 'X')\n\ndef f(input):\n    return {{}}\n");
        let (refused, asked) = parsed(&main, &[("x.star", "X = 1\n")], &Limits::default());
        let error = refused.expect_err(name);
        assert_eq!(
            error.code().as_str(),
            "board::plugin::code_invalid",
            "{name}"
        );
        assert_eq!(error.line(), Some(2), "{name}");
        assert!(asked.is_empty(), "{name} asked {asked:?}");
    }
    let main = "load('x.star', 'X')\n\ndef f(input):\n    return {'x': X}\n";
    assert_eq!(
        ran(main, &[("x.star", "X = 1\n")]).unwrap().output,
        json!({"x": 1})
    );
}

#[test]
fn the_source_limit_counts_every_module_together_and_modules_within_it_parse() {
    let main = "load('x.star', 'X')\n\ndef f(input):\n    return {'x': X}\n";
    let sibling = format!("X = 1\n# {}\n", "a".repeat(40));
    let limits = Limits {
        source_bytes: main.len() + sibling.len() - 1,
        ..Limits::default()
    };
    let (over, _) = parsed(main, &[("x.star", &sibling)], &limits);
    assert!(
        matches!(over, Err(CodeError::TooLarge { bytes, .. }) if bytes == main.len() + sibling.len()),
        "{over:?}"
    );
    let limits = Limits {
        source_bytes: main.len() + sibling.len(),
        ..Limits::default()
    };
    assert!(parsed(main, &[("x.star", &sibling)], &limits).0.is_ok());
}

#[test]
fn a_sibling_naming_an_undeclared_program_fails_to_load_and_one_naming_a_declared_one_runs() {
    let main = "load('x.star', 'run')\n\ndef f(input):\n    return {'p': run()}\n";
    let misspelt = "def run():\n    return programs.ech\n";
    let refused = ran(main, &[("x.star", misspelt)]).expect_err("refused");
    assert_eq!(refused.code(), "board::plugin::code_invalid");
    let declared = "def run():\n    return programs.echo\n";
    assert_eq!(
        ran(main, &[("x.star", declared)]).unwrap().output,
        json!({"p": "echo"})
    );
}

#[test]
fn a_module_without_load_parses_as_it_did_and_parse_alone_refuses_a_load() {
    let alone = "def f(input):\n    return {}\n";
    assert!(Program::parse("code.star", alone, &Limits::default()).is_ok());
    let loading = "load('x.star', 'X')\n\ndef f(input):\n    return {}\n";
    let error = Program::parse("code.star", loading, &Limits::default()).expect_err("refused");
    assert_eq!(error.line(), Some(1));
}
