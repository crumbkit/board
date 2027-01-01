//! The `ask` plugin's skill, plugins/ask/skills/ask/SKILL.md: what its text
//! keeps, and its two shell commands run against the real `board` and a
//! stand-in.
#![cfg(test)]
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]

use std::path::Path;
use std::process::Command;

use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

const SKILL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../plugins/ask/skills/ask/SKILL.md"
);

/// The skill's text with every run of whitespace made one space, so a
/// phrase matches however the text wraps.
fn text() -> String {
    let text = std::fs::read_to_string(SKILL).unwrap();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where `phrase` starts in `text`, which must hold it.
fn at(text: &str, phrase: &str) -> usize {
    text.find(phrase)
        .unwrap_or_else(|| panic!("the ask skill no longer says: {phrase}"))
}

/// The skill's `bash` code block that holds `marker`.
fn block(marker: &str) -> String {
    let text = std::fs::read_to_string(SKILL).unwrap();
    (text.split("```bash\n").skip(1))
        .map(|rest| rest.split("```").next().unwrap())
        .find(|code| code.contains(marker))
        .unwrap_or_else(|| panic!("the ask skill has no bash block with {marker}"))
        .to_owned()
}

/// `PATH` with `directory` first.
fn path_with(directory: &Path) -> String {
    format!(
        "{}:{}",
        directory.display(),
        std::env::var("PATH").unwrap_or_default()
    )
}

#[test]
fn the_shipped_ask_skill_names_no_person_private_board_home_script_or_harness_tool() {
    let text = text();
    let lower = text.to_lowercase();
    for barred in [
        "--personal",
        "personal board",
        "board-root",
        "pin-answered-boards",
        "scripts/",
        "understanding-check",
        "ask-one-question-at-a-time",
        "askuserquestion",
        "sendmessage",
        "listagents",
        "list_sessions",
    ] {
        assert!(!lower.contains(barred), "the ask skill names {barred}");
    }
    let all = text.matches("--person ").count();
    assert_eq!(text.matches("--person '<the owner>'").count(), all.max(1));
}

#[test]
fn the_batch_sits_before_ask_with_its_title_three_options_a_cap_of_10_and_five_barred_topics() {
    let text = text();
    let (batch, ask) = (at(&text, "## Batch"), at(&text, "## 4. Ask"));
    let timed = at(&text, "## Timed questions");
    assert!(at(&text, "## 3. Status update") < timed && timed < batch);
    for phrase in [
        "\"Accept the recommendation on these N questions that block nothing?\"",
        "\"Accept all (Recommended)\", \"Accept all but some: type their numbers\" and \"Ask each one by one\"",
        "The batch holds at most 10 lines.",
        "security: sign-in, permissions, signing or secrets;",
        "stored data: a data sign-off, or a plan that stores data;",
        "spending money;",
        "publishing: a release, a public page,",
        "UI sign-off: a mockup.",
        "When you are unsure whether a question concerns one of these topics, leave it out.",
        "A change that waits at an owner step counts as critical and never enters.",
        "A timed question is critical too, so it never enters the batch.",
    ] {
        let inside = (batch..ask).contains(&at(&text, phrase));
        assert!(inside, "{phrase} is outside the batch");
    }
}

/// A board that enables plans, holding open questions that each fail one
/// test of the batch filter, and one that passes them all.
fn questions() -> Scenario {
    let board = Scenario::board();
    board
        .write(
            ".board/board.json",
            Item::File(r#"{"$type": "board/config/v1", "plugins": ["plans"]}"#),
        )
        .identified();
    let options = json!([{"id": "a", "text": "Yes"}, {"id": "b", "text": "No"}]);
    let question = |name: &str, fields: Value| {
        let mut record = json!({
            "$type": "plans/question/v1",
            "question": format!("Shall we {name}?"),
            "by": {"session": "local_0a1b"},
            "asked": "2026-10-01T09:00:00Z",
            "status": "open",
            "options": options,
        });
        record
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        board.write(
            &format!("questions/{name}.json"),
            Item::File(&record.to_string()),
        );
    };
    question("keep", json!({"recommendation": "a"}));
    // A timed question is critical with no blocked work, so it stays out.
    question("timed", json!({"recommendation": "a"}));
    let timed = r#"{"$type": "plans/needed-by/v1", "question": "/questions/timed", "needed_by": "2027-01-01T00:00:00Z"}"#;
    board.write("needed-by/timed.json", Item::File(timed));
    question("unrecommended", json!({}));
    question("elsewhere", json!({"recommendation": "c"}));
    question(
        "blocking",
        json!({"recommendation": "a", "blocks": "/tasks/release", "blocked_work": "The release."}),
    );
    board
}

#[test]
fn the_batch_filter_keeps_only_questions_that_block_nothing_and_carry_a_recommendation() {
    let board = questions();
    let home = Scenario::new();
    let bin = Path::new(env!("CARGO_BIN_EXE_board")).parent().unwrap();
    let command = block("jq -c").replace("<board>", &board.path());
    let output = Command::new("bash")
        .args(["-c", &command])
        .env("PATH", path_with(bin))
        .env("HOME", home.workdir())
        .env("XDG_CONFIG_HOME", home.workdir().join(".config"))
        .env("XDG_CACHE_HOME", home.workdir().join(".cache"))
        .env("XDG_STATE_HOME", home.workdir().join(".state"))
        .env("BOARD_PLUGINS_DIR", "")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("the batch filter needs bash and jq");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let kept: Vec<Value> = (String::from_utf8(output.stdout).unwrap().lines())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?} {stderr}");
    assert_eq!(kept[0]["path"], "/questions/keep");
    assert_eq!(kept[0]["question"], "Shall we keep?");
    assert_eq!(kept[0]["recommendation"], "a");
    assert_eq!(kept[0]["options"][1]["id"], "b");
}

#[test]
fn gather_lists_and_reads_before_the_first_sync_and_the_sync_command_lists_open_questions_after_each_boards_sync()
 {
    let text = text();
    let gather = at(&text, "## 1. Gather");
    let listed = at(&text, "list its open questions from the local copy:");
    let read = at(&text, "and read what you need to explain them");
    let synced = at(&text, "Then run the Sync step on every board.");
    assert!(gather < listed && listed < read && read < synced);
    assert!(at(&text, "None of this needs a fetch.") < synced);
    let command = block("sync 2>&1");
    let sync = at(&command, "sync 2>&1");
    assert!(sync < at(&command, "call plans.open"), "{command}");
    at(
        &text,
        "Right after a board's sync ends or fails, the command lists that board's open questions again",
    );
}

#[test]
fn sync_runs_after_each_block_and_before_the_waiting_line() {
    let text = text();
    at(
        &text,
        "after each block it asks (the batch counts as a block), and once more before the waiting line.",
    );
    let recorded = at(
        &text,
        "After the block's answers are recorded, run the Sync step",
    );
    assert!(at(&text, "## 5. Record and act") < recorded);
    let last = at(
        &text,
        "Run the Sync step once more, then end with the waiting line.",
    );
    assert!(recorded < last && last < at(&text, "call plans.waiting"));
}

/// A stand-in `board`: the board `slow` finishes its sync only after the
/// board `quick` has synced, or after five seconds, and then times out.
const STAND_IN: &str = r#"#!/bin/sh
case "$3" in
sync)
  if [ "$2" = slow ]; then
    i=0
    while [ ! -e "$MARKS/quick" ] && [ $i -lt 50 ]; do sleep 0.1; i=$((i+1)); done
    [ -e "$MARKS/quick" ] && echo "slow saw quick sync"
    echo "error: the sync stopped after 60 seconds" >&2
    echo "  code: board::sync::timeout" >&2
    exit 1
  fi
  touch "$MARKS/quick"; echo "quick synced" ;;
--json) echo "{\"open\": \"$2\"}" ;;
esac
"#;

#[test]
fn the_sync_command_reports_a_hung_board_while_the_others_sync() {
    let stand_in = Scenario::new();
    stand_in.write("bin/board", Item::Executable(STAND_IN));
    stand_in.write("marks/.keep", Item::File(""));
    stand_in.write("tmp/.keep", Item::File(""));
    let command = block("sync 2>&1").replace("for b in <board> <board>", "for b in slow quick");
    let output = Command::new("bash")
        .args(["-c", &command])
        .env("PATH", path_with(&stand_in.workdir().join("bin")))
        .env("MARKS", stand_in.workdir().join("marks"))
        .env("TMPDIR", stand_in.workdir().join("tmp"))
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "== slow (exit 1)\nslow saw quick sync\nerror: the sync stopped after 60 seconds\n  \
         code: board::sync::timeout\n-- open questions\n{\"open\": \"slow\"}\n\
         == quick (exit 0)\nquick synced\n-- open questions\n{\"open\": \"quick\"}\n"
    );
    let left = std::fs::read_dir(stand_in.workdir().join("tmp")).unwrap();
    assert_eq!(left.count(), 1, "the command left its folder behind");
}

#[test]
fn a_failed_sync_still_asks_names_the_board_by_its_folder_and_a_first_timeout_stops_that_boards_syncs_until_the_last()
 {
    let text = text();
    at(&text, "When a board's sync fails, still ask.");
    at(
        &text,
        "Name the board by its folder's name, even when you read only one board",
    );
    at(
        &text,
        "fails with the code `board::sync::timeout`. Pass no other time limit.",
    );
    at(
        &text,
        "After a board's first timeout in a run, sync that board no more until the sync before the waiting line, which tries it once more.",
    );
    at(
        &text,
        "fails with `board::sync::no_remote` has nowhere to sync, so skip it for the rest of the run",
    );
    at(
        &text,
        "A board that failed for another reason is synced again after the next block.",
    );
}

#[test]
fn ask_yours_lists_with_by_syncs_with_the_same_by_and_runs_the_batch() {
    let text = text();
    let yours = at(&text, "## Your own questions: `/ask yours`");
    let sync = at(&text, "## Sync");
    for phrase in [
        "`board -C <board> --json call plans.open --by <your local_ id>`",
        "It adds the same `--by` to the `plans.open` in the sync command.",
        "It asks its timed questions first, as the Timed questions step says.",
        "It runs the Batch step on the questions that step lists, before it asks any other block.",
        "It owns every answer, so it sends no relays",
    ] {
        let found = at(&text, phrase);
        assert!(
            yours < found && found < sync,
            "{phrase} is outside /ask yours"
        );
    }
    assert!(
        at(&text, "## Batch")
            < at(
                &text,
                "with `/ask yours` add the same `--by` as step 3 of Gather."
            )
    );
}

#[test]
fn a_round_asks_every_gathered_question() {
    let text = text();
    at(
        &text,
        "Every question left out of the batch is asked in step 4.",
    );
    at(&text, "Ask each of them even when it blocks nothing.");
    at(
        &text,
        "until you have asked every question you gathered or the owner stops answering.",
    );
}
