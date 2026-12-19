//! A plugin's sibling modules through the binary: shipped code that loads a
//! sibling runs, `board plugin copy` writes every module and `board plugin
//! run` runs the copy from the board, a module already in the board refuses the copy beside
//! its admitted twin, a board's own plugin loads its siblings and is
//! refused when one is missing, a refusal after a sibling-only edit names
//! the code blob a successful call then traces, and a board's plugin whose
//! `main.star` does not parse lists its problem and no blob until the
//! syntax is fixed.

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
    let called = code.json(&["call", "sweep.sweep"]).unwrap();
    assert_eq!(
        called["output"]["count"], counted,
        "a call runs the shipped code"
    );
    let copied = code
        .json(&["plugin", "run", "--name", "sweep", "--capability", "sweep"])
        .unwrap();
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

/// The blob the head commit's `Board-Plugin: sweep@<blob>` trailer names.
fn traced(code: &Code) -> String {
    let message = code.message();
    let (_, blob) = (message.rsplit_once("Board-Plugin: sweep@")).expect("a traced commit");
    blob.trim().to_owned()
}

/// Runs `sweep`'s `stamp` on a board without its stamp, so the run
/// commits: the board's copy through `board plugin run` when `copy` is
/// true, else the shipped code through `board call`.
fn stamp(code: &Code, copy: bool) {
    if code.exists("plugins/sweep/data/stamp.json") {
        let removed = code.run(&["rm", "/plugins/sweep/data/stamp", "-m", "unstamp"]);
        assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
    }
    let stamped = if copy {
        code.run(&[
            "--json",
            "plugin",
            "run",
            "--name",
            "sweep",
            "--capability",
            "stamp",
        ])
    } else {
        code.run(&["--json", "call", "sweep.stamp"])
    };
    assert_eq!(stamped.code, 0, "{}", text(&stamped.stderr));
}

#[test]
fn editing_only_a_sibling_changes_the_traced_blob_and_an_unchanged_copy_keeps_the_shipped_one() {
    let code = Code::new();
    stamp(&code, false);
    let shipped = code.code_blob(&[("main.star", SWEEP_SOURCE), ("tally.star", SWEEP_TALLY)]);
    assert_eq!(traced(&code), shipped);
    assert_eq!(code.listed("sweep"), json!(shipped));
    code.json(&["plugin", "copy", "--name", "sweep"]).unwrap();
    stamp(&code, true);
    assert_eq!(traced(&code), shipped);
    assert_eq!(code.listed("sweep"), json!(shipped));
    let tally = "def tally(rows):\n    return 1 + len(rows)\n";
    code.write("plugins/sweep/tally.star", tally);
    stamp(&code, true);
    let edited = code.code_blob(&[("main.star", SWEEP_SOURCE), ("tally.star", tally)]);
    assert_ne!(edited, shipped);
    assert_eq!(traced(&code), edited);
    assert_eq!(code.listed("sweep"), json!(edited));
    stamp(&code, false);
    assert_eq!(traced(&code), shipped, "a call runs the shipped code");
}

#[test]
fn a_refusal_after_editing_only_a_sibling_names_the_code_blob_and_a_call_that_succeeds_traces_it() {
    let code = Code::new();
    code.json(&["plugin", "copy", "--name", "sweep"]).unwrap();
    let tally = "def tally(rows):\n    fail('tally broke')\n";
    code.write("plugins/sweep/tally.star", tally);
    let edited = code.code_blob(&[("main.star", SWEEP_SOURCE), ("tally.star", tally)]);
    let refused = code
        .json(&["plugin", "run", "--name", "sweep", "--capability", "sweep"])
        .unwrap_err();
    assert_eq!(refused["fields"]["blob"], json!(edited), "{refused}");
    stamp(&code, true);
    assert_eq!(traced(&code), edited);
}

#[test]
fn a_boards_plugin_whose_load_is_missing_lists_its_problem_without_a_blob_and_with_the_module_lists_both_files()
 {
    let code = Code::new();
    let main = "load('helpers.star', 'ONE')\n\ndef count(input):\n    return {'count': ONE}\n";
    code.count("count", &[], main);
    let row = |name: &str| {
        let listed = code.json(&["plugin", "list"]).unwrap_err();
        let rows = listed["data"].as_array().unwrap().clone();
        rows.into_iter().find(|row| row["name"] == name).unwrap()
    };
    let missing = row("count");
    assert_eq!(missing["code"], "board::plugin::code_invalid", "{missing}");
    assert_eq!(missing.get("blob"), None, "{missing}");
    let helpers = "ONE = 1\n";
    code.write("plugins/count/helpers.star", helpers);
    let blob = code.code_blob(&[("main.star", main), ("helpers.star", helpers)]);
    assert_eq!(code.listed("count"), json!(blob));
}

#[test]
fn a_boards_plugin_whose_main_does_not_parse_lists_code_invalid_without_a_blob_and_exits_1() {
    let code = Code::new();
    code.count("count", &[], "def count(input)\n    return {'count': 1}\n");
    let listed = code.json(&["plugin", "list"]).unwrap_err();
    let rows = listed["data"].as_array().unwrap();
    let broken = (rows.iter()).find(|row| row["name"] == "count").unwrap();
    assert_eq!(broken["code"], "board::plugin::code_invalid", "{broken}");
    assert_eq!(broken.get("blob"), None, "{broken}");
    let main = "def count(input):\n    return {'count': 1}\n";
    code.write("plugins/count/main.star", main);
    let blob = code.code_blob(&[("main.star", main)]);
    assert_eq!(code.listed("count"), json!(blob));
}
