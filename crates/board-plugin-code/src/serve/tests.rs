//! The `board` builtins against a host that answers from memory: each
//! refusal beside its admitted twin, and the host-data and write limits.

use serde_json::json;

use super::*;
use crate::tier::Tier;

/// A board of records by path, with `tasks.add` writing and every other
/// capability read-only. It records each ask.
#[derive(Default)]
struct Memory {
    asked: Vec<Ask>,
}

impl Serve for Memory {
    fn answer(&mut self, ask: Ask) -> Result<Value, Refusal> {
        self.asked.push(ask.clone());
        match ask {
            Ask::Records { record_type, .. } => Ok(json!([
                {"path": "/effects/a", "type": record_type, "repo": null, "degraded": null, "body": {}},
                {"path": "/schedules/a", "type": record_type, "repo": null, "degraded": null, "body": {"summary": "a"}},
            ])),
            Ask::Get { path } if path == "/schedules/a" => Ok(json!({
                "path": path, "type": "schedules/schedule/v1", "repo": null,
                "degraded": null, "body": {"summary": "a"}
            })),
            Ask::Get { .. } => Ok(Value::Null),
            Ask::Refs { path } => Ok(json!({"path": path, "refs": []})),
            Ask::ReadOnly { target } => Ok(json!(target != "tasks.add")),
            Ask::Call { target, .. } if target == "tasks.missing" => Err(Refusal {
                code: "board::call::unknown".to_owned(),
                message: "no such capability".to_owned(),
                hint: Some("run board plugin list".to_owned()),
                ..Refusal::default()
            }),
            Ask::Call { input, .. } => Ok(json!({"echo": input})),
            Ask::Context => Ok(json!({"machine": "mac", "session": null, "remote": null})),
        }
    }
}

fn setup(tier: Tier) -> Setup {
    Setup {
        reach: Reach {
            name: "schedules".to_owned(),
            tier,
            writes: vec!["schedules/schedule/v1".to_owned()],
            mounts: Vec::new(),
        },
        clock: json!({"now": "2026-12-02T10:00:00Z", "utc_offset": 0, "day_start": null, "today": "2026-12-02"}),
    }
}

fn serve(source: &str, tier: Tier, limits: &Limits) -> (Result<Finished, Ended>, Vec<Ask>) {
    let program = Program::parse("code.star", source, limits).expect("parses");
    let mut host = Memory::default();
    let result = Runtime::board().serve(&program, "f", &json!({}), setup(tier), limits, &mut host);
    (result, host.asked)
}

fn output(source: &str, tier: Tier) -> Value {
    serve(source, tier, &Limits::default())
        .0
        .expect("runs")
        .output
}

fn code(source: &str, tier: Tier) -> String {
    let ended = serve(source, tier, &Limits::default())
        .0
        .expect_err("refused");
    ended.code().to_owned()
}

#[test]
fn records_and_get_hand_in_frozen_records_and_leave_out_protected_paths() {
    let source = "\
def f(input):
    rows = board.records(type = 'schedules/schedule/v1', under = '/schedules')
    one = board.get('/schedules/a')
    return {'paths': [r['path'] for r in rows], 'summary': one['body']['summary'], 'none': board.get('/schedules/b')}
";
    assert_eq!(
        output(source, Tier::Lower),
        json!({"paths": ["/schedules/a"], "summary": "a", "none": null})
    );
    let mutate =
        "def f(input):\n    board.get('/schedules/a')['body']['summary'] = 'b'\n    return {}\n";
    assert_eq!(code(mutate, Tier::Owner), "board::plugin::run_failed");
}

#[test]
fn a_read_under_effects_is_refused_for_its_path_and_one_beside_it_is_admitted() {
    let refused = "def f(input):\n    board.get('/effects/a')\n    return {}\n";
    let (ended, asked) = serve(refused, Tier::Owner, &Limits::default());
    let ended = ended.expect_err("refused");
    assert_eq!(ended.code(), "board::plugin::protected");
    assert_eq!(ended.line(), Some(2));
    assert!(asked.is_empty(), "the host was asked {asked:?}");
    let records = "def f(input):\n    board.records(under = '/orders')\n    return {}\n";
    assert_eq!(code(records, Tier::Owner), "board::plugin::protected");
    let admitted = "def f(input):\n    return {'r': board.refs('/schedules/a')}\n";
    assert_eq!(
        output(admitted, Tier::Lower),
        json!({"r": {"path": "/schedules/a", "refs": []}})
    );
}

#[test]
fn put_queues_writes_for_the_host_and_either_tier_refuses_an_undeclared_type() {
    let declared = "\
def f(input):
    board.put('/schedules/a', {'$type': 'schedules/schedule/v1'}, expect = 'none')
    return {}
";
    let finished = serve(declared, Tier::Lower, &Limits::default()).0.unwrap();
    assert_eq!(
        finished.writes,
        vec![
            json!({"path": "/schedules/a", "record": {"$type": "schedules/schedule/v1"}, "expect": "none"})
        ]
    );
    let undeclared = "\
def f(input):
    board.put('/schedules/a', {'$type': 'schedules/schedule/v1'})
    board.put('/tasks/a', {'$type': 'tasks/task/v3'})
    return {}
";
    let ended = serve(undeclared, Tier::Lower, &Limits::default())
        .0
        .unwrap_err();
    assert_eq!(ended.code(), "board::plugin::undeclared_write");
    assert_eq!(ended.line(), Some(3));
    let owner = serve(undeclared, Tier::Owner, &Limits::default())
        .0
        .unwrap_err();
    assert_eq!(owner.code(), "board::plugin::undeclared_write");
    let twice = undeclared.replace(
        "'/tasks/a', {'$type': 'tasks/task/v3'}",
        "'/schedules/b', {'$type': 'schedules/schedule/v1'}",
    );
    assert_eq!(
        serve(&twice, Tier::Owner, &Limits::default())
            .0
            .unwrap()
            .writes
            .len(),
        2
    );
}

#[test]
fn the_lower_tier_refuses_a_call_that_may_write_and_admits_a_read_only_one() {
    let writing = "def f(input):\n    board.call('tasks.add', {'title': 't'})\n    return {}\n";
    let (ended, asked) = serve(writing, Tier::Lower, &Limits::default());
    assert_eq!(ended.unwrap_err().code(), "board::plugin::write_call");
    assert!(
        !asked.iter().any(|ask| matches!(ask, Ask::Call { .. })),
        "{asked:?}"
    );
    let reading = "\
def f(input):
    out, err = board.call('tasks.available', {'n': 1})
    none, refused = board.call('tasks.missing', {})
    return {'out': out, 'err': err, 'none': none, 'code': refused['code']}
";
    assert_eq!(
        output(reading, Tier::Lower),
        json!({"out": {"echo": {"n": 1}}, "err": null, "none": null, "code": "board::call::unknown"})
    );
    assert_eq!(
        output(
            writing.replace("return {}", "return {'ok': True}").as_str(),
            Tier::Owner
        ),
        json!({"ok": true})
    );
}

#[test]
fn refuse_ends_the_call_with_its_own_code_and_drops_the_queued_writes() {
    let source = "\
def f(input):
    board.put('/schedules/a', {'$type': 'schedules/schedule/v1'})
    refuse('schedules::run::exists', 'a exists', 'pick another name')
    return {}
";
    let unhinted = "def f(input):\n    board.records(type = None, glob = None)\n    refuse('a::b::c', 'no', None)\n";
    let Err(Ended::Refused(bare)) = serve(unhinted, Tier::Owner, &Limits::default()).0 else {
        panic!("refused without a hint")
    };
    assert_eq!((bare.code.as_str(), bare.hint), ("a::b::c", None));
    let Err(Ended::Refused(refusal)) = serve(source, Tier::Owner, &Limits::default()).0 else {
        panic!("refused")
    };
    assert_eq!(
        refusal,
        Refusal {
            code: "schedules::run::exists".to_owned(),
            message: "a exists".to_owned(),
            hint: Some("pick another name".to_owned()),
            line: Some(3),
            fields: serde_json::Map::new(),
        }
    );
}

#[test]
fn refuse_names_the_fields_it_is_given_and_refuses_fields_that_are_no_dict() {
    let named = "def f(input):\n    refuse('a::b::c', 'no', 'hint', fields = {'field': 'grace'})\n";
    let Err(Ended::Refused(refusal)) = serve(named, Tier::Owner, &Limits::default()).0 else {
        panic!("refused")
    };
    assert_eq!(
        serde_json::Value::Object(refusal.fields),
        json!({"field": "grace"})
    );
    let listed = "def f(input):\n    refuse('a::b::c', 'no', 'hint', fields = ['grace'])\n";
    assert_eq!(code(listed, Tier::Owner), "board::plugin::run_failed");
}

#[test]
fn clock_and_context_give_what_the_host_pinned_with_the_tier_and_name() {
    let source =
        "def f(input):\n    return {'clock': board.clock()['today'], 'context': board.context()}\n";
    assert_eq!(
        output(source, Tier::Lower),
        json!({
            "clock": "2026-12-02",
            "context": {"machine": "mac", "session": null, "remote": null, "tier": "lower", "name": "schedules"}
        })
    );
}

#[test]
fn host_data_over_the_limit_ends_the_run_and_data_within_it_is_admitted() {
    let source = "def f(input):\n    for i in range(input.get('n', 0) or 3):\n        board.get('/schedules/a')\n    return {}\n";
    let small = Limits {
        host_data_bytes: 300,
        ..Limits::default()
    };
    let ended = serve(source, Tier::Owner, &small).0.unwrap_err();
    assert_eq!(ended.code(), "board::plugin::run_host_data");
    let roomy = Limits {
        host_data_bytes: 1_000,
        ..Limits::default()
    };
    assert!(serve(source, Tier::Owner, &roomy).0.is_ok());
}

#[test]
fn a_write_past_the_queue_limit_ends_the_run_and_the_limit_itself_is_admitted() {
    let source = |n: usize| {
        format!(
            "def f(input):\n    for i in range({n}):\n        board.put('/schedules/%d' % i, {{'$type': 'schedules/schedule/v1'}})\n    return {{}}\n"
        )
    };
    let limits = Limits {
        queued_writes: 5,
        ..Limits::default()
    };
    let ended = serve(&source(6), Tier::Lower, &limits).0.unwrap_err();
    assert_eq!(ended.code(), "board::plugin::run_writes");
    let finished = serve(&source(5), Tier::Lower, &limits).0.unwrap();
    assert_eq!(finished.writes.len(), 5);
}

#[test]
fn a_run_after_a_memory_refusal_through_serve_passes() {
    let limits = Limits {
        heap_bytes: 8 << 20,
        ..Limits::default()
    };
    let grow = "def f(input):\n    return {'n': len([i for i in range(10000000)])}\n";
    assert_eq!(
        serve(grow, Tier::Owner, &limits).0.unwrap_err().code(),
        "board::plugin::run_memory"
    );
    let source = "def f(input):\n    return {'a': board.get('/schedules/a')['path']}\n";
    assert_eq!(
        serve(source, Tier::Owner, &limits).0.unwrap().output,
        json!({"a": "/schedules/a"})
    );
}

#[test]
fn missing_names_each_function_the_code_does_not_define() {
    let limits = Limits::default();
    let program = Program::parse(
        "code.star",
        "def add(input):\n    return {}\nran = 1\n",
        &limits,
    )
    .unwrap();
    let missing = Runtime::board().missing(&program, &["add", "ran", "due"], &limits);
    assert_eq!(missing, Ok(vec!["ran".to_owned(), "due".to_owned()]));
}

#[test]
fn the_context_is_asked_only_when_the_code_calls_board_context() {
    let quiet = "def f(input):\n    return {'clock': board.clock()['now']}\n";
    let (finished, asked) = serve(quiet, Tier::Owner, &Limits::default());
    assert!(finished.is_ok(), "{finished:?}");
    assert!(asked.is_empty(), "the host was asked {asked:?}");
    let asking = "def f(input):\n    return {'machine': board.context()['machine']}\n";
    let (finished, asked) = serve(asking, Tier::Owner, &Limits::default());
    assert_eq!(finished.unwrap().output, json!({"machine": "mac"}));
    assert_eq!(asked, vec![Ask::Context]);
}

/// Starlark that binds `b`, a thousand references to a thousand references
/// to one 1,000-byte string: about 17 KB of heap and 1 GB of JSON.
const NESTED: &str = "\
def f(input):
    s = 'y' * 1000
    a = [s] * 1000
    b = [a] * 1000
";

/// `NESTED` handing `b` to `call`, refused for memory well before the
/// deadline, with nothing queued or asked. The heap cap is 8 MiB, so the
/// refusal comes after 8 MiB of the gigabyte of JSON is written.
fn assert_nested_refused(call: &str) {
    let source = format!("{NESTED}    {call}\n    return {{}}\n");
    let limits = Limits {
        heap_bytes: 8 << 20,
        ..Limits::default()
    };
    let started = std::time::Instant::now();
    let (ended, asked) = serve(&source, Tier::Owner, &limits);
    let took = started.elapsed();
    let ended = ended.expect_err("refused");
    assert_eq!(ended.code(), "board::plugin::run_memory", "{call}: {ended}");
    assert_eq!(ended.line(), Some(5), "{call}: {ended}");
    assert!(
        took < std::time::Duration::from_secs(2),
        "{call} took {took:?}"
    );
    assert!(
        !asked.iter().any(|ask| matches!(ask, Ask::Call { .. })),
        "{asked:?}"
    );
}

#[test]
fn a_put_record_of_nested_references_is_refused_while_it_is_written_and_a_small_one_queues() {
    assert_nested_refused("board.put('/schedules/a', {'$type': 'schedules/schedule/v1', 'b': b})");
    let small = "def f(input):\n    board.put('/schedules/a', {'$type': 'schedules/schedule/v1', 'b': [['y'] * 3] * 2})\n    return {}\n";
    let finished = serve(small, Tier::Owner, &Limits::default()).0.unwrap();
    assert_eq!(
        finished.writes,
        vec![
            json!({"path": "/schedules/a", "record": {"$type": "schedules/schedule/v1", "b": [["y", "y", "y"], ["y", "y", "y"]]}})
        ]
    );
}

#[test]
fn a_call_input_of_nested_references_is_refused_while_it_is_written_and_a_small_one_is_sent() {
    assert_nested_refused("board.call('tasks.available', {'b': b})");
    let small = "def f(input):\n    out, err = board.call('tasks.available', {'b': [['y'] * 2] * 2})\n    return out\n";
    assert_eq!(
        output(small, Tier::Owner),
        json!({"echo": {"b": [["y", "y"], ["y", "y"]]}})
    );
}

#[test]
fn refuse_fields_of_nested_references_are_refused_while_they_are_written() {
    assert_nested_refused("refuse('a::b::c', 'no', None, fields = {'b': b})");
}

/// A host that takes `delay` to answer each ask, as a nested call that
/// commits does.
struct Slow {
    delay: std::time::Duration,
}

impl Serve for Slow {
    fn answer(&mut self, _ask: Ask) -> Result<Value, Refusal> {
        std::thread::sleep(self.delay);
        Ok(Value::Null)
    }
}

fn serve_slowly(source: &str, limits: &Limits, delay_ms: u64) -> Result<Finished, Ended> {
    let program = Program::parse("code.star", source, limits).expect("parses");
    let mut host = Slow {
        delay: std::time::Duration::from_millis(delay_ms),
    };
    Runtime::board().serve(
        &program,
        "f",
        &json!({}),
        setup(Tier::Owner),
        limits,
        &mut host,
    )
}

#[test]
fn time_the_host_spends_answering_does_not_count_against_the_deadline() {
    let limits = Limits {
        deadline: std::time::Duration::from_millis(200),
        ..Limits::default()
    };
    let asking = "def f(input):\n    for i in range(4):\n        board.get('/schedules/a')\n    return {'ok': True}\n";
    let finished = serve_slowly(asking, &limits, 100).expect("the host's 400 ms is not counted");
    assert_eq!(finished.output, json!({"ok": true}));
}

#[test]
fn evaluation_between_slow_answers_still_counts_against_the_deadline() {
    let limits = Limits {
        deadline: std::time::Duration::from_millis(200),
        ..Limits::default()
    };
    let looping = "\
def f(input):
    board.get('/schedules/a')
    n = 0
    for i in range(2000000000):
        n = i % 7
    return {'n': n}
";
    let ended = serve_slowly(looping, &limits, 100).expect_err("the loop is stopped");
    assert_eq!(ended.code(), "board::plugin::run_deadline");
}
