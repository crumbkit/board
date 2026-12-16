//! A refused or degraded record costs memory bounded by the faults its
//! refusal lists, never by the number of validator errors or the size of
//! the value. Each shape below makes the validator report one large value
//! thousands of times, and each command that checks it, a put, the first
//! indexing command in a fresh clone and a plugin's checked output, runs
//! as its own process under `/usr/bin/time`, which reads its peak resident
//! memory.
#![cfg(test)]
#![expect(
    clippy::disallowed_methods,
    reason = "the peak memory of a run can only be read from a child process"
)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

const MIB: u64 = 1024 * 1024;

/// The peak resident memory, in bytes, and the time of `board <arguments>`
/// run in `directory` with `stdin`, its plugins in `data`. Its exit code
/// must be `code`.
fn measured(
    directory: &Path,
    data: &Path,
    arguments: &[&str],
    stdin: &[u8],
    code: i32,
) -> (u64, Duration) {
    let report = tempfile::NamedTempFile::new().unwrap();
    let mut command = Command::new("/usr/bin/time");
    if cfg!(target_os = "macos") {
        command.arg("-l");
    } else {
        command.args(["-f", "%M"]);
    }
    command
        .arg("-o")
        .arg(report.path())
        .arg(env!("CARGO_BIN_EXE_board"))
        .args(arguments)
        .current_dir(directory)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", data)
        .env("XDG_DATA_HOME", data)
        .env("XDG_CACHE_HOME", data.join("cache"))
        .env("XDG_CONFIG_HOME", data.join("config"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let started = Instant::now();
    let mut child = command.spawn().expect("the test needs /usr/bin/time");
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    let output = child.wait_with_output().unwrap();
    let took = started.elapsed();
    assert_eq!(
        output.status.code(),
        Some(code),
        "board {arguments:?}: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let report = std::fs::read_to_string(report.path()).unwrap();
    (peak(&report), took)
}

/// The peak resident memory, in bytes, that `/usr/bin/time` reports: in
/// bytes on macOS, on a line that names it, and in kilobytes elsewhere,
/// alone on the last line.
fn peak(report: &str) -> u64 {
    let number = |line: &str| line.split_whitespace().next()?.parse::<u64>().ok();
    if cfg!(target_os = "macos") {
        let line = report
            .lines()
            .find(|line| line.contains("maximum resident set size"));
        line.and_then(number).unwrap_or_else(|| panic!("{report}"))
    } else {
        let line = report.lines().rev().find(|line| number(line).is_some());
        line.and_then(number).unwrap_or_else(|| panic!("{report}")) * 1024
    }
}

/// A schema in which each of 250 identical branches refuses a value, under
/// a `$ref` that recurs at `a`, so the validator reports a value about
/// 250 times at each level above it.
fn recursive() -> Value {
    let branches = vec![json!({"type": "array"}); 250];
    json!({
        "$ref": "#/$defs/n",
        "$defs": {"n": {"allOf": branches, "properties": {"a": {"$ref": "#/$defs/n"}}}}
    })
}

/// A record of type `record_type` nesting a 100 KB string 100 levels deep
/// at `a`.
fn nested(record_type: Option<&str>) -> Value {
    let mut value = json!("x".repeat(100_000));
    for _ in 0..100 {
        value = json!({"a": value});
    }
    if let Some(record_type) = record_type {
        value["$type"] = json!(record_type);
    }
    value
}

/// An array of `count` strings of `size` bytes each, at `k`, in a record
/// of type `record_type`.
fn strings(record_type: &str, count: usize, size: usize) -> Value {
    json!({"$type": record_type, "k": vec!["s".repeat(size); count]})
}

/// The types each shape uses, as files of a board.
fn types() -> Vec<(String, String)> {
    let described = json!({
        "type": "object",
        "properties": {"z": {"type": "array", "items": {"type": "string", "description": "d".repeat(1_400)}}}
    });
    let keyed = json!({"type": "integer", "enum": [1], "const": 1, "minimum": 1, "multipleOf": 1});
    let five = json!({
        "type": "object",
        "properties": {"k": {"type": "array", "items": {"allOf": vec![keyed; 250]}}}
    });
    let one = json!({
        "type": "object",
        "properties": {"k": {"type": "array", "items": {"allOf": vec![json!({"type": "integer"}); 250]}}}
    });
    [
        ("deep", recursive()),
        ("zeros", described),
        ("five", five),
        ("one", one),
    ]
    .into_iter()
    .map(|(name, schema)| {
        (
            format!(".board/types/lr/{name}/v1.schema.json"),
            schema.to_string(),
        )
    })
    .collect()
}

/// A board with the types and, when given, one committed record at `path`;
/// it enables the plugin `deep`.
fn board(record: Option<(&str, &Value)>) -> Scenario {
    let scenario = Scenario::new();
    let config = json!({"$type": "board/config/v1", "commit_on_put": false, "plugins": ["deep"]});
    let mut files = types();
    files.push((".board/board.json".to_owned(), config.to_string()));
    if let Some((path, record)) = record {
        files.push((path.to_owned(), record.to_string()));
    }
    let files: Vec<(&str, &str)> = (files.iter())
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    scenario.commit(&files);
    Scenario::clone_of(&scenario)
}

/// A data directory with the plugin `deep`, whose capability `go` prints
/// `output`, checked against [`recursive`].
fn plugin(output: &Value) -> Scenario {
    let data = Scenario::new();
    let manifest = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "deep",
        "version": "1.0.0",
        "description": "",
        "run": ["sh", "./run"],
        "capabilities": [{
            "name": "go",
            "description": "",
            "inputSchema": {"type": "object"},
            "outputSchema": recursive()
        }]
    });
    let result = json!({"$type": "board/call-result/v1", "output": output});
    data.write(
        "board/plugins/deep/plugin.json",
        Item::File(&manifest.to_string()),
    )
    .write(
        "board/plugins/deep/result.json",
        Item::File(&result.to_string()),
    )
    .write(
        "board/plugins/deep/run",
        Item::File("#!/bin/sh\ncat > /dev/null\ncat result.json\n"),
    );
    data
}

/// A run of a shape, which gives its peak memory and its time.
type Run<'a> = dyn Fn() -> (u64, Duration) + 'a;

/// One run of a shape: what it is, its peak memory in MiB on main at
/// 878b16df, built in the same test profile on an Apple silicon Mac, and
/// whether it must finish within a second.
struct Shape {
    name: &'static str,
    main_mib: u64,
    within_a_second: bool,
}

/// Asserts that `shape`'s run took at most twice main's peak memory, and
/// under a second when it must.
fn holds(shape: &Shape, (bytes, took): (u64, Duration)) {
    let mib = bytes.div_ceil(MIB);
    assert!(
        mib <= 2 * shape.main_mib,
        "{}: {mib} MiB, over twice main's {} MiB, in {took:?}",
        shape.name,
        shape.main_mib
    );
    if shape.within_a_second {
        assert!(
            took < Duration::from_secs(1),
            "{}: {took:?}, {mib} MiB",
            shape.name
        );
    }
}

#[test]
fn a_record_that_many_subschemas_refuse_costs_at_most_twice_mains_memory_wherever_it_is_checked() {
    let data = plugin(&nested(None));
    let fresh = || tempfile::tempdir().unwrap();
    let put = |record: &Value| {
        let scenario = board(None);
        let home = fresh();
        measured(
            scenario.workdir(),
            home.path(),
            &["put", "--strict", "/r"],
            record.to_string().as_bytes(),
            1,
        )
    };
    let first = |record: &Value, arguments: &[&str], code: i32| {
        let scenario = board(Some(("k/r.json", record)));
        let home = fresh();
        measured(scenario.workdir(), home.path(), arguments, b"", code)
    };
    let runs: [(Shape, Box<Run<'_>>); 8] = [
        (
            Shape {
                name: "put of a 100 KB record nested 100 deep",
                main_mib: 43,
                within_a_second: true,
            },
            Box::new(|| put(&nested(Some("lr/deep/v1")))),
        ),
        (
            Shape {
                name: "put of a 1 MB array of zeros",
                main_mib: 250,
                // Main takes as long: reading 1 MB of JSON took 0.6 s here
                // and 1.2 s on a CI runner, whatever the refusal costs.
                within_a_second: false,
            },
            Box::new(|| put(&json!({"$type": "lr/zeros/v1", "z": vec![0; 500_000]}))),
        ),
        (
            Shape {
                name: "put of 1,000 strings of 2 KB",
                main_mib: 309,
                within_a_second: false,
            },
            Box::new(|| put(&strings("lr/five/v1", 1_000, 2_000))),
        ),
        (
            Shape {
                name: "first ls of the nested record",
                main_mib: 43,
                within_a_second: true,
            },
            Box::new(|| first(&nested(Some("lr/deep/v1")), &["ls", "/k"], 0)),
        ),
        (
            Shape {
                name: "first ls of 4,000 strings of 2.5 KB",
                main_mib: 438,
                within_a_second: false,
            },
            Box::new(|| first(&strings("lr/one/v1", 4_000, 2_500), &["ls", "/k"], 0)),
        ),
        (
            Shape {
                name: "first search of 4,000 strings of 2.5 KB",
                main_mib: 439,
                within_a_second: false,
            },
            Box::new(|| first(&strings("lr/one/v1", 4_000, 2_500), &["search", "s"], 0)),
        ),
        (
            Shape {
                name: "first check of 4,000 strings of 2.5 KB",
                main_mib: 439,
                within_a_second: false,
            },
            Box::new(|| first(&strings("lr/one/v1", 4_000, 2_500), &["check"], 1)),
        ),
        (
            Shape {
                name: "plugin output nested 100 deep",
                main_mib: 41,
                within_a_second: true,
            },
            Box::new(|| {
                let scenario = board(None);
                measured(
                    scenario.workdir(),
                    data.workdir(),
                    &["call", "deep.go"],
                    b"{}",
                    1,
                )
            }),
        ),
    ];
    // macOS scans a new executable the first time it runs, which took
    // about a second, so one run that is not measured goes first.
    let warm = fresh();
    measured(warm.path(), warm.path(), &["--version"], b"", 0);
    for (shape, run) in &runs {
        holds(shape, run());
    }
}
