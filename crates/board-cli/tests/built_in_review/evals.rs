//! The evals plugin through the binary, with runs enabled beside it: what
//! `evals.about` and `evals.open` list, what the shipped schema admits, and
//! what the shipped folder's manifest and skill say.

use super::*;

const INVALID: Option<&str> = Some("board::record::invalid");

/// A board that enables evals and runs.
fn board() -> Fixture {
    Fixture::enabling(&["evals", "runs"])
}

/// An `evals/eval/v1` record asking `question` about gix, planned, with
/// `fields` added or replacing its own.
fn eval(question: &str, fields: &Value) -> String {
    record(
        json!({
            "$type": "evals/eval/v1",
            "question": question,
            "subjects": ["o/gix"],
            "status": "planned",
        }),
        fields,
    )
}

fn suite() -> String {
    json!({"$type": "runs/suite/v1", "subjects": ["o/gix"], "method": "Run it."}).to_string()
}

/// A run of `suite` with one passing result.
fn run(suite: &str) -> String {
    let run = json!({
        "$type": "runs/run/v1",
        "suite": suite,
        "by": "claude",
        "started": "2026-10-01T09:00:00Z",
        "scope": "full",
        "results": [{"case": "one", "outcome": "pass"}],
    });
    run.to_string()
}

/// The paths of the evals `evals.<capability>` lists with `flags`, in order.
fn paths(board: &Fixture, capability: &str, flags: &[&str]) -> Vec<String> {
    let output = board.call(&format!("evals.{capability}"), flags);
    (output["evals"].as_array().unwrap().iter())
        .map(|eval| eval["path"].as_str().unwrap().to_owned())
        .collect()
}

/// A repository whose board enables evals and runs, holding `files`.
fn evals_repository(files: &[(&str, String)]) -> (Scenario, ObjectId) {
    repository(&["evals", "runs"], files)
}

#[test]
fn about_lists_the_evals_that_name_a_subject_whatever_their_status_with_their_question_and_verdict()
{
    let board = board();
    board
        .write(
            "evals/planned.json",
            &eval("Planned?", &json!({"informs": "Pick a git library."})),
        )
        .write(
            "evals/done.json",
            &eval(
                "Done?",
                &json!({"subjects": ["o/gix", "o/git2"], "status": "concluded", "verdict": "supported", "conclusion": "Yes."}),
            ),
        )
        .write("evals/other.json", &eval("Other?", &json!({"subjects": ["o/serde"]})));
    let output = board.call("evals.about", &["--subject", "o/gix"]);
    assert_eq!(
        output,
        json!({
            "evals": [
                {
                    "path": "/evals/done",
                    "question": "Done?",
                    "subjects": ["o/gix", "o/git2"],
                    "status": "concluded",
                    "verdict": "supported",
                    "decision": null,
                    "informs": null,
                },
                {
                    "path": "/evals/planned",
                    "question": "Planned?",
                    "subjects": ["o/gix"],
                    "status": "planned",
                    "verdict": null,
                    "decision": null,
                    "informs": "Pick a git library.",
                },
            ],
            "total": 2,
            "truncated": false,
        })
    );
}

#[test]
fn about_matches_a_subject_without_regard_to_case_and_misses_a_different_subject() {
    let board = board();
    board.write(
        "evals/a.json",
        &eval("A?", &json!({"subjects": ["o/GitOxide"]})),
    );
    for asked in ["o/gitoxide", "O/GITOXIDE", "o/GitOxide"] {
        assert_eq!(paths(&board, "about", &["--subject", asked]), ["/evals/a"]);
    }
    for missed in ["git", "gitoxide2"] {
        assert_eq!(
            paths(&board, "about", &["--subject", missed]),
            Vec::<String>::new()
        );
    }
}

#[test]
fn about_quotes_a_subject_so_it_matches_only_itself() {
    let board = board();
    board
        .write(
            "evals/a.json",
            &eval("A?", &json!({"subjects": ["/notes/it's"]})),
        )
        .write(
            "evals/b.json",
            &eval("B?", &json!({"subjects": ["/notes/other"]})),
        );
    assert_eq!(
        paths(&board, "about", &["--subject", "/notes/it's"]),
        ["/evals/a"]
    );
    assert_eq!(
        paths(&board, "about", &["--subject", "x' OR '1'='1"]),
        Vec::<String>::new()
    );
}

#[test]
fn an_eval_that_is_removed_is_no_longer_listed_by_about_or_open() {
    let board = board();
    board
        .write("evals/a.json", &eval("A?", &json!({})))
        .write("evals/b.json", &eval("B?", &json!({"status": "running"})));
    assert_eq!(
        paths(&board, "about", &["--subject", "o/gix"]),
        ["/evals/a", "/evals/b"]
    );
    assert_eq!(paths(&board, "open", &[]), ["/evals/a", "/evals/b"]);
    board.delete("evals/a.json");
    assert_eq!(
        paths(&board, "about", &["--subject", "o/gix"]),
        ["/evals/b"]
    );
    assert_eq!(paths(&board, "open", &[]), ["/evals/b"]);
}

#[test]
fn a_record_of_another_type_or_one_the_schema_refuses_is_not_an_eval() {
    let board = board();
    board
        .write("evals/ok.json", &eval("Ok?", &json!({})))
        .write(
            "evals/odd-status.json",
            &eval("Odd?", &json!({"status": "someday"})),
        )
        // The plugin could read this one, which ignores fields it does not
        // know; Board's verdict leaves it out.
        .write(
            "evals/colour.json",
            &eval("Colour?", &json!({"colour": "red"})),
        )
        .write(
            "notes/stray.json",
            r#"{"$type": "other/thing/v1", "subjects": ["o/gix"]}"#,
        );
    assert_eq!(
        paths(&board, "about", &["--subject", "o/gix"]),
        ["/evals/ok"]
    );
}

#[test]
fn board_replaces_a_looser_eval_schema_that_no_eval_needs_and_answers_with_the_shipped_one() {
    let board = board();
    let ruled = json!({"status": "concluded", "verdict": "refuted"});
    board.write("evals/ruled.json", &eval("Ruled?", &ruled));
    assert_eq!(
        paths(&board, "about", &["--subject", "o/gix"]),
        ["/evals/ruled"]
    );
    let (shipped, _) = board.unstamped(LOOSENED);
    loosen(&board);
    assert_eq!(
        paths(&board, "about", &["--subject", "o/gix"]),
        ["/evals/ruled"]
    );
    assert_eq!(board.unstamped(LOOSENED), (shipped, true));
}

#[test]
fn board_refuses_the_call_naming_a_concluded_eval_with_no_verdict_that_only_the_looser_schema_admits()
 {
    let board = board();
    loosen(&board);
    let open = json!({"status": "concluded"});
    board.write("evals/open.json", &eval("Open?", &open));
    let refused = board.refusal("evals.about", &["--subject", "o/gix"]);
    assert_eq!(
        refused["code"], "board::plugin::schema_differs",
        "{refused}"
    );
    assert_eq!(refused["fields"]["schema"], LOOSENED);
    assert_eq!(refused["fields"]["needed_by"], json!(["/evals/open"]));
    assert_eq!(refused["fields"]["needed"], 1);
    assert!(board.unstamped(LOOSENED).0.get("if").is_none());
}

/// The board's copy of the eval schema.
const LOOSENED: &str = ".board/types/evals/eval/v1.schema.json";

/// Loosens the board's copy of the eval schema so that a concluded eval
/// needs no verdict.
fn loosen(board: &Fixture) {
    let (mut loosened, _) = board.unstamped(LOOSENED);
    let schema = loosened.as_object_mut().unwrap();
    schema.remove("if");
    schema.remove("then");
    board.write(LOOSENED, &loosened.to_string());
}

#[test]
fn an_eval_whose_run_reaches_nothing_is_still_listed() {
    let board = board();
    board
        .write("suites/s.json", &suite())
        .write("suites/s/runs/1.json", &run("/suites/s"))
        .write(
            "evals/ok.json",
            &eval("Ok?", &json!({"runs": ["/suites/s/runs/1"]})),
        )
        .write(
            "evals/lost.json",
            &eval("Lost?", &json!({"runs": ["/suites/s/runs/2"]})),
        );
    assert_eq!(
        paths(&board, "about", &["--subject", "o/gix"]),
        ["/evals/lost", "/evals/ok"]
    );
}

#[test]
fn about_and_open_answer_the_same_from_a_cold_cache() {
    let board = board();
    board
        .write("evals/a.json", &eval("A?", &json!({"status": "running"})))
        .write(
            "evals/b.json",
            &eval(
                "B?",
                &json!({"status": "concluded", "verdict": "refuted", "conclusion": "No."}),
            ),
        )
        .write("evals/c.json", &eval("C?", &json!({"status": "abandoned"})))
        .write("evals/d.json", &eval("D?", &json!({})));
    for (target, flags) in [
        ("evals.about", &["--subject", "GIX"][..]),
        ("evals.open", &[]),
    ] {
        let warm = board.call(target, flags);
        assert_eq!(board.answer(target, flags, true), warm, "{target}");
    }
}

#[test]
fn about_and_open_show_at_most_their_limit_and_say_how_many_they_left_out() {
    let board = board();
    // Each eval names gix and the mount /repos/x, so all three cases list the
    // same three evals; the mount matters only to the `--mount` case.
    for name in ["a", "b", "c"] {
        board.write(
            &format!("evals/{name}.json"),
            &eval("Q?", &json!({"mounts": ["/repos/x"]})),
        );
    }
    for (target, flags) in [
        ("evals.about", &["--subject", "o/gix"][..]),
        ("evals.about", &["--mount", "/repos/x"]),
        ("evals.open", &[]),
    ] {
        let with = |limit: &str| {
            let flags: Vec<&str> = flags.iter().copied().chain(["--limit", limit]).collect();
            board.call(target, &flags)
        };
        let cut = with("2");
        let listed: Vec<&Value> = cut["evals"]
            .as_array()
            .unwrap()
            .iter()
            .map(|eval| &eval["path"])
            .collect();
        assert_eq!(listed, [&json!("/evals/a"), &json!("/evals/b")], "{target}");
        assert_eq!(
            (&cut["total"], &cut["truncated"]),
            (&json!(3), &json!(true))
        );
        let whole = with("3");
        assert_eq!(whole["evals"].as_array().unwrap().len(), 3);
        assert_eq!(
            (&whole["total"], &whole["truncated"]),
            (&json!(3), &json!(false))
        );
    }
}

#[test]
fn a_limit_outside_one_to_a_hundred_or_an_empty_subject_is_refused_by_board_before_the_plugin_runs()
{
    let board = board();
    for name in ["a", "b", "c"] {
        board.write(&format!("evals/{name}.json"), &eval("A?", &json!({})));
    }
    for (target, flags) in [
        ("evals.about", &["--subject", "o/gix"][..]),
        ("evals.open", &[]),
    ] {
        for limit in ["0", "101"] {
            let flags: Vec<&str> = flags.iter().copied().chain(["--limit", limit]).collect();
            let refused = board.refusal(target, &flags);
            assert_eq!(refused["code"], "board::plugin::bad_input", "{refused}");
        }
        for limit in ["1", "100"] {
            let flags: Vec<&str> = flags.iter().copied().chain(["--limit", limit]).collect();
            assert_eq!(board.call(target, &flags)["total"], 3, "{target} {limit}");
        }
    }
    let refused = board.refusal("evals.about", &["--subject", ""]);
    assert_eq!(refused["code"], "board::plugin::bad_input", "{refused}");
}

#[test]
fn about_answers_across_two_mounted_repositories_and_the_boards_own_evals() {
    let board = board();
    let (first, first_commit) = evals_repository(&[(
        "evals/pin-gix.json",
        eval("Does gix pin?", &json!({"informs": "Pick a library."})),
    )]);
    let (second, second_commit) = evals_repository(&[
        (
            "evals/clone-speed.json",
            eval("Is gix fast?", &json!({"subjects": ["o/gix", "o/git2"]})),
        ),
        (
            "evals/unrelated.json",
            eval("Is serde fast?", &json!({"subjects": ["o/serde"]})),
        ),
    ]);
    mount(&board, "repos/first.json", &first, first_commit);
    mount(&board, "repos/second.json", &second, second_commit);
    board.write("evals/local.json", &eval("Does gix build?", &json!({})));
    let everywhere = [
        "/evals/local",
        "/repos/first/evals/pin-gix",
        "/repos/second/evals/clone-speed",
    ];
    assert_eq!(paths(&board, "about", &["--subject", "o/gix"]), everywhere);
    assert_eq!(
        paths(&board, "about", &["--subject", "o/serde"]),
        ["/repos/second/evals/unrelated"]
    );
    let cold = board.answer("evals.about", &["--subject", "o/gix"], true);
    assert_eq!(cold, board.call("evals.about", &["--subject", "o/gix"]));
}

#[test]
fn a_mounted_eval_the_mounted_boards_schemas_refuse_is_not_listed_and_one_they_admit_is() {
    let board = board();
    // The plugin could read this one; the mounted board's schema refuses
    // its extra field.
    let (mounted, commit) = evals_repository(&[
        ("evals/good.json", eval("Good?", &json!({}))),
        (
            "evals/broken.json",
            eval("Broken?", &json!({"colour": "red"})),
        ),
    ]);
    mount(&board, "repos/repo.json", &mounted, commit);
    assert_eq!(
        paths(&board, "about", &["--subject", "o/gix"]),
        ["/repos/repo/evals/good"]
    );
}

#[test]
fn about_a_mount_lists_the_evals_that_name_its_mount_here_and_in_mounted_boards() {
    let board = board();
    let (crumbkit, commit) = evals_repository(&[(
        "evals/regression.json",
        eval(
            "Still green?",
            &json!({"subjects": ["o/crumbkit"], "mounts": ["/repos/crumbkit"]}),
        ),
    )]);
    mount(&board, "repos/crumbkit.json", &crumbkit, commit);
    board
        .write(
            "evals/clap.json",
            &eval(
                "Does clap fit?",
                &json!({"subjects": ["o/clap"], "mounts": ["/repos/crumbkit"], "informs": "Pick a parser."}),
            ),
        )
        .write("evals/named-only.json", &eval("Named only?", &json!({"subjects": ["o/crumbkit"]})))
        .write(
            "evals/other.json",
            &eval("Other repo?", &json!({"subjects": ["o/clap"], "mounts": ["/repos/clap"]})),
        );
    let output = board.call("evals.about", &["--mount", "/repos/crumbkit"]);
    assert_eq!(
        output,
        json!({
            "evals": [
                {
                    "path": "/evals/clap",
                    "question": "Does clap fit?",
                    "subjects": ["o/clap"],
                    "status": "planned",
                    "verdict": null,
                    "decision": null,
                    "informs": "Pick a parser.",
                },
                {
                    "path": "/repos/crumbkit/evals/regression",
                    "question": "Still green?",
                    "subjects": ["o/crumbkit"],
                    "status": "planned",
                    "verdict": null,
                    "decision": null,
                    "informs": null,
                },
            ],
            "total": 2,
            "truncated": false,
        })
    );
    assert_eq!(
        paths(&board, "about", &["--mount", "/repos/crumb"]),
        Vec::<String>::new()
    );
    assert_eq!(
        paths(&board, "about", &["--subject", "/repos/crumbkit"]),
        Vec::<String>::new()
    );
    let cold = board.answer("evals.about", &["--mount", "/repos/crumbkit"], true);
    assert_eq!(cold, output);
}

#[test]
fn about_takes_exactly_one_of_subject_and_mount_and_board_refuses_anything_else_before_the_plugin_runs()
 {
    let board = board();
    let eval_a = eval("A?", &json!({"mounts": ["/repos/x"]}));
    board.write("evals/a.json", &eval_a);
    let refused: [&[&str]; 4] = [
        &[],
        &["--limit", "5"],
        &["--subject", "o/gix", "--mount", "/repos/x"],
        &["--mount", ""],
    ];
    for flags in refused {
        let error = board.refusal("evals.about", flags);
        assert_eq!(
            error["code"], "board::plugin::bad_input",
            "{flags:?}: {error}"
        );
    }
    let unknown: [&[&str]; 2] = [
        &["--repo", "/repos/x"],
        &["--mount", "/repos/x", "--x", "1"],
    ];
    for flags in unknown {
        let error = board.refusal("evals.about", flags);
        assert_eq!(error["code"], "board::cli::usage", "{flags:?}: {error}");
    }
    let admitted: [&[&str]; 3] = [
        &["--subject", "o/gix"],
        &["--mount", "/repos/x"],
        &["--mount", "/repos/x", "--limit", "5"],
    ];
    for flags in admitted {
        assert_eq!(board.call("evals.about", flags)["total"], 1, "{flags:?}");
    }
}

#[test]
fn about_a_mount_lists_the_evals_that_live_in_its_mount_and_not_those_in_a_mount_sharing_its_prefix()
 {
    let board = board();
    // Evals in a repository's own board leave `mounts` out; they are found
    // by where they live.
    let (crumbkit, crumbkit_commit) = evals_repository(&[
        (
            "evals/own.json",
            eval("Own?", &json!({"subjects": ["o/crumbkit"]})),
        ),
        (
            "evals/names-clap.json",
            eval(
                "Names clap?",
                &json!({"subjects": ["o/crumbkit"], "mounts": ["/repos/clap"]}),
            ),
        ),
    ]);
    let (sibling, sibling_commit) =
        evals_repository(&[("evals/near.json", eval("Near?", &json!({})))]);
    let (wild, wild_commit) = evals_repository(&[("evals/wild.json", eval("Wild?", &json!({})))]);
    mount(&board, "repos/crumbkit.json", &crumbkit, crumbkit_commit);
    mount(
        &board,
        "repos/crumbkit-extra.json",
        &sibling,
        sibling_commit,
    );
    mount(&board, "repos/crumb_it.json", &wild, wild_commit);
    let inside = [
        "/repos/crumbkit/evals/names-clap",
        "/repos/crumbkit/evals/own",
    ];
    assert_eq!(
        paths(&board, "about", &["--mount", "/repos/crumbkit"]),
        inside
    );
    for (mount, expected) in [
        (
            "/repos/crumbkit-extra",
            &["/repos/crumbkit-extra/evals/near"][..],
        ),
        ("/repos/crumb", &[]),
        ("/repos/crumb_it", &["/repos/crumb_it/evals/wild"]),
        ("/repos/crumb%", &[]),
        ("/repos/crumbkit/evals/own", &[]),
    ] {
        assert_eq!(
            paths(&board, "about", &["--mount", mount]),
            expected,
            "{mount}"
        );
    }
    let cold = board.answer("evals.about", &["--mount", "/repos/crumbkit"], true);
    assert_eq!(
        cold,
        board.call("evals.about", &["--mount", "/repos/crumbkit"])
    );
}

#[test]
fn about_a_mount_counts_and_limits_the_evals_in_its_mount_with_those_that_name_it() {
    let board = board();
    let (mounted, commit) = evals_repository(&[
        ("evals/b.json", eval("B?", &json!({}))),
        ("evals/c.json", eval("C?", &json!({"mounts": ["/repos/x"]}))),
    ]);
    mount(&board, "repos/x.json", &mounted, commit);
    board.write(
        "evals/a.json",
        &eval("A?", &json!({"mounts": ["/repos/x"]})),
    );
    let cut = board.call("evals.about", &["--mount", "/repos/x", "--limit", "2"]);
    let listed: Vec<&Value> = cut["evals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|eval| &eval["path"])
        .collect();
    assert_eq!(listed, [&json!("/evals/a"), &json!("/repos/x/evals/b")]);
    assert_eq!(
        (&cut["total"], &cut["truncated"]),
        (&json!(3), &json!(true))
    );
}

#[test]
fn open_lists_planned_and_running_evals_and_leaves_out_concluded_and_abandoned_ones() {
    let board = board();
    board
        .write(
            "evals/b-running.json",
            &eval("B?", &json!({"subjects": ["o/serde"], "status": "running"})),
        )
        .write(
            "evals/a-planned.json",
            &eval("A?", &json!({"informs": "Pick a library."})),
        )
        .write(
            "evals/done.json",
            &eval(
                "Done?",
                &json!({"status": "concluded", "verdict": "supported", "conclusion": "Yes."}),
            ),
        )
        .write(
            "evals/dropped.json",
            &eval("Dropped?", &json!({"status": "abandoned"})),
        );
    let output = board.call("evals.open", &[]);
    assert_eq!(
        output,
        json!({
            "evals": [
                {
                    "path": "/evals/a-planned",
                    "question": "A?",
                    "subjects": ["o/gix"],
                    "status": "planned",
                    "verdict": null,
                    "decision": null,
                    "informs": "Pick a library.",
                },
                {
                    "path": "/evals/b-running",
                    "question": "B?",
                    "subjects": ["o/serde"],
                    "status": "running",
                    "verdict": null,
                    "decision": null,
                    "informs": null,
                },
            ],
            "total": 2,
            "truncated": false,
        })
    );
}

#[test]
fn an_eval_that_concludes_leaves_the_open_list() {
    let board = board();
    board.write("evals/a.json", &eval("A?", &json!({"status": "running"})));
    assert_eq!(paths(&board, "open", &[]), ["/evals/a"]);
    let concluded = json!({"status": "concluded", "verdict": "refuted", "conclusion": "No."});
    board.write("evals/a.json", &eval("A?", &concluded));
    assert_eq!(paths(&board, "open", &[]), Vec::<String>::new());
}

#[test]
fn open_lists_the_open_evals_of_two_mounted_repositories() {
    let board = board();
    let (first, first_commit) = evals_repository(&[
        ("evals/a.json", eval("A?", &json!({}))),
        (
            "evals/done.json",
            eval("D?", &json!({"status": "abandoned"})),
        ),
    ]);
    let (second, second_commit) =
        evals_repository(&[("evals/b.json", eval("B?", &json!({"status": "running"})))]);
    mount(&board, "repos/first.json", &first, first_commit);
    mount(&board, "repos/second.json", &second, second_commit);
    assert_eq!(
        paths(&board, "open", &[]),
        ["/repos/first/evals/a", "/repos/second/evals/b"]
    );
}

#[test]
fn board_lists_evals_as_enabled_and_enabling_wrote_the_schema_it_ships() {
    let board = Fixture::enabling_via_cli(&["evals"]);
    let report = board.json(&["plugin", "list"]);
    let plugin = (report["data"].as_array().unwrap().iter())
        .find(|plugin| plugin["name"] == "evals")
        .unwrap();
    assert_eq!(
        (&plugin["status"], &plugin["enabled"]),
        (&json!("ok"), &json!(true))
    );
    assert_eq!(plugin.get("run"), None);
    let shipped = shipped("evals");
    assert_eq!(shipped.len(), 1);
    for (path, text) in shipped {
        assert_eq!(unstamped(&board.read(&path)), text, "{path}");
    }
}

#[test]
fn each_of_the_four_statuses_is_admitted_and_any_other_is_refused() {
    let board = board();
    board
        .write(
            "evals/planned.json",
            &eval("P?", &json!({"status": "planned"})),
        )
        .write(
            "evals/running.json",
            &eval("R?", &json!({"status": "running"})),
        )
        .write(
            "evals/abandoned.json",
            &eval("A?", &json!({"status": "abandoned"})),
        )
        .write(
            "evals/concluded.json",
            &eval(
                "C?",
                &json!({"status": "concluded", "verdict": "supported"}),
            ),
        )
        .write(
            "evals/someday.json",
            &eval("S?", &json!({"status": "someday"})),
        );
    assert_eq!(
        board.checked("/evals/"),
        codes(&[
            ("/evals/planned", None),
            ("/evals/running", None),
            ("/evals/abandoned", None),
            ("/evals/concluded", None),
            ("/evals/someday", INVALID),
        ])
    );
}

#[test]
fn a_concluded_eval_needs_a_verdict_and_an_unfinished_one_does_not() {
    let board = board();
    board
        .write(
            "evals/with.json",
            &eval("W?", &json!({"status": "concluded", "verdict": "refuted"})),
        )
        .write(
            "evals/without.json",
            &eval("W?", &json!({"status": "concluded"})),
        )
        .write(
            "evals/running.json",
            &eval("R?", &json!({"status": "running"})),
        )
        .write(
            "evals/odd.json",
            &eval("O?", &json!({"status": "concluded", "verdict": "maybe"})),
        );
    assert_eq!(
        board.checked("/evals/"),
        codes(&[
            ("/evals/with", None),
            ("/evals/without", INVALID),
            ("/evals/running", None),
            ("/evals/odd", INVALID),
        ])
    );
}

#[test]
fn an_eval_needs_a_question_subjects_and_a_status() {
    let board = board();
    board.write("evals/whole.json", &eval("W?", &json!({})));
    for missing in ["question", "subjects", "status"] {
        let mut record: Value = serde_json::from_str(&eval("M?", &json!({}))).unwrap();
        record.as_object_mut().unwrap().remove(missing);
        board.write(&format!("evals/no-{missing}.json"), &record.to_string());
    }
    board.write(
        "evals/no-subjects-listed.json",
        &eval("N?", &json!({"subjects": []})),
    );
    assert_eq!(
        board.checked("/evals/"),
        codes(&[
            ("/evals/whole", None),
            ("/evals/no-question", INVALID),
            ("/evals/no-subjects", INVALID),
            ("/evals/no-status", INVALID),
            ("/evals/no-subjects-listed", INVALID),
        ])
    );
}

#[test]
fn an_eval_refers_to_suites_and_runs_and_holds_no_other_field() {
    let board = board();
    let full = json!({"suites": ["/suites/s"], "runs": ["/suites/s/runs/1"], "informs": "Pick."});
    board
        .write("suites/s.json", &suite())
        .write("suites/s/runs/1.json", &run("/suites/s"))
        .write("evals/full.json", &eval("F?", &full))
        .write(
            "evals/method.json",
            &eval("M?", &json!({"method": "Run it."})),
        )
        .write("evals/colour.json", &eval("C?", &json!({"colour": "red"})));
    assert_eq!(
        board.checked("/evals/"),
        codes(&[
            ("/evals/full", None),
            ("/evals/method", INVALID),
            ("/evals/colour", INVALID),
        ])
    );
}

#[test]
fn an_eval_whose_suite_or_run_is_the_wrong_type_or_missing_is_degraded() {
    let board = board();
    let right = json!({"suites": ["/suites/s"], "runs": ["/suites/s/runs/1"]});
    board
        .write("suites/s.json", &suite())
        .write("suites/s/runs/1.json", &run("/suites/s"))
        .write("evals/right.json", &eval("R?", &right))
        .write(
            "evals/suite-is-run.json",
            &eval("S?", &json!({"suites": ["/suites/s/runs/1"]})),
        )
        .write(
            "evals/run-is-suite.json",
            &eval("U?", &json!({"runs": ["/suites/s"]})),
        )
        .write(
            "evals/run-gone.json",
            &eval("G?", &json!({"runs": ["/suites/s/runs/2"]})),
        );
    assert_eq!(
        board.checked("/evals/"),
        codes(&[
            ("/evals/right", None),
            ("/evals/suite-is-run", Some("board::ref::wrong_type")),
            ("/evals/run-is-suite", Some("board::ref::wrong_type")),
            ("/evals/run-gone", Some("board::ref::dangling")),
        ])
    );
}

#[test]
fn an_eval_names_each_repository_by_its_mount_and_one_the_board_does_not_have_is_dangling() {
    let board = board();
    let (crumbkit, commit) = evals_repository(&[]);
    mount(&board, "repos/crumbkit.json", &crumbkit, commit);
    let named = |fields: Value| {
        let mut fields = fields;
        fields["subjects"] = json!(["o/crumbkit"]);
        eval("Q?", &fields)
    };
    board
        .write(
            "evals/mounted.json",
            &named(json!({"mounts": ["/repos/crumbkit"]})),
        )
        .write("evals/none.json", &named(json!({})))
        .write(
            "evals/missing.json",
            &named(json!({"mounts": ["/repos/crumbkit", "/repos/gone"]})),
        )
        .write(
            "evals/by-name.json",
            &named(json!({"mounts": ["crumbkit/crumbkit"]})),
        )
        .write(
            "evals/not-a-list.json",
            &named(json!({"mounts": "/repos/crumbkit"})),
        )
        .write(
            "evals/old-key.json",
            &named(json!({"repos": ["/repos/crumbkit"]})),
        );
    assert_eq!(
        board.checked("/evals/"),
        codes(&[
            ("/evals/mounted", None),
            ("/evals/none", None),
            ("/evals/missing", Some("board::ref::dangling")),
            ("/evals/by-name", Some("board::ref::malformed")),
            ("/evals/not-a-list", INVALID),
            ("/evals/old-key", INVALID),
        ])
    );
}

#[test]
fn board_refs_on_a_repositorys_mount_lists_the_evals_that_name_it_and_no_others() {
    let board = board();
    let mut repositories = Vec::new();
    for name in ["crumbkit", "clap"] {
        // Each holds a file of its own; two identical repositories would
        // share one commit and be one object.
        let (root, commit) = evals_repository(&[("README.md", name.to_owned())]);
        mount(&board, &format!("repos/{name}.json"), &root, commit);
        repositories.push(root);
    }
    board
        .write(
            "evals/a.json",
            &eval("A?", &json!({"mounts": ["/repos/crumbkit"]})),
        )
        .write(
            "evals/b.json",
            &eval("B?", &json!({"mounts": ["/repos/clap", "/repos/crumbkit"]})),
        )
        .write(
            "evals/c.json",
            &eval("C?", &json!({"mounts": ["/repos/clap"]})),
        )
        .write("evals/d.json", &eval("D?", &json!({})));
    let naming = |path: &str| {
        let report = board.json(&["refs", path]);
        let mut links: Vec<(String, Value)> = (report["data"][0]["to"].as_array().unwrap().iter())
            .map(|link| {
                (
                    link["logical"].as_str().unwrap().to_owned(),
                    link["pointers"].clone(),
                )
            })
            .collect();
        links.sort_by(|a, b| a.0.cmp(&b.0));
        links
    };
    let link = |path: &str, pointer: &str| (path.to_owned(), json!([pointer]));
    assert_eq!(
        naming("/repos/crumbkit"),
        [link("/evals/a", "/mounts/0"), link("/evals/b", "/mounts/1")]
    );
    assert_eq!(
        naming("/repos/clap"),
        [link("/evals/b", "/mounts/0"), link("/evals/c", "/mounts/0")]
    );
}

#[test]
fn an_eval_a_hook_wrote_names_the_plugin_and_hook_and_nothing_else() {
    let board = board();
    board
        .write(
            "evals/hooked.json",
            &eval("H?", &json!({"written_by": "runs/test-run"})),
        )
        .write(
            "evals/prose.json",
            &eval("P?", &json!({"written_by": "the test hook"})),
        )
        .write("evals/empty.json", &eval("E?", &json!({"written_by": ""})));
    assert_eq!(
        board.checked("/evals/"),
        codes(&[
            ("/evals/hooked", None),
            ("/evals/prose", INVALID),
            ("/evals/empty", INVALID),
        ])
    );
}

/// A `plans/decision/v1` record whose refs are `refs`.
fn decision(refs: &[&str]) -> String {
    json!({
        "$type": "plans/decision/v1",
        "decision": "Do it.",
        "why": "It is needed.",
        "by": {"session": "local_0a1b"},
        "decided": "2026-10-01T09:00:00Z",
        "refs": refs,
    })
    .to_string()
}

fn with_decisions() -> Fixture {
    Fixture::enabling(&["evals", "runs", "plans"])
}

#[test]
fn an_eval_whose_decision_is_prose_is_invalid_and_its_twins_with_informs_or_a_decision_pass() {
    let board = with_decisions();
    board
        .write("projects/a/decisions/d.json", &decision(&[]))
        .write(
            "evals/prose.json",
            &eval("P?", &json!({"decision": "Pick."})),
        )
        .write(
            "evals/words.json",
            &eval("W?", &json!({"informs": "Pick."})),
        )
        .write(
            "evals/typed.json",
            &eval("T?", &json!({"decision": "/projects/a/decisions/d"})),
        )
        .write(
            "evals/wrong.json",
            &eval("X?", &json!({"decision": "/evals/words"})),
        );
    assert_eq!(
        board.checked("/evals/"),
        codes(&[
            ("/evals/prose", Some("board::ref::malformed")),
            ("/evals/words", None),
            ("/evals/typed", None),
            ("/evals/wrong", Some("board::ref::wrong_type")),
        ])
    );
}

/// The `evals/eval/v1` record in the fenced `json` block under SKILL.md's
/// "An eval in a board with no mounts", the one an agent copies.
fn skill_example() -> Value {
    let skill = include_str!("../../../../plugins/evals/SKILL.md");
    let (_, section) = skill
        .split_once("\n## An eval in a board with no mounts\n")
        .expect("SKILL.md has the section");
    let (_, fenced) = section.split_once("```json\n").expect("a json block");
    let (block, _) = fenced.split_once("```").expect("the block ends");
    serde_json::from_str(block).unwrap()
}

#[test]
fn the_skills_example_eval_is_written_checked_and_found_in_a_board_that_mounts_no_repositories() {
    let board = board();
    let unmounted = board.run(&["--json", "ls", "/repos"]);
    assert_eq!(
        unmounted.error.as_deref(),
        Some("board::path::not_found"),
        "{}",
        text(&unmounted.stdout)
    );
    let example = skill_example();
    assert_eq!(example.get("mounts"), None, "{example}");
    assert_eq!(example["status"], "planned");
    let put = board.run_with(&["put", "/evals/example"], &example.to_string());
    assert_eq!(put.code, 0, "{}", text(&put.stderr));
    let checked = board.run(&["check"]);
    assert_eq!(checked.code, 0, "{}", text(&checked.stdout));
    let [subject] = example["subjects"].as_array().unwrap().as_slice() else {
        panic!("one subject in {example}")
    };
    let (_, name) = subject.as_str().unwrap().split_once('/').unwrap();
    assert_eq!(
        paths(&board, "about", &["--subject", name]),
        ["/evals/example"]
    );
    assert_eq!(paths(&board, "open", &[]), ["/evals/example"]);
}

#[test]
fn the_skills_example_eval_with_a_bare_subject_is_refused_by_a_strict_put_as_the_skill_warns() {
    let board = board();
    let mut example = skill_example();
    example["subjects"] = json!(["clap"]);
    let put = board.run_with(&["put", "--strict", "/evals/example"], &example.to_string());
    assert_eq!(put.code, 1, "{}", text(&put.stderr));
    assert_eq!(put.error.as_deref(), INVALID, "{}", text(&put.stderr));
}

/// A bare name matches an `owner/name` subject by its name, as it did
/// before subjects named repositories, and never a board path's last part.
#[test]
fn a_bare_name_matches_a_repository_subject_by_its_name_and_not_a_paths_last_part() {
    let board = board();
    board
        .write(
            "evals/a.json",
            &eval("A?", &json!({"subjects": ["clap-rs/clap"]})),
        )
        .write(
            "evals/b.json",
            &eval("B?", &json!({"subjects": ["/repos/clap"]})),
        )
        .write(
            "evals/c.json",
            &eval("C?", &json!({"subjects": ["o/clapper"]})),
        );
    assert_eq!(paths(&board, "about", &["--subject", "CLAP"]), ["/evals/a"]);
    assert_eq!(
        paths(&board, "about", &["--subject", "clap-rs/clap"]),
        ["/evals/a"]
    );
    assert_eq!(
        paths(&board, "about", &["--subject", "/repos/clap"]),
        ["/evals/b"]
    );
}

/// Starlark's `lower` folds every letter, so a board-path subject that
/// differs only in a non-ASCII letter's case matches, and a different
/// letter does not.
#[test]
fn a_board_path_subject_matches_ignoring_the_case_of_a_non_ascii_letter() {
    let board = board();
    board.write(
        "evals/a.json",
        &eval("A?", &json!({"subjects": ["/topics/Äpfel"]})),
    );
    for asked in ["/topics/äpfel", "/TOPICS/ÄPFEL"] {
        assert_eq!(paths(&board, "about", &["--subject", asked]), ["/evals/a"]);
    }
    assert_eq!(
        paths(&board, "about", &["--subject", "/topics/apfel"]),
        Vec::<String>::new()
    );
}

#[test]
fn an_eval_degraded_by_a_reference_is_listed_and_its_twin_degraded_by_its_own_content_is_not() {
    let board = board();
    board
        .write(
            "evals/dangling.json",
            &eval("D?", &json!({"suites": ["/suites/gone"]})),
        )
        .write(
            "evals/invalid.json",
            &eval("I?", &json!({"suites": ["/suites/gone"], "colour": "red"})),
        );
    let checked = board.checked("/evals/");
    assert_eq!(
        checked["/evals/dangling"].as_deref(),
        Some("board::ref::dangling")
    );
    assert_eq!(checked["/evals/invalid"].as_deref(), INVALID);
    assert_eq!(paths(&board, "open", &[]), ["/evals/dangling"]);
    assert_eq!(
        paths(&board, "about", &["--subject", "o/gix"]),
        ["/evals/dangling"]
    );
}

/// The shipped eval schema with every property admitting any value and
/// none required, so a mounted board holding it admits evals the plugin
/// cannot read.
fn loose_schema() -> String {
    let (_, shipped) = shipped("evals").remove(0);
    let mut schema: Value = serde_json::from_str(&shipped).unwrap();
    let object = schema.as_object_mut().unwrap();
    for key in ["required", "additionalProperties", "if", "then"] {
        object.remove(key);
    }
    for property in object["properties"].as_object_mut().unwrap().values_mut() {
        *property = json!({});
    }
    board_model::canonical_json(&schema).as_str().to_owned()
}

/// A board mounting at `/repos/loose` a repository whose eval schema
/// admits anything, holding `evals` by name, and the repository, which
/// must outlive the board's calls.
fn loosely_mounted(evals: &[(String, Value)]) -> (Fixture, Scenario) {
    let board = board();
    let config = json!({"$type": "board/config/v1", "plugins": ["evals", "runs"]}).to_string();
    let schemas: Vec<(String, String)> = (shipped("evals").into_iter())
        .map(|(path, _)| (path, loose_schema()))
        .chain(shipped("runs"))
        .collect();
    let files: Vec<(String, String)> = (evals.iter())
        .map(|(name, fields)| {
            let mut eval = json!({
                "$type": "evals/eval/v1",
                "question": "Q?",
                "subjects": ["o/gix"],
                "status": "planned",
            });
            for (key, value) in fields.as_object().unwrap() {
                eval[key] = value.clone();
            }
            (format!("evals/{name}.json"), eval.to_string())
        })
        .collect();
    let mut tree: Vec<(&str, &str)> = vec![(".board/board.json", &config)];
    tree.extend(schemas.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    tree.extend(files.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let repository = Scenario::new();
    let commit = repository.commit(&tree);
    mount(&board, "repos/loose.json", &repository, commit);
    (board, repository)
}

/// Each misshapen field beside a well-formed twin of the same field.
fn twins() -> Vec<(Value, Value)> {
    vec![
        (json!({"question": null}), json!({"question": ""})),
        (json!({"question": 5}), json!({"question": "5"})),
        (json!({"subjects": []}), json!({"subjects": ["o/gix"]})),
        (
            json!({"subjects": ["o/gix", 5]}),
            json!({"subjects": ["o/gix", "5"]}),
        ),
        (json!({"subjects": "o/gix"}), json!({"subjects": ["o/gix"]})),
        (json!({"status": 5}), json!({"status": "running"})),
        (json!({"status": null}), json!({"status": "planned"})),
        (json!({"verdict": 5}), json!({"verdict": "refuted"})),
        (json!({"decision": 5}), json!({"decision": "/d"})),
        (json!({"informs": ["Pick."]}), json!({"informs": "Pick."})),
        (
            json!({"mounts": "/repos/loose"}),
            json!({"mounts": ["/repos/loose"]}),
        ),
    ]
}

#[test]
fn a_misshapen_eval_is_left_out_and_its_well_formed_twin_is_listed() {
    let twins = twins();
    let evals: Vec<(String, Value)> = (twins.iter().enumerate())
        .flat_map(|(n, (misshapen, twin))| {
            [
                (format!("{n}-misshapen"), misshapen.clone()),
                (format!("{n}-twin"), twin.clone()),
            ]
        })
        .collect();
    let (board, _repository) = loosely_mounted(&evals);
    let listed = paths(&board, "about", &["--mount", "/repos/loose"]);
    let expected: Vec<String> = (0..twins.len())
        .map(|n| format!("/repos/loose/evals/{n}-twin"))
        .collect();
    let mut sorted = expected.clone();
    sorted.sort();
    assert_eq!(listed, sorted);
}

/// A mounted board can hold a status and a verdict this Board does not
/// know. `about` and `open` list that eval with both as written, as they
/// list its twin holding known values; `open` lists it because it is not
/// known to be concluded or abandoned.
#[test]
fn an_eval_with_a_status_and_verdict_this_board_does_not_know_is_listed_as_written_like_its_twin() {
    for (status, verdict) in [("running", "refuted"), ("paused", "mixed")] {
        let (board, _repository) = loosely_mounted(&[(
            "l".to_owned(),
            json!({"status": status, "verdict": verdict}),
        )]);
        for (target, flags) in [
            ("evals.about", &["--mount", "/repos/loose"][..]),
            ("evals.open", &[]),
        ] {
            let listed = &board.call(target, flags)["evals"];
            assert_eq!(listed.as_array().unwrap().len(), 1, "{target}: {listed}");
            assert_eq!(listed[0]["path"], "/repos/loose/evals/l");
            assert_eq!(listed[0]["status"], status);
            assert_eq!(listed[0]["verdict"], verdict);
        }
    }
}

#[test]
fn a_limit_written_as_a_decimal_whole_number_is_read_as_that_number() {
    let board = board();
    for name in ["a", "b", "c"] {
        board.write(&format!("evals/{name}.json"), &eval("A?", &json!({})));
    }
    for (target, input) in [
        ("evals.open", r#"{"limit": 2.0}"#),
        ("evals.about", r#"{"subject": "o/gix", "limit": 2.0}"#),
    ] {
        let output = board.run_with(&["--json", "call", target, "--stdin"], input);
        assert_eq!(output.code, 0, "{target}: {}", text(&output.stdout));
        let answered = &json(&output)["data"]["output"];
        assert_eq!(answered["evals"].as_array().unwrap().len(), 2, "{answered}");
        assert_eq!(
            (&answered["total"], &answered["truncated"]),
            (&json!(3), &json!(true))
        );
    }
}

#[test]
fn evals_offers_no_migrate_and_still_answers_open() {
    let board = board();
    let refused = board.refusal("evals.migrate", &[]);
    assert_eq!(refused["code"], "board::plugin::no_capability", "{refused}");
    assert_eq!(
        board.call("evals.open", &[]),
        json!({"evals": [], "total": 0, "truncated": false})
    );
}

/// The shipped folder's manifest.
fn manifest() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../plugins/evals/plugin.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The `description` of SKILL.md's frontmatter, a single-quoted YAML
/// scalar on one line.
fn skill_description() -> String {
    let skill = include_str!("../../../../plugins/evals/SKILL.md");
    let line = (skill.lines())
        .find_map(|line| line.strip_prefix("description: "))
        .unwrap();
    let quoted = line.strip_prefix('\'').unwrap().strip_suffix('\'').unwrap();
    quoted.replace("''", "'")
}

#[test]
fn the_shipped_manifest_offers_about_open_and_new_needs_runs_and_describes_the_plugin_as_its_skill_does()
 {
    let manifest = manifest();
    assert_eq!(manifest["name"], "evals");
    assert_eq!(manifest["types"], json!(["evals/eval/v1"]));
    assert_eq!(manifest["needs"], json!(["runs"]));
    let names: Vec<&str> = (manifest["capabilities"].as_array().unwrap().iter())
        .map(|capability| capability["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["about", "open", "new"]);
    assert_eq!(manifest["description"], skill_description());
    for capability in manifest["capabilities"].as_array().unwrap() {
        let cap_name = capability["name"].as_str().unwrap();
        let input = &capability["inputSchema"];
        for (name, property) in input["properties"].as_object().unwrap() {
            let description = property["description"].as_str().unwrap();
            assert!(description.ends_with('.'), "{name}: {description}");
        }
        assert_eq!(
            capability["annotations"]["readOnlyHint"],
            cap_name != "new",
            "{cap_name}"
        );
        if cap_name == "new" {
            assert_eq!(capability["_meta"]["writes"], json!(["evals/eval/v1"]));
        }
    }
}

/// `text` with each run of whitespace made one space, so a phrase matches
/// across the line breaks of wrapped prose.
fn unwrapped(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn the_skill_and_readme_say_a_concluded_eval_that_covers_the_question_is_cited_and_not_retested() {
    let skill = unwrapped(include_str!("../../../../plugins/evals/SKILL.md"));
    let readme = unwrapped(include_str!("../../../../plugins/evals/README.md"));
    for text in [&skill, &readme] {
        for phrase in [
            "a concluded eval with a `supported` or `refuted` verdict",
            "for the same subjects and versions",
            "path and verdict",
            "nothing new",
            "names the earlier one in its `question`",
            "whether the verdict changed",
            "When the earlier verdict is `inconclusive`",
            "follow-up eval",
            "a new, narrower eval that names the earlier one in its `question`",
        ] {
            assert!(text.contains(phrase), "no {phrase:?} in {text}");
        }
    }
    assert!(skill.contains("Never edit the earlier eval."), "{skill}");
    assert!(readme.contains("never edits the earlier eval."), "{readme}");
    assert!(!skill.contains("follow step 6"), "{skill}");
    let lookup = skill.find("look for earlier evals").unwrap();
    let settled = skill.find("for the same subjects and versions").unwrap();
    let write = skill.find("2. Run the remaining steps").unwrap();
    assert!(lookup < settled && settled < write, "{skill}");
}

#[test]
fn the_skill_works_in_a_board_with_no_mounts_and_gives_only_subjects_the_schema_admits() {
    let skill = unwrapped(include_str!("../../../../plugins/evals/SKILL.md"));
    for phrase in [
        "## When the board mounts repositories",
        "lists no `repos` directory mounts no repositories",
        "skip this section",
        "leave `mounts` out",
        "## An eval in a board with no mounts",
    ] {
        assert!(skill.contains(phrase), "no {phrase:?} in {skill}");
    }
    assert!(!skill.contains("such as `crumbkit` or `clap`"), "{skill}");
    let limit = skill
        .find("When the board mounts the repository you are in")
        .unwrap();
    let mount = skill.find("about --mount").unwrap();
    assert!(limit < mount, "{skill}");

    let board = board();
    let step = &skill[skill.find("2. Run the remaining steps").unwrap()..];
    let start = step.find("Each subject is").unwrap();
    let sentence = &step[start..start + step[start..].find(". ").unwrap()];
    let examples: Vec<&str> = sentence.split('`').skip(1).step_by(2).collect();
    assert!(examples.len() >= 2, "{sentence}");
    for (n, example) in examples.iter().enumerate() {
        let concluded =
            json!({"subjects": [example], "status": "concluded", "verdict": "supported"});
        board.write(&format!("evals/{n}.json"), &eval("Q?", &concluded));
    }
    for (path, code) in board.checked("/evals/") {
        assert_eq!(code, None, "{path}");
    }
}

#[test]
fn new_creates_an_eval_with_name_or_auto_slug_or_explicit_path_and_refuses_duplicates() {
    let board = board();
    let (repo, commit) = evals_repository(&[]);
    mount(&board, "repos/board.json", &repo, commit);
    board.write("suites/gix-refs.json", &suite());

    // Explicit name and all optional fields.
    let named = board.call(
        "evals.new",
        &[
            "--question",
            "Can gix resolve a ref faster than git2?",
            "--subjects",
            "GitoxideLabs/gitoxide",
            "--subjects",
            "rust-lang/git2-rs",
            "--name",
            "gix-vs-git2",
            "--status",
            "running",
            "--mounts",
            "/repos/board",
            "--suites",
            "/suites/gix-refs",
            "--informs",
            "Which git library board-tree uses.",
            "--written_by",
            "runs/test-run",
        ],
    );
    assert_eq!(
        named,
        json!({
            "path": "/evals/gix-vs-git2",
            "status": "running",
            "subjects": ["GitoxideLabs/gitoxide", "rust-lang/git2-rs"],
        })
    );

    // Auto-slugified from question (including capping at 48 chars).
    let auto = board.call(
        "evals.new",
        &[
            "--question",
            "Does SQLite WAL mode improve concurrent read throughput on very large boards?",
            "--subjects",
            "crumbkit/board",
        ],
    );
    let auto_path = auto["path"].as_str().unwrap();
    assert_eq!(
        auto_path,
        "/evals/does-sqlite-wal-mode-improve-concurrent-read-thr"
    );
    assert_eq!(auto["status"], "planned");

    // Explicit --path overrides /evals/<slug>.
    let explicit = board.call(
        "evals.new",
        &[
            "--question",
            "Custom location?",
            "--subjects",
            "crumbkit/board",
            "--path",
            "/projects/custom-eval",
        ],
    );
    assert_eq!(explicit["path"], "/projects/custom-eval");

    // Duplicate path is refused without overwriting.
    let dup = board.refusal(
        "evals.new",
        &[
            "--question",
            "Different question?",
            "--subjects",
            "crumbkit/board",
            "--name",
            "gix-vs-git2",
        ],
    );
    assert_eq!(dup["code"], "evals::new::exists", "{dup}");
    let stored: Value = serde_json::from_str(&board.read("evals/gix-vs-git2.json")).unwrap();
    assert_eq!(
        stored["question"],
        "Can gix resolve a ref faster than git2?"
    );

    // Immediately found by `evals.open` and `evals.about`.
    assert_eq!(
        paths(&board, "open", &[]),
        [
            "/evals/does-sqlite-wal-mode-improve-concurrent-read-thr",
            "/evals/gix-vs-git2",
            "/projects/custom-eval",
        ]
    );
    assert_eq!(
        paths(&board, "about", &["--subject", "gitoxide"]),
        ["/evals/gix-vs-git2"]
    );
    assert_eq!(
        paths(&board, "about", &["--mount", "/repos/board"]),
        ["/evals/gix-vs-git2"]
    );

    // `board check` passes with 0 schema/reference errors.
    let checked = board.run(&["check"]);
    assert_eq!(checked.code, 0, "{}", text(&checked.stdout));
}

#[test]
fn new_refuses_bad_paths_both_name_and_path_and_malformed_suites_and_falls_back_on_punctuation_question()
 {
    let board = board();

    // Explicit paths ending in .json, .md, "/" or trailing "/" are refused.
    for bad in ["/evals/foo.json", "/evals/foo.md", "/", "/evals/foo/"] {
        let out = board.run_with(
            &["--json", "call", "evals.new", "--stdin"],
            &json!({
                "question": "Bad path?",
                "subjects": ["crumbkit/board"],
                "path": bad,
            })
            .to_string(),
        );
        assert_eq!(out.code, 1, "{bad}: {}", text(&out.stdout));
        let refused = json(&out);
        assert_eq!(refused["code"], "evals::new::bad_path", "{bad}: {refused}");
    }

    // Passing both --name and --path is refused.
    let both = board.refusal(
        "evals.new",
        &[
            "--question",
            "Both?",
            "--subjects",
            "crumbkit/board",
            "--name",
            "one",
            "--path",
            "/evals/two",
        ],
    );
    assert_eq!(both["code"], "evals::new::both_name_and_path", "{both}");

    // Malformed suites ref is strictly refused without writing a degraded file.
    for bad_ref in ["not-a-ref", "/suites//bad"] {
        let malformed = board.refusal(
            "evals.new",
            &[
                "--question",
                "Malformed suite?",
                "--subjects",
                "crumbkit/board",
                "--name",
                "bad-suite-ref",
                "--suites",
                bad_ref,
            ],
        );
        assert_eq!(
            malformed["code"], "board::plugin::bad_input",
            "{bad_ref}: {malformed}"
        );
        assert_eq!(
            malformed["fields"]["pointer"], "/suites/0",
            "{bad_ref}: {malformed}"
        );
    }
    assert!(
        !board
            .board
            .workdir()
            .join("evals/bad-suite-ref.json")
            .exists(),
        "malformed suites ref must not write a degraded file"
    );

    // Punctuation-only question falls back to /evals/eval.
    let fallback = board.call(
        "evals.new",
        &["--question", "??? !!!", "--subjects", "crumbkit/board"],
    );
    assert_eq!(fallback["path"], "/evals/eval");
    let checked = board.run(&["check"]);
    assert_eq!(checked.code, 0, "{}", text(&checked.stdout));
}
