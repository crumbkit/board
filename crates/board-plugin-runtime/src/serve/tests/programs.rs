//! `programs` and `board.run`: a declared program is a frozen attribute
//! the code passes to `board.run`, a misspelt one fails at load, and the
//! host's answer comes back as `(out, err)`.

use serde_json::json;

use super::*;

/// Runs `source`'s `f` with `echo` and `slow` declared.
fn declared(source: &str) -> (Result<Finished, Ended>, Vec<Ask>) {
    let limits = Limits::default();
    let program = Program::parse("code.star", source, &limits)
        .expect("parses")
        .with_programs(&["echo", "slow"]);
    let mut host = Memory::default();
    let result = Runtime::board().serve(&program, "f", &json!({}), setup(), &limits, &mut host);
    (result, host.asked)
}

#[test]
fn run_asks_the_host_for_the_declared_program_with_its_placeholders_and_stdin() {
    let source = "\
def f(input):
    out, err = board.run(programs.echo, at = '/work', n = 3, stdin = 'text')
    return {'out': out, 'err': err}
";
    let (finished, asked) = declared(source);
    assert_eq!(
        finished.expect("returns").output,
        json!({"out": {"exit": 0, "stdout": "ran echo", "stderr": ""}, "err": null})
    );
    assert_eq!(
        asked,
        [Ask::Run {
            program: "echo".to_owned(),
            arguments: json!({"at": "/work", "n": 3}).as_object().unwrap().clone(),
            stdin: Some("text".to_owned()),
        }]
    );
}

#[test]
fn a_failure_the_host_answers_as_a_pair_returns_and_one_it_refuses_ends_the_run() {
    let paired = "\
def f(input):
    out, err = board.run(programs.slow)
    return {'out': out, 'code': err['code']}
";
    assert_eq!(
        declared(paired).0.expect("returns").output,
        json!({"out": null, "code": "board::plugin::program_timeout"})
    );
    let refused = "\
def f(input):
    board.put('/schedules/a', {'$type': 'schedules/schedule/v1'})
    board.run(programs.echo, bad = 'x')
    return {}
";
    let ended = declared(refused).0.expect_err("refused");
    assert_eq!(ended.code(), "board::plugin::program_input");
    assert_eq!(ended.line(), Some(3));
}

#[test]
fn a_value_that_is_no_declared_program_ends_the_run_before_the_host_is_asked_and_a_declared_one_runs()
 {
    for source in [
        "def f(input):\n    board.run('nope')\n    return {}\n",
        "def f(input):\n    board.run(getattr(programs, 'nope', None))\n    return {}\n",
    ] {
        let (ended, asked) = declared(source);
        let ended = ended.expect_err("refused");
        assert_eq!(
            ended.code(),
            "board::plugin::undeclared_program",
            "{source}"
        );
        assert_eq!(ended.line(), Some(2));
        assert!(asked.is_empty(), "the host was asked {asked:?}");
    }
    let admitted = "def f(input):\n    board.run(programs.echo)\n    return {}\n";
    assert!(declared(admitted).0.is_ok());
}

#[test]
fn a_misspelt_program_fails_at_load_with_its_line_and_the_declared_name_loads() {
    let misspelt = "\
def g():
    return 1

def f(input):
    board.run(programs.ecko)
    return {}
";
    let (ended, asked) = declared(misspelt);
    let ended = ended.expect_err("refused at load");
    assert_eq!(ended.code(), "board::plugin::code_invalid", "{ended}");
    assert_eq!(ended.line(), Some(5));
    assert_eq!(asked, []);
    let spelt = misspelt.replace("ecko", "echo");
    assert!(declared(&spelt).0.is_ok());
}

#[test]
fn code_with_no_programs_declared_still_loads_and_naming_one_fails_at_load() {
    let plain = "def f(input):\n    return {}\n";
    assert_eq!(output(plain), json!({}));
    let named = "def f(input):\n    board.run(programs.echo)\n    return {}\n";
    assert_eq!(code(named), "board::plugin::code_invalid");
}

#[test]
fn run_each_asks_the_host_once_for_every_input_and_returns_its_pairs_in_input_order() {
    let source = "\
def f(input):
    pairs = board.run_each(programs.echo, [{'n': 3}, {'n': 1}, {'n': 2}])
    return {'stdout': [out['stdout'] for out, err in pairs], 'errs': [err for out, err in pairs]}
";
    let (finished, asked) = declared(source);
    assert_eq!(
        finished.expect("returns").output,
        json!({"stdout": ["ran echo 3", "ran echo 1", "ran echo 2"], "errs": [null, null, null]})
    );
    let inputs = [3, 1, 2].map(|n| json!({"n": n}).as_object().unwrap().clone());
    assert_eq!(
        asked,
        [Ask::RunEach {
            program: "echo".to_owned(),
            inputs: inputs.to_vec(),
        }]
    );
}

#[test]
fn run_each_refuses_an_undeclared_program_or_a_bad_input_before_anything_runs_and_runs_none_for_no_inputs()
 {
    let undeclared = "def f(input):\n    board.run_each('nope', [{'n': 1}])\n    return {}\n";
    let (ended, asked) = declared(undeclared);
    assert_eq!(
        ended.expect_err("refused").code(),
        "board::plugin::undeclared_program"
    );
    assert_eq!(asked, []);
    let bad = "def f(input):\n    board.run_each(programs.echo, [{'n': 1}, {'bad': 'x'}])\n    return {}\n";
    let (ended, asked) = declared(bad);
    let ended = ended.expect_err("refused");
    assert_eq!(ended.code(), "board::plugin::program_input");
    assert_eq!(ended.line(), Some(2));
    assert_eq!(asked.len(), 1, "{asked:?}");
    let not_dicts = "def f(input):\n    board.run_each(programs.echo, ['x'])\n    return {}\n";
    let (ended, asked) = declared(not_dicts);
    assert_eq!(ended.expect_err("refused").line(), Some(2));
    assert_eq!(asked, []);
    let none = "def f(input):\n    return {'pairs': board.run_each(programs.echo, [])}\n";
    assert_eq!(
        declared(none).0.expect("returns").output,
        json!({"pairs": []})
    );
}
