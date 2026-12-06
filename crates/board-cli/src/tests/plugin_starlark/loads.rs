//! A plugin's sibling modules through the binary: shipped code that loads a
//! sibling runs, `board plugin copy` writes every module and the copy runs
//! from the board, a module already in the board refuses the copy beside
//! its admitted twin, and a board's own plugin loads its siblings and is
//! refused when one is missing.

use super::*;

#[test]
fn copy_writes_every_module_and_the_copy_loads_its_sibling_from_the_board() {
    let code = Code::new();
    code.json(&["call", "sweep.sweep"]).unwrap();
    code.json(&["plugin", "copy", "--name", "sweep"]).unwrap();
    assert_eq!(
        std::fs::read_to_string(code.board.workdir().join("plugins/sweep/tally.star")).unwrap(),
        SWEEP_TALLY
    );
    let counted = code.json(&["call", "sweep.sweep"]).unwrap()["output"]["count"].clone();
    code.write(
        "plugins/sweep/tally.star",
        "def tally(rows):\n    return 40 + len(rows)\n",
    );
    let copied = code.json(&["call", "sweep.sweep"]).unwrap();
    assert_eq!(
        copied["output"]["count"],
        json!(40 + counted.as_i64().unwrap()),
        "{copied}"
    );
    let checked = code.json(&["plugin", "check", "--name", "sweep"]).unwrap();
    assert_eq!(checked["name"], "sweep");
}

#[test]
fn a_module_already_in_the_board_refuses_the_copy_with_nothing_written_and_without_it_copies() {
    let code = Code::new();
    code.write(
        "plugins/sweep/tally.star",
        "def tally(rows):\n    return 0\n",
    );
    let refused = code.refused(&["plugin", "copy", "--name", "sweep"]);
    assert_eq!(refused.0, "board::plugin::code_exists");
    assert!(!code.exists("plugins/sweep/plugin.json"));
    assert!(!code.exists("plugins/sweep/main.star"));
    let removed = code.run(&["rm", "/plugins/sweep/tally.star", "-m", "remove the module"]);
    assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
    code.json(&["plugin", "copy", "--name", "sweep"]).unwrap();
    assert!(code.exists("plugins/sweep/main.star"));
}

#[test]
fn a_boards_own_plugin_loads_its_siblings_and_a_missing_one_is_refused_at_its_line() {
    let code = Code::new();
    let main = "\nload('helpers.star', 'plus')\n\ndef count(input):\n    return {'count': plus(input.get('n', 0))}\n";
    code.count("count", &[], main);
    let missing = code
        .json(&["plugin", "check", "--name", "count"])
        .unwrap_err();
    assert_eq!(missing["code"], "board::plugin::code_invalid");
    assert_eq!(missing["fields"]["line"], 2);
    let ran = code.count_run(&json!({"n": 1})).unwrap_err();
    assert_eq!(ran["code"], "board::plugin::code_invalid");
    code.write(
        "plugins/count/helpers.star",
        "load('more.star', 'ONE')\n\ndef plus(n):\n    return n + ONE\n",
    );
    code.write("plugins/count/more.star", "ONE = 1\n");
    let ran = code.count_run(&json!({"n": 1})).unwrap();
    assert_eq!(ran["output"], json!({"count": 2}));
    code.json(&["plugin", "check", "--name", "count"]).unwrap();
}
