//! `prompts.list` through the binary: order by title, the cap of 100,
//! degraded prompts, and the files it leaves out.

use super::*;

/// Each listed prompt's title.
fn titles(output: &Value) -> Vec<String> {
    (output["prompts"].as_array().unwrap().iter())
        .map(|prompt| prompt["title"].as_str().unwrap().to_owned())
        .collect()
}

fn list(fixture: &Fixture) -> Value {
    let (passed, output) = call(fixture, "list", &[], "");
    assert!(passed, "{output}");
    output
}

#[test]
fn list_shows_each_prompt_as_written_by_title_and_answers_the_same_from_a_cold_index() {
    let board = board();
    board
        .write(
            "prompts/b.md",
            &prompt("B", "{pr}", &json!({"inputs": {"pr": "The number."}})),
        )
        .write(
            "projects/x/prompts/a.md",
            &prompt("A", "", &json!({"runs_in": {"directory": "~/Code"}})),
        )
        .write("prompts/c.md", &prompt("C", "", &json!({})));
    let output = list(&board);
    assert_eq!(titles(&output), ["A", "B", "C"]);
    assert_eq!(
        output["prompts"][1],
        json!({
            "path": "/prompts/b.md",
            "title": "B",
            "purpose": "A clean-context review of one pull request.",
            "runs_in": {"remote": "example-org/widgets"},
            "inputs": {"pr": "The number."},
        })
    );
    assert_eq!(
        (&output["total"], &output["degraded"]),
        (&json!(3), &json!(0))
    );
    assert_eq!(board.answer("prompts.list", &[], true), output);
}

#[test]
fn a_prompt_record_under_prompts_that_is_not_valid_is_counted_as_degraded_and_a_broken_link_is_not()
{
    let board = board();
    let none = json!({});
    board
        .write("prompts/good.md", &prompt("Good", "", &none))
        .write(
            "prompts/linked.md",
            &prompt("Linked", "[plan](/plan.md)", &none),
        )
        .write(
            "prompts/invalid.md",
            &prompt("Invalid", "", &json!({"purpose": null})),
        )
        .write("notes/elsewhere.md", &prompt("Elsewhere", "", &none));
    let output = list(&board);
    assert_eq!(titles(&output), ["Good", "Linked"]);
    assert_eq!(output["degraded"], 1);
}

#[test]
fn a_file_under_prompts_that_names_an_unknown_type_is_counted() {
    let board = board();
    board
        .write("prompts/good.md", &prompt("Good", "", &json!({})))
        .write(
            "prompts/misspelt.md",
            &prompt("Misspelt", "", &json!({"$type": "prompts/promt/v1"})),
        )
        .write(
            "prompts/later.md",
            &prompt("Later", "", &json!({"$type": "prompts/prompt/v2"})),
        );
    let output = list(&board);
    assert_eq!(titles(&output), ["Good"]);
    assert_eq!(output["degraded"], 2);
}

#[test]
fn a_markdown_file_under_prompts_that_is_no_prompt_record_is_not_counted() {
    let board = board();
    board
        .write("prompts/good.md", &prompt("Good", "", &json!({})))
        .write("prompts/untyped.md", "# A note\n")
        .write("prompts/linking.md", "# A note\n\n[gone](/gone.md)\n")
        .write(
            "evals/x/evidence/prompts/scorer.md",
            "# A scorer's prompt, kept as evidence\n",
        );
    let output = list(&board);
    assert_eq!(titles(&output), ["Good"]);
    assert_eq!(output["degraded"], 0);
}

#[test]
fn a_mounts_prompts_are_not_listed_or_counted_and_the_boards_own_are() {
    let board = board();
    let files = [
        ("prompts/a.md", prompt("Mounted", "", &json!({}))),
        (
            "prompts/invalid.md",
            prompt("Invalid", "", &json!({"purpose": null})),
        ),
    ];
    mounted(&board, "notes", &files);
    board.write("prompts/own.md", &prompt("Own", "", &json!({})));
    let output = list(&board);
    assert_eq!(titles(&output), ["Own"]);
    assert_eq!(
        (&output["total"], &output["degraded"]),
        (&json!(1), &json!(0))
    );
}

#[test]
fn list_shows_at_most_100_prompts_and_counts_them_all() {
    let board = board();
    for number in 0..101 {
        let title = format!("P{number:03}");
        board.write(
            &format!("prompts/p{number:03}.md"),
            &prompt(&title, "", &json!({})),
        );
    }
    let output = list(&board);
    assert_eq!(
        (
            output["prompts"].as_array().unwrap().len(),
            &output["total"],
            &output["prompts"][99]["title"]
        ),
        (100, &json!(101), &json!("P099"))
    );
}

#[test]
fn list_takes_no_flag_and_refuses_the_old_repo_flag() {
    let board = board();
    board.write("prompts/own.md", &prompt("Own", "", &json!({})));
    assert!(call(&board, "list", &[], "").0);
    let (passed, refused) = call(&board, "list", &["--repo", "/"], "");
    assert!(!passed);
    assert_eq!(refused["code"], "board::cli::usage", "{refused}");
}
