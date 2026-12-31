//! The `board` builtins against a host that answers from memory: each
//! refusal beside its admitted twin, and the host-data and write limits.

use serde_json::json;

use super::*;
use crate::Reach;

mod inspect;
mod loads;
mod markdown;
mod programs;

/// A board of records by path that echoes each call's input. It records
/// each ask.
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
            Ask::Get { path, .. } if path == "/schedules/a" => Ok(json!({
                "path": path, "type": "schedules/schedule/v1", "repo": null,
                "degraded": null, "body": {"summary": "a"}
            })),
            Ask::Get { .. } => Ok(Value::Null),
            Ask::Locate { path, .. } if path == "/link/to-effect" => Ok(json!({
                "display": "/effects/secret", "path": "effects/secret.json",
                "repository": "/repo", "mounts": 0, "exists": true,
            })),
            Ask::Locate { path, .. } if path == "/broken/x" => Err(Refusal {
                code: "board::mount::commit_missing".to_owned(),
                message: "commit missing".to_owned(),
                hint: Some("sync it".to_owned()),
                ..Refusal::default()
            }),
            Ask::Locate { path, missing } => Ok(json!({
                "display": path, "path": path.trim_start_matches('/'),
                "repository": "/repo", "mounts": 0, "exists": !missing,
            })),
            Ask::Entries { text, .. } => Ok(json!([
                {"path": "/.board/board", "file": ".board/board.json", "size": 10},
                {"path": "/effects/a", "file": "effects/a.json", "size": 10},
                {"path": "/orders/b", "file": "orders/b.json", "size": 10},
                {"path": "/repos/sub/.board/board", "file": ".board/board.json", "size": 10},
                {"path": "/repos/sub/effects/c", "file": "effects/c.json", "size": 10},
                {"path": "/repos/sub/orders/d", "file": "orders/d.json", "size": 10},
                {"path": "/projects/a/handoff.md", "file": "projects/a/handoff.md", "size": 12, "text": if text { json!("# Hi\n") } else { Value::Null }},
                {"path": "/repos/sub/notes/ok.md", "file": "notes/ok.md", "size": 5},
            ])),
            Ask::Log { path } if path == "/link/to-effect" => Ok(json!({
                "path": "/effects/secret", "entries": [{"blob": "aa"}], "complete": true,
            })),
            Ask::Log { path } if path == "/missing" => Err(Refusal {
                code: "board::path::not_found".to_owned(),
                message: "not found".to_owned(),
                hint: None,
                ..Refusal::default()
            }),
            Ask::Log { path } => Ok(json!({
                "path": path, "entries": [{"blob": "0123"}], "complete": true,
            })),
            Ask::Capabilities => Ok(json!({
                "lint.handoffs": {"read_only": true},
                "projects.new": {"read_only": false},
            })),
            Ask::Refs { path } => Ok(json!({"path": path, "refs": []})),
            Ask::Call { target, .. } if target == "tasks.missing" => Err(Refusal {
                code: "board::call::unknown".to_owned(),
                message: "no such capability".to_owned(),
                hint: Some("run board plugin list".to_owned()),
                ..Refusal::default()
            }),
            Ask::Call { input, .. } => Ok(json!({"echo": input})),
            Ask::Context => Ok(json!({"machine": "mac", "session": null, "remote": null})),
            Ask::Foreign { target, into } if into.starts_with("/repos/") => Ok(json!({
                "path": "/foreign/p-0a1b2c3d",
                "foreign": true,
                "written": true,
                "line": {"path": "/repos/notes/foreign/p-0a1b2c3d", "expect": "none", "record": {
                    "$type": "board/foreign/v1", "target": format!("board://~x{target}"),
                }},
            })),
            Ask::Foreign { target, .. } => Ok(json!({
                "path": target, "foreign": false, "written": false, "line": null,
            })),
            Ask::Run {
                program, arguments, ..
            } if arguments.contains_key("bad") => Err(Refusal {
                code: "board::plugin::program_input".to_owned(),
                message: format!("{program} has no placeholder bad"),
                ..Refusal::default()
            }),
            Ask::Run { program, .. } if program == "slow" => Ok(json!([null, {
                "code": "board::plugin::program_timeout", "message": "slow ran past 1 s", "hint": null
            }])),
            Ask::Run { program, .. } => Ok(json!([
                {"exit": 0, "stdout": format!("ran {program}"), "stderr": ""},
                null
            ])),
            Ask::RunEach { program, inputs } if inputs.iter().any(|each| each.contains_key("bad")) => {
                Err(Refusal {
                    code: "board::plugin::program_input".to_owned(),
                    message: format!("{program} has no placeholder bad"),
                    ..Refusal::default()
                })
            }
            Ask::RunEach { program, inputs } => Ok(Value::Array(
                (inputs.iter())
                    .map(|each| {
                        json!([{"exit": 0, "stdout": format!("ran {program} {}", each["n"]), "stderr": ""}, null])
                    })
                    .collect(),
            )),
        }
    }
}

fn setup() -> Setup {
    Setup {
        reach: Reach {
            name: "schedules".to_owned(),
            writes: vec!["schedules/schedule/v1".to_owned()],
            mounts: Vec::new(),
            customises: None,
        },
        clock: json!({"now": "2026-12-02T10:00:00Z", "utc_offset": 0, "day_start": null, "today": "2026-12-02"}),
    }
}

fn serve(source: &str, limits: &Limits) -> (Result<Finished, Ended>, Vec<Ask>) {
    let program = Program::parse("code.star", source, limits).expect("parses");
    let mut host = Memory::default();
    let result = Runtime::board().serve(&program, "f", &json!({}), setup(), limits, &mut host);
    (result, host.asked)
}

fn output(source: &str) -> Value {
    serve(source, &Limits::default()).0.expect("runs").output
}

fn code(source: &str) -> String {
    let ended = serve(source, &Limits::default()).0.expect_err("refused");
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
        output(source),
        json!({"paths": ["/schedules/a"], "summary": "a", "none": null})
    );
    let mutate =
        "def f(input):\n    board.get('/schedules/a')['body']['summary'] = 'b'\n    return {}\n";
    assert_eq!(code(mutate), "board::plugin::run_failed");
}

#[test]
fn get_asks_with_dangling_and_folder_as_the_code_named_them_and_without_them_by_default() {
    let asked = |call: &str| {
        let source = format!("def f(input):\n    {call}\n    return {{}}\n");
        let (finished, asked) = serve(&source, &Limits::default());
        finished.expect("runs");
        asked
    };
    let get = |dangling, folder| {
        vec![Ask::Get {
            path: "/schedules/b".to_owned(),
            dangling,
            folder,
        }]
    };
    assert_eq!(
        asked("board.get('/schedules/b')"),
        get(Dangling::Refuse, Folder::Ignore)
    );
    assert_eq!(
        asked("board.get('/schedules/b', dangling = True)"),
        get(Dangling::Answer, Folder::Ignore)
    );
    assert_eq!(
        asked("board.get('/schedules/b', folder = True)"),
        get(Dangling::Refuse, Folder::Answer)
    );
}

#[test]
fn a_read_under_effects_is_refused_for_its_path_and_one_beside_it_is_admitted() {
    let refused = "def f(input):\n    board.get('/effects/a')\n    return {}\n";
    let (ended, asked) = serve(refused, &Limits::default());
    let ended = ended.expect_err("refused");
    assert_eq!(ended.code(), "board::plugin::protected");
    assert_eq!(ended.line(), Some(2));
    assert!(asked.is_empty(), "the host was asked {asked:?}");
    let records = "def f(input):\n    board.records(under = '/orders')\n    return {}\n";
    assert_eq!(code(records), "board::plugin::protected");
    let admitted = "def f(input):\n    return {'r': board.refs('/schedules/a')}\n";
    assert_eq!(
        output(admitted),
        json!({"r": {"path": "/schedules/a", "refs": []}})
    );
}

#[test]
fn foreign_queues_the_hosts_foreign_ref_once_whatever_the_plugin_declares_and_refuses_a_protected_path()
 {
    let source = "\
def f(input):
    first = board.foreign('/projects/p', '/repos/notes/tasks/a')
    again = board.foreign('/projects/p', '/repos/notes/tasks/b')
    plain = board.foreign('/projects/p', '/tasks/a')
    return {'first': first, 'again': again, 'plain': plain}
";
    let finished = serve(source, &Limits::default()).0.unwrap();
    let stored = json!({"path": "/foreign/p-0a1b2c3d", "foreign": true, "written": true});
    assert_eq!(finished.output["first"], stored);
    assert_eq!(finished.output["again"]["written"], json!(false));
    assert_eq!(
        finished.output["plain"],
        json!({"path": "/projects/p", "foreign": false, "written": false})
    );
    assert_eq!(finished.writes.len(), 1, "{:?}", finished.writes);
    assert_eq!(
        finished.writes[0]["path"],
        "/repos/notes/foreign/p-0a1b2c3d"
    );
    let protected =
        "def f(input):\n    return board.foreign('/orders/a', '/repos/notes/tasks/a')\n";
    let (ended, asked) = serve(protected, &Limits::default());
    assert_eq!(ended.unwrap_err().code(), "board::plugin::protected");
    assert!(asked.is_empty(), "the host was asked {asked:?}");
}

#[test]
fn put_queues_writes_for_the_host_and_refuses_an_undeclared_type() {
    let declared = "\
def f(input):
    board.put('/schedules/a', {'$type': 'schedules/schedule/v1'}, expect = 'none')
    return {}
";
    let finished = serve(declared, &Limits::default()).0.unwrap();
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
    let ended = serve(undeclared, &Limits::default()).0.unwrap_err();
    assert_eq!(ended.code(), "board::plugin::undeclared_write");
    assert_eq!(ended.line(), Some(3));
    let twice = undeclared.replace(
        "'/tasks/a', {'$type': 'tasks/task/v3'}",
        "'/schedules/b', {'$type': 'schedules/schedule/v1'}",
    );
    assert_eq!(serve(&twice, &Limits::default()).0.unwrap().writes.len(), 2);
}

#[test]
fn a_strict_put_queues_a_line_that_asks_board_to_refuse_its_warnings_and_a_plain_put_does_not() {
    let source = |strict: &str| {
        format!(
            "def f(input):\n    board.put('/schedules/a', {{'$type': 'schedules/schedule/v1'}}{strict})\n    return {{}}\n"
        )
    };
    let strict = serve(&source(", strict = True"), &Limits::default())
        .0
        .unwrap();
    assert_eq!(
        strict.writes,
        vec![
            json!({"path": "/schedules/a", "record": {"$type": "schedules/schedule/v1"}, "strict": true})
        ]
    );
    let plain = serve(&source(", strict = False"), &Limits::default())
        .0
        .unwrap();
    assert_eq!(
        plain.writes,
        vec![json!({"path": "/schedules/a", "record": {"$type": "schedules/schedule/v1"}})]
    );
}

/// The line `board.absent` queues expects none, so Board refuses it while a
/// file is there and never removes one. It names a path of any type, since
/// it writes nothing, and no protected one.
#[test]
fn absent_queues_a_check_that_a_path_holds_nothing_and_refuses_a_protected_path() {
    let source =
        |path: &str| format!("def f(input):\n    board.absent('{path}')\n    return {{}}\n");
    let finished = serve(&source("/tasks/a"), &Limits::default()).0.unwrap();
    assert_eq!(
        finished.writes,
        vec![json!({"path": "/tasks/a", "expect": "none", "remove": true, "ignore_unmatch": true})]
    );
    for path in ["/effects/a", "/orders/a", "/.board/board"] {
        let ended = serve(&source(path), &Limits::default()).0.unwrap_err();
        assert_eq!(ended.code(), "board::plugin::protected", "{path}");
    }
}

#[test]
fn a_foreign_ref_is_queued_beside_a_check_that_its_path_holds_nothing_and_once() {
    let source = "\
def f(input):
    board.absent('/repos/notes/foreign/p-0a1b2c3d')
    one = board.foreign('/projects/p', '/repos/notes/tasks/a')
    two = board.foreign('/projects/p', '/repos/notes/tasks/a')
    return {'written': [one['written'], two['written']]}
";
    let finished = serve(source, &Limits::default()).0.unwrap();
    assert_eq!(finished.output, json!({"written": [true, false]}));
    assert_eq!(finished.writes.len(), 2);
}

#[test]
fn call_sends_the_input_and_returns_the_output_or_the_refusal() {
    let source = "\
def f(input):
    out, err = board.call('tasks.add', {'n': 1})
    none, refused = board.call('tasks.missing', {})
    return {'out': out, 'err': err, 'none': none, 'code': refused['code']}
";
    let (finished, asked) = serve(source, &Limits::default());
    assert_eq!(
        finished.expect("returns").output,
        json!({"out": {"echo": {"n": 1}}, "err": null, "none": null, "code": "board::call::unknown"})
    );
    assert_eq!(
        asked.first(),
        Some(&Ask::Call {
            target: "tasks.add".to_owned(),
            input: json!({"n": 1})
        })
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
    let Err(Ended::Refused(bare)) = serve(unhinted, &Limits::default()).0 else {
        panic!("refused without a hint")
    };
    assert_eq!((bare.code.as_str(), bare.hint), ("a::b::c", None));
    let Err(Ended::Refused(refusal)) = serve(source, &Limits::default()).0 else {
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
    let Err(Ended::Refused(refusal)) = serve(named, &Limits::default()).0 else {
        panic!("refused")
    };
    assert_eq!(
        serde_json::Value::Object(refusal.fields),
        json!({"field": "grace"})
    );
    let listed = "def f(input):\n    refuse('a::b::c', 'no', 'hint', fields = ['grace'])\n";
    assert_eq!(code(listed), "board::plugin::run_failed");
}

#[test]
fn clock_and_context_give_what_the_host_pinned_with_the_name() {
    let source =
        "def f(input):\n    return {'clock': board.clock()['today'], 'context': board.context()}\n";
    assert_eq!(
        output(source),
        json!({
            "clock": "2026-12-02",
            "context": {"machine": "mac", "session": null, "remote": null, "name": "schedules"}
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
    let ended = serve(source, &small).0.unwrap_err();
    assert_eq!(ended.code(), "board::plugin::run_host_data");
    let roomy = Limits {
        host_data_bytes: 1_000,
        ..Limits::default()
    };
    assert!(serve(source, &roomy).0.is_ok());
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
    let ended = serve(&source(6), &limits).0.unwrap_err();
    assert_eq!(ended.code(), "board::plugin::run_writes");
    let finished = serve(&source(5), &limits).0.unwrap();
    assert_eq!(finished.writes.len(), 5);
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
    let (finished, asked) = serve(quiet, &Limits::default());
    assert!(finished.is_ok(), "{finished:?}");
    assert!(asked.is_empty(), "the host was asked {asked:?}");
    let asking = "def f(input):\n    return {'machine': board.context()['machine']}\n";
    let (finished, asked) = serve(asking, &Limits::default());
    assert_eq!(finished.unwrap().output, json!({"machine": "mac"}));
    assert_eq!(asked, vec![Ask::Context]);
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
    Runtime::board().serve(&program, "f", &json!({}), setup(), limits, &mut host)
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

/// A plugin's starlark source that nests a list `levels` deep in `x`, then
/// runs `then` on line 5.
fn nested(levels: usize, then: &str) -> String {
    format!(
        "def f(input):\n    x = []\n    for i in range({levels}):\n        x = [x]\n    {then}\n    return {{}}\n"
    )
}

/// `then`, run on `x` wrapped `wraps` times, is refused as too deep, with
/// nothing queued or called.
fn assert_too_deep(wraps: usize, then: &str) {
    let (ended, asked) = serve(&nested(wraps, then), &Limits::default());
    let ended = ended.expect_err("refused");
    assert_eq!(ended.code(), "board::plugin::run_depth", "{then}: {ended}");
    assert!(ended.to_string().contains("128 levels"), "{then}: {ended}");
    assert!(
        !asked.iter().any(|ask| matches!(ask, Ask::Call { .. })),
        "{asked:?}"
    );
}

/// `then`, run on `x` wrapped `wraps` times, which runs past the depth
/// counter.
fn admitted(wraps: usize, then: &str) -> (Result<Finished, Ended>, Vec<Ask>) {
    serve(&nested(wraps, then), &Limits::default())
}

/// `levels` nested empty lists as JSON.
fn lists(levels: usize) -> Value {
    (0..levels).fold(json!([]), |inner, _| json!([inner]))
}

// In each test below `x` holds `wraps + 1` lists and the dict around it
// adds a level, so 127 wraps make 129 levels and 126 make 128.

#[test]
fn output_129_levels_deep_is_refused_as_too_deep_and_output_128_deep_returns() {
    assert_too_deep(127, "return {'x': x}");
    let finished = admitted(126, "return {'x': x}").0.expect("returns");
    assert_eq!(finished.output, json!({"x": lists(126)}));
}

#[test]
fn output_100000_levels_deep_is_refused_as_too_deep_without_overflowing_the_stack() {
    assert_too_deep(100_000, "return {'x': x}");
}

#[test]
fn a_put_record_129_levels_deep_is_refused_and_one_128_deep_queues() {
    let put = "board.put('/schedules/a', {'$type': 'schedules/schedule/v1', 'x': x})";
    assert_too_deep(127, put);
    let finished = admitted(126, put).0.expect("queues");
    assert_eq!(
        finished.writes,
        vec![
            json!({"path": "/schedules/a", "record": {"$type": "schedules/schedule/v1", "x": lists(126)}})
        ]
    );
}

#[test]
fn a_call_input_129_levels_deep_is_refused_and_one_128_deep_is_sent() {
    let call = "out, err = board.call('tasks.available', {'x': x})";
    assert_too_deep(127, call);
    let (_, asked) = admitted(126, call);
    assert!(
        asked.iter().any(
            |ask| matches!(ask, Ask::Call { input, .. } if *input == json!({"x": lists(126)}))
        ),
        "{asked:?}"
    );
}

#[test]
fn refuse_fields_129_levels_deep_are_refused_as_too_deep_and_fields_128_deep_refuse() {
    let refusing = "refuse('a::b::c', 'no', None, fields = {'x': x})";
    assert_too_deep(127, refusing);
    let ended = admitted(126, refusing)
        .0
        .expect_err("the code's own refusal");
    assert_eq!(ended.code(), "a::b::c");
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
    let finished = serve(source, &Limits::default()).0.expect("queues");
    assert_eq!(finished.writes.len(), 1);
}

/// Limits whose deadline and wall-clock ceiling are both [`MAX_DEADLINE`]
/// (30 s), far above what the host answers take in the half of a test that
/// must return, so a pause of the machine that runs the test cannot pass
/// them.
///
/// [`MAX_DEADLINE`]: crate::MAX_DEADLINE
fn ample_limits() -> Limits {
    Limits {
        deadline: crate::MAX_DEADLINE,
        wall: crate::MAX_DEADLINE,
        ..Limits::default()
    }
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
    let finished =
        serve_slowly(&asking(3), &ample_limits(), 100).expect("300 ms is within the ceiling");
    assert_eq!(finished.output, json!({"ok": true}));
}

#[test]
fn time_latest_of_a_value_129_levels_deep_is_refused_as_too_deep_and_of_time_crons_result_returns()
{
    // `x` alone holds `wraps + 1` lists.
    assert_too_deep(128, "n = time.latest(x, 0)");
    let source = "def f(input):\n    cron, err = time.cron('0 9 * * *', 'UTC')\n    return {'at': time.latest(cron, 86400)}\n";
    let finished = serve(source, &Limits::default()).0.expect("returns");
    assert_eq!(finished.output, json!({"at": 32400}));
}

#[test]
fn one_host_answer_longer_than_the_ceiling_is_refused_when_it_returns_and_a_shorter_one_returns() {
    let limits = Limits {
        wall: std::time::Duration::from_millis(300),
        ..Limits::default()
    };
    let source = "def f(input):\n    x = 1\n    board.get('/schedules/a')\n    return {}\n";
    let started = std::time::Instant::now();
    let ended = serve_slowly(source, &limits, 600).expect_err("past the ceiling");
    assert_eq!(ended.code(), "board::plugin::run_deadline", "{ended}");
    assert_eq!(
        ended.line(),
        None,
        "a refusal at a host answer names no line"
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    let within = serve_slowly(source, &ample_limits(), 50).expect("within the ceiling");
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
            Ask::Call { .. } => {
                let mut slow = Slow {
                    delay: std::time::Duration::from_millis(50),
                };
                let ran = Runtime::board().serve(
                    &self.nested,
                    "f",
                    &json!({}),
                    setup(),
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
        .serve(&outer, "f", &json!({}), setup(), &limits, &mut host)
        .expect_err("the outer ceiling stops both");
    let took = started.elapsed();
    assert_eq!(ended.code(), "board::plugin::run_deadline", "{ended}");
    assert_eq!(
        host.ended.as_ref().map(Ended::code),
        Some("board::plugin::run_deadline")
    );
    assert!(took < std::time::Duration::from_secs(2), "took {took:?}");
    // A call within the ceiling returns. It runs under the default ceiling,
    // because a slow runner took over 500 ms for three answers of 50 ms each.
    host.nested = asking("range(3)");
    let default = Limits::default();
    let finished = Runtime::board()
        .serve(&outer, "f", &json!({}), setup(), &default, &mut host)
        .expect("returns within the ceiling");
    assert_eq!(finished.output, json!({"err": null}));
}

#[starlark::starlark_module]
fn panicking(builder: &mut starlark::environment::GlobalsBuilder) {
    /// Panics, as a bug in a builtin would.
    fn explode() -> starlark::Result<starlark::values::none::NoneType> {
        panic!("a builtin's bug")
    }
}

#[test]
fn a_panic_inside_a_builtin_is_refused_as_failed_and_writes_nothing() {
    let runtime = Runtime::with(|builder| {
        crate::board::builtins(builder);
        panicking(builder);
    });
    let source = |then: &str| {
        format!(
            "def f(input):\n    board.put('/schedules/a', {{'$type': 'schedules/schedule/v1'}})\n    {then}\n    return {{}}\n"
        )
    };
    let limits = Limits::default();
    let run = |then: &str| {
        let program = Program::parse("code.star", &source(then), &limits).expect("parses");
        runtime.serve(
            &program,
            "f",
            &json!({}),
            setup(),
            &limits,
            &mut Memory::default(),
        )
    };
    let ended = run("explode()").expect_err("the panic is refused");
    assert_eq!(ended.code(), "board::plugin::run_failed", "{ended}");
    assert!(ended.to_string().contains("panicked"), "{ended}");
    let finished = run("x = 1").expect("the same code without the panic runs");
    assert_eq!(finished.writes.len(), 1);
}

struct PanickingHost;

impl Serve for PanickingHost {
    fn answer(&mut self, _ask: Ask) -> Result<Value, Refusal> {
        panic!("a host bug")
    }
}

#[test]
fn a_panic_inside_the_host_propagates_out_of_serve() {
    let limits = Limits::default();
    let program = Program::parse(
        "code.star",
        "def f(input):\n    board.get('/schedules/a')\n    return {}\n",
        &limits,
    )
    .expect("parses");
    let mut host = PanickingHost;
    let payload = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Runtime::board().serve(&program, "f", &json!({}), setup(), &limits, &mut host)
    }))
    .expect_err("the host panic propagates");
    let message = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str));
    assert_eq!(message, Some("a host bug"));
}
