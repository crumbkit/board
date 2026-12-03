use super::*;

fn depth(source: &str) -> usize {
    // The smallest limit the source stays within.
    (0..10_000)
        .find(|limit| deepest(source, *limit).is_none())
        .expect("within 10,000")
}

#[test]
fn each_bracket_operator_and_nesting_keyword_counts_one_level() {
    assert_eq!(depth("x = 1\n"), 1);
    assert_eq!(depth("x = [[[1]]]\n"), 4);
    assert_eq!(depth("x = 1 + 1 + 1\n"), 3);
    assert_eq!(depth("x = - - -1\n"), 4);
    assert_eq!(depth("x = not not y\n"), 3);
    assert_eq!(depth("x = a.b.c\n"), 3);
    assert_eq!(depth("x = f()()()\n"), 4);
    assert_eq!(depth("x = lambda: lambda: 1\n"), 1 + 2 * LAMBDA_LEVELS);
}

#[test]
fn a_comma_ends_a_chain_so_a_long_list_of_sums_stays_shallow() {
    let items = (0..1000).map(|i| format!("{i} + 1")).collect::<Vec<_>>();
    assert_eq!(depth(&format!("x = [{}]\n", items.join(", "))), 3);
}

#[test]
fn strings_and_comments_count_nothing() {
    assert_eq!(depth("x = '[[[(((+++'  # [[[[ not not\n"), 1);
    assert_eq!(depth("x = \"\"\"\n[[[\n'''\n\"\"\"\n"), 1);
    assert_eq!(depth("x = 'a\\'[[['\n"), 1);
}

#[test]
fn indented_blocks_and_elifs_each_count_one_level() {
    let blocks = "def f():\n    if a:\n        if b:\n            return 1\n";
    assert_eq!(depth(blocks), 3);
    let elifs = "def f(x):\n    if x == 1:\n        pass\n    elif x == 2:\n        pass\n    elif x == 3:\n        return 1\n    return 0\n";
    // `elif x == 3` sits in the block (1), after two elifs (2), and `==`
    // counts a level for each of its characters (2).
    assert_eq!(depth(elifs), 5);
    let after = "def f(x):\n    if x:\n        pass\n    elif x:\n        pass\n    y = 1\n";
    assert_eq!(depth(after), 3);
}

#[test]
fn the_line_reported_is_the_first_past_the_limit() {
    let source = format!(
        "x = 1\ny = 2\nz = {}1{}\n",
        "[".repeat(300),
        "]".repeat(300)
    );
    assert_eq!(deepest(&source, MAX_NESTING), Some((3, MAX_NESTING + 1)));
    assert_eq!(deepest("x = [[1]]\n", MAX_NESTING), None);
}

#[test]
fn the_schedules_plugin_reaches_a_fifth_of_the_limit() {
    let schedules = include_str!("../../../board-plugin-schedules/main.star");
    assert_eq!(depth(schedules), 20);
}
