use starlark::syntax::{AstModule, Dialect};

use super::*;

#[test]
fn more_open_brackets_than_the_limit_are_refused_at_their_line_and_as_many_pass() {
    let deep = format!("x = 1\ny = {}1{}\n", "[".repeat(101), "]".repeat(101));
    assert_eq!(gate(&deep, MAX_NESTING), Some(2));
    let at = format!("x = 1\ny = {}1{}\n", "[".repeat(100), "]".repeat(100));
    assert_eq!(gate(&at, MAX_NESTING), None);
}

#[test]
fn a_comma_or_a_lambda_parameter_list_does_not_close_a_bracket() {
    let lambdas = format!("x = {}1{}\n", "(lambda a, b: ".repeat(101), ")".repeat(101));
    assert_eq!(gate(&lambdas, MAX_NESTING), Some(1));
    let lists = format!("x = {}1{}\n", "[1, ".repeat(101), "]".repeat(101));
    assert_eq!(gate(&lists, MAX_NESTING), Some(1));
}

#[test]
fn a_run_of_more_prefix_operators_than_the_limit_is_refused_and_as_many_pass() {
    for operator in ["-", "- ", "+", "~", "not ", "-+~"] {
        let deep = format!("x = {}1\n", operator.repeat(101));
        assert_eq!(gate(&deep, MAX_NESTING), Some(1), "{operator:?}");
    }
    let at = format!("x = {}1\n", "-".repeat(100));
    assert_eq!(gate(&at, MAX_NESTING), None);
}

#[test]
fn binary_operators_and_separated_prefix_operators_do_not_make_a_run() {
    let sum = format!("x = 1{}\n", " - 1 + -1".repeat(1000));
    assert_eq!(gate(&sum, MAX_NESTING), None);
    let items = format!("x = [{}]\n", "-1, ".repeat(1000));
    assert_eq!(gate(&items, MAX_NESTING), None);
    let not_in = format!("x = {}\n", "a not in b and ".repeat(1000) + "c");
    assert_eq!(gate(&not_in, MAX_NESTING), None);
    let returns = "def f():\n    return -1\n".repeat(1000);
    assert_eq!(gate(&returns, MAX_NESTING), None);
}

#[test]
fn brackets_and_operators_in_strings_and_comments_count_nothing() {
    let brackets = "[".repeat(200);
    let minus = "-".repeat(200);
    for source in [
        format!("x = '{brackets}{minus}'  # {brackets} {minus}\n"),
        format!("x = \"\"\"\n{brackets}\n'''\n\"\"\"\n"),
        format!("x = 'a\\'{brackets}'\n"),
        format!("x = r'{brackets}'\n"),
    ] {
        assert_eq!(gate(&source, MAX_NESTING), None, "{source}");
    }
}

fn depth(source: &str) -> usize {
    let dialect = Dialect {
        enable_load: false,
        ..Dialect::Standard
    };
    let ast = AstModule::parse("t.star", source.to_owned(), &dialect).expect("parses");
    // The smallest limit the tree stays within.
    (0..10_000)
        .find(|limit| deepest(&ast, *limit).is_none())
        .expect("within 10,000")
}

#[test]
fn each_statement_expression_and_target_counts_one_level_and_a_function_four() {
    // A module or a body of one statement is that statement alone.
    assert_eq!(depth("x = 1\n"), 2);
    assert_eq!(depth("x = 1\ny = 2\n"), 3);
    assert_eq!(depth("x = [[[1]]]\n"), 5);
    assert_eq!(depth("x = ((1))\n"), 2);
    assert_eq!(depth("[[a]] = [[1]]\n"), 4);
    assert_eq!(depth("x = 1 + 1 + 1\n"), 4);
    assert_eq!(depth("x = - - -y\n"), 5);
    assert_eq!(depth("x = a.b.c\n"), 4);
    assert_eq!(depth("x = lambda: lambda: 1\n"), 1 + 4 + 4 + 1);
    assert_eq!(depth("x = lambda a = lambda: 1: 1\n"), 1 + 4 + 4 + 1);
    assert_eq!(depth("def f():\n    pass\n"), 4 + 1);
}

#[test]
fn comprehension_clauses_and_list_items_sit_side_by_side() {
    let clauses = format!("x = [1{}]\n", " for a, b in []".repeat(1000));
    assert_eq!(depth(&clauses), 4);
    let items = format!("x = [{}]\n", "1 + 1, ".repeat(1000));
    assert_eq!(depth(&items), 4);
}

#[test]
fn the_line_reported_is_that_of_the_first_node_past_the_limit() {
    let dialect = Dialect::Standard;
    let source = format!("x = 1\ny = 2\nz = 1{}\n", " + 1".repeat(200));
    let ast = AstModule::parse("t.star", source, &dialect).expect("parses");
    assert_eq!(deepest(&ast, MAX_NESTING), Some(3));
    let ast = AstModule::parse("t.star", "x = [[1]]\n".to_owned(), &dialect).expect("parses");
    assert_eq!(deepest(&ast, MAX_NESTING), None);
}

#[test]
fn the_schedules_plugin_passes_the_gate_and_reaches_a_sixth_of_the_limit() {
    let schedules = include_str!("../../../board-plugin-schedules/main.star");
    assert_eq!(gate(schedules, MAX_NESTING), None);
    assert_eq!(depth(schedules), 17);
}
