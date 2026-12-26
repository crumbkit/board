//! The lint plugin through the binary: `lint.run` calls each lint a
//! `lint/lint/v1` record under `/lints/` names and lists its findings, or
//! why it could not run, and `lint.handoffs` finds a handoff over its byte
//! budget or written as dated history. Nothing is written or refused
//! because of a finding.

use super::*;

/// A board that enables lint, and runs for the tests that call a lint.
fn board() -> Fixture {
    Fixture::enabling(&["lint", "runs"])
}

/// A `lint/lint/v1` that calls `call` with `input`.
fn lint(call: &str, input: &Value) -> String {
    json!({
        "$type": "lint/lint/v1",
        "call": call,
        "input": input,
        "says": format!("{call} finds what needs tidying."),
    })
    .to_string()
}

/// A Markdown handoff of exactly `bytes` bytes, whose headings are
/// `headings`, padded with prose.
fn handoff(headings: &[&str], bytes: usize) -> String {
    let mut text = String::new();
    for heading in headings {
        text.push_str(heading);
        text.push_str("\n\nSome state.\n\n");
    }
    assert!(text.len() <= bytes, "{} > {bytes}", text.len());
    text.push_str(&"x".repeat(bytes - text.len() - 1));
    text.push('\n');
    text
}

impl Fixture {
    /// `board --json <arguments>` with Board naming the real `board`
    /// binary as its own, so the `board query` lint.handoffs runs reads
    /// this board, keeping its index in the fixture's cache.
    fn real(&self, arguments: &[&str], stdin: &str) -> Output {
        self.real_with(arguments, stdin, None)
    }

    /// [`Fixture::real`], with `data` as `XDG_DATA_HOME`, whose
    /// `board/plugins` holds the installed plugins.
    fn real_with(&self, arguments: &[&str], stdin: &str, data: Option<&Scenario>) -> Output {
        let data = data.map(|data| data.workdir().to_path_buf());
        let context = Context {
            start: self.board.workdir().to_path_buf(),
            home: None,
            cache: Some(self.cache.path().to_path_buf()),
            plugins: data.as_ref().map(|data| data.join("board/plugins")),
            boards: None,
            environment: board_plugin::Environment {
                data: data.map(std::path::PathBuf::into_os_string),
                path: Some(self.path.clone().into()),
                cache: Some(self.cache.path().join("xdg").into_os_string()),
                config: Some(self.cache.path().join("config").into_os_string()),
                binary: Some(super::super::help::binary().into()),
                // The Board the lint runs writes its usage log in the cache.
                inherited: [(
                    OsString::from("XDG_STATE_HOME"),
                    self.cache.path().join("state").into_os_string(),
                )]
                .into_iter()
                .collect(),
                ..board_plugin::Environment::default()
            },
            terminal: false,
            shows_person: false,
            built_in: board_plugins::BUILT_IN,
        };
        let arguments = [BINARY_NAME, "--json"]
            .into_iter()
            .chain(arguments.iter().copied())
            .map(OsString::from);
        run(
            arguments,
            &context,
            &mut stdin.as_bytes(),
            &mut Ran::default(),
        )
    }

    /// The output of `board call <target>` with `flags`.
    fn linted(&self, target: &str, flags: &[&str]) -> Value {
        self.linted_with(target, flags, "")
    }

    /// The output of `board call <target>` with `flags` and `stdin`.
    fn linted_with(&self, target: &str, flags: &[&str], stdin: &str) -> Value {
        let arguments: Vec<&str> = ["call", target]
            .into_iter()
            .chain(flags.iter().copied())
            .collect();
        let output = self.real(&arguments, stdin);
        assert_eq!(output.code, 0, "{}", text(&output.stdout));
        json(&output)["data"]["output"].clone()
    }

    /// The failure `board call <target>` with `flags` and `stdin` prints.
    fn unlinted(&self, target: &str, flags: &[&str], stdin: &str) -> Value {
        let arguments: Vec<&str> = ["call", target]
            .into_iter()
            .chain(flags.iter().copied())
            .collect();
        let output = self.real(&arguments, stdin);
        assert_ne!(output.code, 0, "{}", text(&output.stdout));
        json(&output)
    }
}

/// Of two handoffs, the one a byte over the 8,000-byte budget is found and
/// the one at the budget is not; of two more, the one with three dated
/// headings is found and the one with two, beside a dated line that is no
/// heading and a dated heading inside a code fence, is not.
#[test]
fn handoffs_finds_a_handoff_over_its_budget_or_with_three_dated_headings_and_not_their_twins() {
    let board = board();
    let diary = [
        "# Board: handoff (2026-11-12)",
        "## State",
        "## Progress (2026-11-13)",
        "## Done (2026-11-13, night)",
    ];
    let notes = [
        "# Board: handoff (2026-11-12)",
        "## State",
        "## Release 0.3.0 (2026-11-13)",
        "Shipped on 2026-11-14.",
        "```\n# 2026-11-15 inside a fence\n```",
    ];
    board
        .write("projects/big/handoff.md", &handoff(&["# Big"], 8_001))
        .write("projects/fits/handoff.md", &handoff(&["# Fits"], 8_000))
        .write("projects/diary/handoff.md", &handoff(&diary, 2_000))
        .write("projects/notes/handoff.md", &handoff(&notes, 2_000))
        .write("notes/big.md", &handoff(&["# Elsewhere"], 9_000));
    assert_eq!(
        board.linted("lint.handoffs", &[]),
        json!({"findings": [
            {
                "path": "/projects/big/handoff.md",
                "says": "holds 8,001 bytes, over its budget of 8,000",
            },
            {
                "path": "/projects/diary/handoff.md",
                "says": "has 3 headings that carry a date, at least 3, so it reads as dated history",
            },
        ]})
    );
}

/// A handoff whose size the index does not know, here a link to nothing, is
/// found as not checked, and the handoff over its budget after it is still
/// found. Its twin, a link to a handoff within the budget, is not found.
#[test]
fn handoffs_says_a_handoff_of_unknown_size_is_not_checked_and_still_finds_the_others() {
    let board = board();
    board
        .write("projects/fits/handoff.md", &handoff(&["# Fits"], 8_000))
        .write("projects/over/handoff.md", &handoff(&["# Over"], 8_001));
    let links = [
        ("projects/gone/handoff.md", "missing.md"),
        ("projects/linked/handoff.md", "../fits/handoff.md"),
    ];
    for (path, target) in links {
        board.board.write(path, Item::Symlink(target));
    }
    let findings = json!([
        {
            "path": "/projects/gone/handoff.md",
            "says": "was not checked, because Board does not know its size: its link is broken, or Board cannot read the file or has not fetched it",
        },
        {
            "path": "/projects/over/handoff.md",
            "says": "holds 8,001 bytes, over its budget of 8,000",
        },
    ]);
    assert_eq!(
        board.linted("lint.handoffs", &[]),
        json!({"findings": findings})
    );
    board.write("lints/handoffs.json", &lint("lint.handoffs", &json!({})));
    let ran = board.linted("lint.run", &[]);
    assert_eq!(ran["failed"], 0, "{ran}");
    assert_eq!(ran["lints"][0]["findings"], findings);
}

/// Files `put --as-is` stored under /lints/, valid JSON with no `$type`
/// and bytes that are not JSON, are no lint records, so lint.run skips
/// them and runs the lint record beside them.
#[test]
fn run_skips_files_stored_unchecked_under_lints_and_runs_the_lint_beside_them() {
    let board = board();
    for (at, stdin) in [
        ("/lints/counts", r#"{"call": "lint.handoffs", "count": 2}"#),
        ("/lints/broken", "{\"call\": \"lint.handoffs\""),
    ] {
        let stored = board.real(&["put", "--as-is", at], stdin);
        assert_eq!(stored.code, 0, "{}", text(&stored.stderr));
    }
    board.write("lints/handoffs.json", &lint("lint.handoffs", &json!({})));
    let ran = board.linted("lint.run", &[]);
    assert_eq!(ran["failed"], 0, "{ran}");
    let lints: Vec<&Value> = ran["lints"].as_array().unwrap().iter().collect();
    assert_eq!(lints.len(), 1, "{ran}");
    assert_eq!(lints[0]["lint"], "/lints/handoffs", "{ran}");
}

/// The input sets the glob and both limits, and a handoff found on both
/// counts gives one finding for each.
#[test]
fn handoffs_reads_its_glob_and_limits_from_its_input() {
    let board = board();
    let diary = ["# One 2026-01-01", "## Two 2026-01-02"];
    board
        .write("teams/a/handoff.md", &handoff(&diary, 600))
        .write("projects/a/handoff.md", &handoff(&diary, 600));
    let input = json!({"glob": "/teams/*/handoff.md", "max_bytes": 500, "dated_headings": 2});
    assert_eq!(
        board.linted_with("lint.handoffs", &["--stdin"], &input.to_string()),
        json!({"findings": [
            {
                "path": "/teams/a/handoff.md",
                "says": "holds 600 bytes, over its budget of 500",
            },
            {
                "path": "/teams/a/handoff.md",
                "says": "has 2 headings that carry a date, at least 2, so it reads as dated history",
            },
        ]})
    );
}

#[test]
fn run_with_no_lint_records_lists_none_and_says_how_to_add_one() {
    let board = board();
    assert_eq!(
        board.linted("lint.run", &[]),
        json!({
            "lints": [],
            "total": 0,
            "failed": 0,
            "note": "No lint is on: write a lint/lint/v1 record under /lints/ that names a lint's capability, such as lint.handoffs.",
        })
    );
}

/// An invalid record, a record naming a plugin the board does not enable
/// and a lint that returns no findings list each report why they could not
/// run, first, while a lint that finds something and a clean one still run.
#[test]
fn run_reports_each_lint_that_could_not_run_first_and_still_runs_the_others() {
    let board = board();
    board
        .write("projects/big/handoff.md", &handoff(&["# Big"], 8_001))
        .write(
            "suites/a.json",
            &json!({"$type": "runs/suite/v1", "subjects": ["crumbkit/board"], "method": "Run it."})
                .to_string(),
        )
        .write("lints/handoffs.json", &lint("lint.handoffs", &json!({})))
        .write(
            "lints/quiet.json",
            &lint("lint.handoffs", &json!({"glob": "/teams/*/handoff.md"})),
        )
        .write("lints/disabled.json", &lint("evals.open", &json!({})))
        .write(
            "lints/shapeless.json",
            &lint("runs.latest", &json!({"suite": "/suites/a"})),
        )
        .write(
            "lints/broken.json",
            &json!({"$type": "lint/lint/v1", "call": "lint.handoffs"}).to_string(),
        );
    let output = board.linted("lint.run", &[]);
    let lints = output["lints"].as_array().unwrap();
    let order: Vec<&str> = (lints.iter())
        .map(|entry| entry["lint"].as_str().unwrap())
        .collect();
    assert_eq!(
        order,
        [
            "/lints/broken",
            "/lints/disabled",
            "/lints/shapeless",
            "/lints/handoffs",
            "/lints/quiet",
        ]
    );
    let codes: Vec<&Value> = lints
        .iter()
        .map(|entry| &entry["failure"]["code"])
        .collect();
    assert_eq!(
        codes,
        [
            &json!("lint::lint::invalid"),
            &json!("lint::lint::invalid"),
            &json!("lint::run::bad_findings"),
            &Value::Null,
            &Value::Null,
        ]
    );
    assert!(
        (lints[0]["failure"]["message"].as_str().unwrap()).contains("board::record::invalid"),
        "{output}"
    );
    // A plugin the board does not enable has no row in `board commands
    // list`, so lint.run cannot tell that its capability writes nothing.
    assert!(
        (lints[1]["failure"]["message"].as_str().unwrap())
            .contains("lists no capability evals.open of an enabled plugin"),
        "{output}"
    );
    assert!(
        (lints[2]["failure"]["message"].as_str().unwrap()).contains("runs.latest"),
        "{output}"
    );
    assert_eq!(
        lints[3],
        json!({
            "lint": "/lints/handoffs",
            "call": "lint.handoffs",
            "says": "lint.handoffs finds what needs tidying.",
            "findings": [{
                "path": "/projects/big/handoff.md",
                "says": "holds 8,001 bytes, over its budget of 8,000",
            }],
        })
    );
    assert_eq!(
        lints[4],
        json!({
            "lint": "/lints/quiet",
            "call": "lint.handoffs",
            "says": "lint.handoffs finds what needs tidying.",
            "findings": [],
        })
    );
    assert_eq!(
        (&output["total"], &output["failed"]),
        (&json!(1), &json!(3))
    );
}

/// `--lint` runs only the record it names, and one that names no lint
/// record is refused before any lint runs.
#[test]
fn run_with_a_lint_that_names_no_record_is_refused_and_one_that_names_a_record_runs_it_alone() {
    let board = board();
    board
        .write("projects/big/handoff.md", &handoff(&["# Big"], 8_001))
        .write("lints/handoffs.json", &lint("lint.handoffs", &json!({})))
        .write("lints/other.json", &lint("evals.open", &json!({})));
    let refused = board.unlinted("lint.run", &["--lint", "/lints/absent"], "");
    assert_eq!(refused["code"], "lint::run::unknown_lint", "{refused}");
    let alone = board.linted("lint.run", &["--lint", "/lints/handoffs"]);
    let lints = alone["lints"].as_array().unwrap();
    assert_eq!(lints.len(), 1, "{alone}");
    assert_eq!(lints[0]["lint"], "/lints/handoffs");
    assert_eq!(alone["total"], 1);
}

/// A run that finds something writes nothing: the board stays on its
/// commit with a clean tree.
#[test]
fn a_run_that_finds_something_writes_no_commit() {
    let board = board();
    board
        .write("projects/big/handoff.md", &handoff(&["# Big"], 8_001))
        .write("lints/handoffs.json", &lint("lint.handoffs", &json!({})));
    board.committing();
    let before = board.head();
    assert_eq!(board.linted("lint.run", &[])["total"], 1);
    assert_eq!(board.head(), before);
}

/// A record whose `call` names a capability not declared read-only, one
/// Board lists nowhere, or lint.run itself is reported as invalid and never
/// called, so the run writes nothing; the read-only twin beside them runs.
#[test]
fn run_calls_no_capability_that_may_write_nor_itself_and_runs_its_read_only_twin() {
    let board = Fixture::enabling(&["lint", "projects"]);
    board
        .write("projects/big/handoff.md", &handoff(&["# Big"], 8_001))
        .write("lints/handoffs.json", &lint("lint.handoffs", &json!({})))
        .write("lints/itself.json", &lint("lint.run", &json!({})))
        .write("lints/nowhere.json", &lint("nowhere.lints", &json!({})))
        .write(
            "lints/writes.json",
            &lint("projects.new", &json!({"name": "made", "title": "Made"})),
        );
    board.committing();
    let before = board.head();
    let output = board.linted("lint.run", &[]);
    assert_eq!(board.head(), before);
    assert!(!board.board.workdir().join("projects/made.md").exists());
    let lints = output["lints"].as_array().unwrap();
    let rows: Vec<(&str, &Value)> = (lints.iter())
        .map(|entry| (entry["lint"].as_str().unwrap(), &entry["failure"]["code"]))
        .collect();
    let invalid = json!("lint::lint::invalid");
    assert_eq!(
        rows,
        [
            ("/lints/itself", &invalid),
            ("/lints/nowhere", &invalid),
            ("/lints/writes", &invalid),
            ("/lints/handoffs", &Value::Null),
        ],
        "{output}"
    );
    let message = |at: usize| lints[at]["failure"]["message"].as_str().unwrap();
    assert!(message(0).contains("lint.run itself"), "{output}");
    assert!(
        message(1).contains("lists no capability nowhere.lints"),
        "{output}"
    );
    assert!(
        message(2).contains("list projects.new as read-only"),
        "{output}"
    );
    assert_eq!(
        (&output["total"], &output["failed"]),
        (&json!(1), &json!(3))
    );
}

/// `board query` takes one SELECT with no `;` as its SQL: a statement that
/// holds `;`, starts with another word or starts with `-` fills no
/// argument, so no process starts, beside a twin that does.
#[test]
fn the_query_program_refuses_sql_holding_a_semicolon_or_not_a_select_and_admits_a_plain_select() {
    let text = include_str!("../../../../../plugins/lint/plugin.json");
    let manifest = board_plugin::Manifest::built_in(
        serde_json::from_str(text).unwrap(),
        board_validate::Schema::compile,
    )
    .unwrap();
    let (_, query) = manifest.programs.attribute("query").unwrap();
    let fill = |sql: &str| {
        let given = json!({"sql": sql});
        query.fill(given.as_object().unwrap())
    };
    for (refused, admitted) in [
        ("SELECT 1; DELETE FROM entries", "SELECT 1"),
        ("PRAGMA table_info(entries)", "SELECT logical FROM entries"),
        ("select 1", "SELECT\n1"),
        ("-- SELECT 1", "SELECT '-' AS dash"),
        (" SELECT 1", "SELECT  1"),
    ] {
        assert!(fill(refused).is_err(), "{refused:?}");
        let filled = fill(admitted).unwrap();
        assert_eq!(filled.arguments, ["query", "--json", "--all", admitted]);
    }
}

/// A glob that would put `;` in lint.handoffs' SQL is refused before
/// `board query` starts, with Board's placeholder code, and lint.run
/// reports it in that lint's entry; the glob's twin runs.
#[test]
fn handoffs_with_a_glob_that_puts_a_semicolon_in_its_sql_is_refused_and_its_twin_runs() {
    let board = board();
    board.write(
        "lints/semicolon.json",
        &lint("lint.handoffs", &json!({"glob": "/projects/*;/handoff.md"})),
    );
    let refused = board.unlinted("lint.handoffs", &["--glob", "/projects/*;/handoff.md"], "");
    assert_eq!(refused["code"], "lint::board::refused", "{refused}");
    assert_eq!(
        refused["fields"]["code"], "board::plugin::program_input",
        "{refused}"
    );
    let entry = &board.linted("lint.run", &[])["lints"][0];
    assert_eq!(entry["failure"]["code"], "lint::board::refused", "{entry}");
    let twin = board.linted("lint.handoffs", &["--glob", "/projects/*/handoff.md"]);
    assert_eq!(twin, json!({"findings": []}));
}

/// A glob holding `'` is quoted in the SQL, so it matches the path that
/// holds it.
#[test]
fn handoffs_quotes_a_glob_holding_a_quote() {
    let board = board();
    board.write("projects/o'neil/handoff.md", &handoff(&["# O'Neil"], 8_001));
    let output = board.linted("lint.handoffs", &["--glob", "/projects/o'neil/*"]);
    assert_eq!(output["findings"][0]["path"], "/projects/o'neil/handoff.md");
}

/// The input `lint.root-files` is called with, allowing `names`.
fn allowing(names: &[&str]) -> String {
    json!({"allow": names}).to_string()
}

/// Of a root file the allow list names, a stray root file, a stray record
/// at the root and a stray file in a folder, the stray root file and the
/// stray record are found, each by the name the allow list would take.
#[test]
fn root_files_finds_each_root_file_the_allow_list_does_not_name_and_nothing_in_a_folder() {
    let board = board();
    board
        .write("AGENTS.md", "# Agents\n")
        .write("x.go", "package main\n")
        .write(
            "queue.json",
            &json!({"$type": "lint/lint/v1", "call": "lint.handoffs", "says": "A record."})
                .to_string(),
        )
        .write("notes/stray.go", "package notes\n");
    assert_eq!(
        board.linted_with("lint.root-files", &["--stdin"], &allowing(&["AGENTS.md"])),
        json!({"findings": [
            {
                "path": "/queue",
                "says": "queue.json is at the board root, and the allow list does not name it",
            },
            {
                "path": "/x.go",
                "says": "x.go is at the board root, and the allow list does not name it",
            },
        ]})
    );
}

/// An empty allow list finds every file at the root.
#[test]
fn root_files_with_an_empty_allow_list_finds_every_root_file() {
    let board = board();
    board
        .write("AGENTS.md", "# Agents\n")
        .write("x.go", "package main\n");
    let output = board.linted_with("lint.root-files", &["--stdin"], &allowing(&[]));
    let paths: Vec<&str> = (output["findings"].as_array().unwrap().iter())
        .map(|finding| finding["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["/AGENTS.md", "/x.go"], "{output}");
}

/// An `allow` that is not a list of names is refused with Board's input
/// code before the lint runs, and its twin, a list of names, is admitted.
#[test]
fn root_files_refuses_an_allow_that_is_not_a_list_of_names_and_admits_its_twin() {
    let board = board();
    board.write("x.go", "package main\n");
    for refused in [json!({"allow": "x.go"}), json!({"allow": [1]}), json!({})] {
        let failure = board.unlinted("lint.root-files", &["--stdin"], &refused.to_string());
        assert_eq!(
            failure["code"], "board::plugin::bad_input",
            "{refused}: {failure}"
        );
    }
    assert_eq!(
        board.linted_with("lint.root-files", &["--stdin"], &allowing(&["x.go"])),
        json!({"findings": []})
    );
}

/// A lint record naming `lint.root-files` makes lint.run list its finding.
#[test]
fn run_lists_the_finding_of_a_root_files_lint_record() {
    let board = board();
    board
        .write("AGENTS.md", "# Agents\n")
        .write("sample.jsonl", "{}\n")
        .write(
            "lints/root-files.json",
            &lint("lint.root-files", &json!({"allow": ["AGENTS.md"]})),
        );
    let ran = board.linted("lint.run", &[]);
    assert_eq!(ran["failed"], 0, "{ran}");
    assert_eq!(
        ran["lints"][0]["findings"],
        json!([{
            "path": "/sample.jsonl",
            "says": "sample.jsonl is at the board root, and the allow list does not name it",
        }]),
        "{ran}"
    );
}

#[test]
fn lint_run_refuses_a_lint_whose_capability_runs_a_program() {
    let board = Fixture::enabling(&["lint", "projects"]);
    let data = Scenario::new();
    let ran = data.workdir().join("ran");
    let manifest = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "probe",
        "version": "0.1.0",
        "description": "",
        "run": ["sh", "./run"],
        "capabilities": [{
            "name": "look",
            "description": "Look.",
            "inputSchema": {"type": "object"},
            "outputSchema": {"type": "object"},
            "annotations": {"readOnlyHint": true},
        }],
    });
    let result = json!({"$type": "board/call-result/v1", "output": {"findings": []}});
    let script = format!(
        "cat > /dev/null\necho ran > '{}'\nprintf '%s' '{result}'\n",
        ran.display()
    );
    data.write(
        "board/plugins/probe/plugin.json",
        Item::File(&manifest.to_string()),
    )
    .write("board/plugins/probe/run", Item::File(&script));
    let mut config: Value = serde_json::from_str(&board.read(".board/board.json")).unwrap();
    config["plugins"]
        .as_array_mut()
        .unwrap()
        .push(json!("probe"));
    board
        .write(".board/board.json", &config.to_string())
        .write("lints/handoffs.json", &lint("lint.handoffs", &json!({})))
        .write("lints/look.json", &lint("probe.look", &json!({})));
    let output = board.real_with(&["call", "lint.run"], "", Some(&data));
    assert_eq!(output.code, 0, "{}", text(&output.stdout));
    let output = json(&output)["data"]["output"].clone();
    let lints = output["lints"].as_array().unwrap();
    let entry = |path: &str| lints.iter().find(|entry| entry["lint"] == path).unwrap();
    let look = &entry("/lints/look")["failure"];
    assert_eq!(look["code"], "lint::lint::invalid", "{output}");
    let message = look["message"].as_str().unwrap();
    assert!(
        message.contains("does not list probe.look as read-only"),
        "{message}"
    );
    assert_eq!(entry("/lints/handoffs")["failure"], Value::Null, "{output}");
    assert!(!ran.exists(), "the program of probe.look ran");
}
