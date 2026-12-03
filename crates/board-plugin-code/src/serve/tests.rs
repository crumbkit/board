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

/// Plugin code that nests a list `levels` deep in `x`, then runs `then` on
/// line 5.
fn nested(levels: usize, then: &str) -> String {
    format!(
        "def f(input):\n    x = []\n    for i in range({levels}):\n        x = [x]\n    {then}\n    return {{}}\n"
    )
}

/// `then` on a value nested 100,000 levels deep is refused as too deep on
/// line `line`, with nothing queued or called, and the process lives.
fn assert_too_deep(then: &str, line: Option<usize>) {
    let (ended, asked) = serve(&nested(100_000, then), Tier::Owner, &Limits::default());
    let ended = ended.expect_err("refused");
    assert_eq!(ended.code(), "board::plugin::run_depth", "{then}: {ended}");
    assert_eq!(ended.line(), line, "{then}: {ended}");
    assert!(
        !asked.iter().any(|ask| matches!(ask, Ask::Call { .. })),
        "{asked:?}"
    );
}

/// `then` on a value nested 50 levels deep, which runs.
fn shallow(then: &str) -> (Result<Finished, Ended>, Vec<Ask>) {
    serve(&nested(50, then), Tier::Owner, &Limits::default())
}

/// `levels` nested empty lists as JSON.
fn lists(levels: usize) -> Value {
    (0..levels).fold(json!([]), |inner, _| json!([inner]))
}

#[test]
fn output_nested_100000_levels_deep_is_refused_as_too_deep_and_output_50_deep_returns() {
    assert_too_deep("return {'x': x}", None);
    let finished = shallow("return {'x': x}").0.expect("returns");
    assert_eq!(finished.output, json!({"x": lists(50)}));
}

#[test]
fn a_put_record_nested_100000_levels_deep_is_refused_and_one_50_deep_queues() {
    let put = "board.put('/schedules/a', {'$type': 'schedules/schedule/v1', 'x': x})";
    assert_too_deep(put, Some(5));
    let finished = shallow(put).0.expect("queues");
    assert_eq!(
        finished.writes,
        vec![
            json!({"path": "/schedules/a", "record": {"$type": "schedules/schedule/v1", "x": lists(50)}})
        ]
    );
}

#[test]
fn a_call_input_nested_100000_levels_deep_is_refused_and_one_50_deep_is_sent() {
    let call = "out, err = board.call('tasks.available', {'x': x})";
    assert_too_deep(call, Some(5));
    let (_, asked) = shallow(call);
    assert!(
        asked
            .iter()
            .any(|ask| matches!(ask, Ask::Call { input, .. } if *input == json!({"x": lists(50)}))),
        "{asked:?}"
    );
}

#[test]
fn refuse_fields_nested_100000_levels_deep_are_refused_as_too_deep_and_fields_50_deep_refuse() {
    let refusing = "refuse('a::b::c', 'no', None, fields = {'x': x})";
    assert_too_deep(refusing, Some(5));
    let ended = shallow(refusing).0.expect_err("the code's own refusal");
    assert_eq!(ended.code(), "a::b::c");
}

#[test]
fn json_encode_of_a_value_100000_levels_deep_is_refused_and_one_50_deep_encodes() {
    assert_too_deep("n = len(json.encode(x))", Some(5));
    let finished = shallow("return {'n': len(json.encode(x))}")
        .0
        .expect("encodes");
    assert_eq!(finished.output, json!({"n": 102}));
}

#[test]
fn str_repr_and_print_of_a_value_100000_levels_deep_are_refused_and_50_deep_run() {
    for then in ["n = len(str(x))", "n = len(repr(x))", "print(x)"] {
        assert_too_deep(then, Some(5));
    }
    let finished = shallow("return {'s': len(str(x)), 'r': len(repr(x))}")
        .0
        .expect("runs");
    assert_eq!(finished.output, json!({"s": 102, "r": 102}));
    let printed = shallow("print(x)").0.expect("prints").printed;
    assert_eq!(
        printed,
        vec![format!("{}[]{}", "[".repeat(50), "]".repeat(50))]
    );
}

#[test]
fn a_put_record_128_levels_deep_queues_from_inside_190_nested_calls() {
    let source = "\
def down(n, x):
    if n == 0:
        board.put('/schedules/a', {'$type': 'schedules/schedule/v1', 'x': x})
        return 0
    return down(n - 1, x)

def f(input):
    x = []
    for i in range(126):
        x = [x]
    down(190, x)
    return {}
";
    let finished = serve(source, Tier::Owner, &Limits::default())
        .0
        .expect("queues");
    assert_eq!(finished.writes.len(), 1);
}

#[test]
fn output_129_levels_deep_is_refused_as_too_deep_and_output_128_deep_returns() {
    // `x` holds `wraps + 1` lists, and the output's dict adds a level.
    let source = |wraps: usize| nested(wraps, "return {'x': x}");
    let ended = serve(&source(127), Tier::Owner, &Limits::default()).0;
    assert_eq!(
        ended.map_err(|e| e.code().to_owned()).err().as_deref(),
        Some("board::plugin::run_depth")
    );
    let finished = serve(&source(126), Tier::Owner, &Limits::default())
        .0
        .expect("128 levels return");
    assert_eq!(finished.output, json!({"x": lists(126)}));
}

#[test]
fn a_call_whose_host_answers_pass_the_wall_clock_ceiling_is_refused_and_one_within_it_returns() {
    let limits = Limits {
        deadline: std::time::Duration::from_millis(200),
        wall: std::time::Duration::from_millis(500),
        ..Limits::default()
    };
    let asking = |times: usize| {
        format!(
            "def f(input):\n    for i in range({times}):\n        board.get('/schedules/a')\n    return {{'ok': True}}\n"
        )
    };
    let started = std::time::Instant::now();
    let ended = serve_slowly(&asking(100), &limits, 100).expect_err("the ceiling stops it");
    let took = started.elapsed();
    assert_eq!(ended.code(), "board::plugin::run_deadline", "{ended}");
    assert!(ended.to_string().contains("500 ms"), "{ended}");
    assert!(
        took < std::time::Duration::from_secs(2),
        "stopped after {took:?}"
    );
    let finished = serve_slowly(&asking(3), &limits, 100).expect("300 ms is within the ceiling");
    assert_eq!(finished.output, json!({"ok": true}));
}

#[test]
fn time_latest_of_a_value_100000_levels_deep_is_refused_as_too_deep_and_of_time_crons_result_returns()
 {
    assert_too_deep("n = time.latest(x, 0)", Some(5));
    let source = "def f(input):\n    cron, err = time.cron('0 9 * * *', 'UTC')\n    return {'at': time.latest(cron, 86400)}\n";
    let finished = serve(source, Tier::Lower, &Limits::default())
        .0
        .expect("returns");
    assert_eq!(finished.output, json!({"at": 32400}));
}

#[test]
fn one_host_answer_longer_than_the_ceiling_is_refused_when_it_returns_with_the_line_that_asked() {
    let limits = Limits {
        wall: std::time::Duration::from_millis(300),
        ..Limits::default()
    };
    let source = "def f(input):\n    x = 1\n    board.get('/schedules/a')\n    return {}\n";
    let started = std::time::Instant::now();
    let ended = serve_slowly(source, &limits, 600).expect_err("past the ceiling");
    assert_eq!(ended.code(), "board::plugin::run_deadline", "{ended}");
    assert_eq!(ended.line(), Some(3), "{ended}");
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    let within = serve_slowly(source, &limits, 50).expect("within the ceiling");
    assert_eq!(within.output, json!({}));
}

/// A host that answers each call by running `nested` with the default
/// limits, as Board runs a starlark capability that `board.call` reaches,
/// whose own host answers slowly.
struct Nesting {
    nested: Program,
    ended: Option<Ended>,
}

impl Serve for Nesting {
    fn answer(&mut self, ask: Ask) -> Result<Value, Refusal> {
        match ask {
            Ask::ReadOnly { .. } => Ok(json!(true)),
            Ask::Call { .. } => {
                let mut slow = Slow {
                    delay: std::time::Duration::from_millis(50),
                };
                let ran = Runtime::board().serve(
                    &self.nested,
                    "f",
                    &json!({}),
                    setup(Tier::Owner),
                    &Limits::default(),
                    &mut slow,
                );
                match ran {
                    Ok(finished) => Ok(finished.output),
                    Err(ended) => {
                        let refusal = Refusal {
                            code: ended.code().to_owned(),
                            message: ended.to_string(),
                            ..Refusal::default()
                        };
                        self.ended = Some(ended);
                        Err(refusal)
                    }
                }
            }
            _ => Ok(Value::Null),
        }
    }
}

#[test]
fn a_nested_call_shares_the_outer_calls_ceiling_and_a_call_within_it_returns() {
    // The nested code asks its host for ever, so only a ceiling stops it.
    let asking = |times: &str| {
        Program::parse(
            "nested.star",
            &format!("def f(input):\n    for i in {times}:\n        board.get('/schedules/a')\n    return {{'ok': True}}\n"),
            &Limits::default(),
        )
        .expect("parses")
    };
    let outer = Program::parse(
        "outer.star",
        "def f(input):\n    out, err = board.call('nested.f', {})\n    return {'err': err}\n",
        &Limits::default(),
    )
    .expect("parses");
    let limits = Limits {
        wall: std::time::Duration::from_millis(500),
        ..Limits::default()
    };
    let mut host = Nesting {
        nested: asking("range(1000000)"),
        ended: None,
    };
    let started = std::time::Instant::now();
    let ended = Runtime::board()
        .serve(
            &outer,
            "f",
            &json!({}),
            setup(Tier::Owner),
            &limits,
            &mut host,
        )
        .expect_err("the outer ceiling stops both");
    let took = started.elapsed();
    assert_eq!(ended.code(), "board::plugin::run_deadline", "{ended}");
    assert_eq!(
        host.ended.as_ref().map(Ended::code),
        Some("board::plugin::run_deadline")
    );
    assert!(took < std::time::Duration::from_secs(2), "took {took:?}");
    let mut host = Nesting {
        nested: asking("range(3)"),
        ended: None,
    };
    let finished = Runtime::board()
        .serve(
            &outer,
            "f",
            &json!({}),
            setup(Tier::Owner),
            &limits,
            &mut host,
        )
        .expect("returns within the ceiling");
    assert_eq!(finished.output, json!({"err": null}));
}
