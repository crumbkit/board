use super::*;

fn hint(code: Code) -> String {
    code.hint(&Fields::default())
}

#[test]
fn the_rewound_hint_says_the_clones_commits_are_pushed_again_and_a_deliberate_rewrite_needs_a_fresh_clone()
 {
    let text = hint(Code::SyncRewound);
    assert!(text.contains("pushed again"), "{text}");
    assert!(text.contains("removed"), "{text}");
    assert!(text.contains("clone the board again"), "{text}");
}

#[test]
fn the_rewound_hint_keeps_the_old_clone_until_its_unpushed_commits_are_checked() {
    let text = hint(Code::SyncRewound);
    assert!(text.contains("keep the old clone"), "{text}");
    assert!(text.contains("git log <remote>/<branch>..HEAD"), "{text}");
    assert!(text.contains("Before fetching in it"), "{text}");
    assert!(
        text.contains("after a fetch the same command also lists the commits the rewrite dropped"),
        "{text}"
    );
}

#[test]
fn the_merging_hint_names_the_commands_of_every_operation_it_refuses_for() {
    let text = hint(Code::SyncMerging);
    for operation in ["merge", "rebase", "cherry-pick", "revert"] {
        for end in ["--continue", "--abort"] {
            let command = format!("git {operation} {end}");
            assert!(text.contains(&command), "{command}: {text}");
        }
    }
}

#[test]
fn the_merging_hint_gives_the_code_a_note_write_and_a_task_write_fails_with() {
    let text = hint(Code::SyncMerging);
    assert!(text.contains("`notes::board::refused`"), "{text}");
    assert!(text.contains("`tasks::board::refused`"), "{text}");
    assert!(text.contains("`board::put::locked`"), "{text}");
}

#[test]
fn the_commit_hint_says_a_log_through_a_mount_lists_commits_get_at_on_the_board_cannot_read() {
    let text = hint(Code::CommitNotFound);
    assert!(
        text.contains("through a mount lists the mounted repository's commits"),
        "{text}"
    );
    assert!(
        text.contains("`get --at` on this board cannot read"),
        "{text}"
    );
    assert!(
        text.contains("board log of the directory that holds the mount record lists the board commits that moved its pin, which --at takes"),
        "{text}"
    );
    assert!(!text.contains("lists the board's commits"), "{text}");
}

#[test]
fn the_locked_hint_says_board_clears_a_lock_a_killed_board_left_and_a_person_clears_the_rest() {
    let text = hint(Code::PutLocked);
    assert!(text.contains("a killed Board"), "{text}");
    assert!(text.contains("the next put or sync removes"), "{text}");
    assert!(text.contains("any other lock file"), "{text}");
}

#[test]
fn the_no_branch_hint_names_the_way_out_of_each_case() {
    let text = hint(Code::SyncNoBranch);
    assert!(text.contains("without `--no-push`"), "{text}");
    assert!(text.contains("board plugin enable tasks"), "{text}");
    assert!(text.contains("git push <remote> HEAD:<branch>"), "{text}");
    assert!(!text.contains("ssh-add"), "{text}");
}

#[test]
fn the_personal_elsewhere_hint_says_the_named_board_stays_and_how_to_move_it_by_hand() {
    let text = hint(Code::ConfigPersonalElsewhere);
    assert!(text.contains("edit `personal`"), "{text}");
    assert!(text.contains("by hand"), "{text}");
    assert!(!text.contains("`board "), "{text}");
}

#[test]
fn the_unreadable_reference_hint_says_to_check_again_then_repair_the_mount_and_never_to_delete() {
    assert_eq!(
        hint(Code::RefUnreadable),
        "the record is not known to be broken; run `board check <path>` again, and if it \
         still fails, run `board check` on the mount the message names, whose hint says how \
         to repair it, such as `board mount update <mount>`; do not delete the record"
    );
    let fields = Fields::at(&"/vendor".parse().unwrap());
    assert_eq!(
        Code::RefUnreadable.hint(&fields),
        "the record is not known to be broken; Board could not read /vendor, which it \
         references; run `board check /vendor`, whose hint says how to make it readable, then \
         check the record again; do not delete the record"
    );
}

/// The codes Board gives a plugin's starlark code, its commands and their
/// warnings (docs/plugins/starlark.md).
const STARLARK: [&str; 20] = [
    "board::plugin::code_invalid",
    "board::plugin::code_missing",
    "board::plugin::code_exists",
    "board::plugin::run_memory",
    "board::plugin::run_deadline",
    "board::plugin::run_failed",
    "board::plugin::run_output",
    "board::plugin::run_host_data",
    "board::plugin::run_writes",
    "board::plugin::run_depth",
    "board::plugin::run_customised",
    "board::plugin::protected",
    "board::plugin::undeclared_write",
    "board::plugin::printed",
    "board::plugin::customised",
    "board::plugin::undeclared_program",
    "board::plugin::program_input",
    "board::plugin::program_failed",
    "board::plugin::program_timeout",
    "board::plugin::needs_missing",
];

#[test]
fn each_starlark_code_reads_back_from_its_spelling_and_its_hint_names_the_plugin_step_or_cause() {
    for spelling in STARLARK {
        let code = Code::parse(spelling).unwrap_or_else(|| panic!("{spelling} is no code"));
        let text = hint(code);
        assert!(
            ["board plugin", "starlark", "/plugins/<name>/"]
                .iter()
                .any(|named| text.contains(named)),
            "{spelling}: {text}"
        );
    }
    assert_eq!(Code::parse("board::plugin::code"), None);
}

#[test]
fn a_starlark_hint_given_the_plugin_names_a_command_that_parses_and_the_generic_hint_names_no_placeholder_command()
 {
    let fields = Fields {
        plugin: Some("count".parse().unwrap()),
        ..Fields::default()
    };
    for (spelling, command) in [
        (
            "board::plugin::code_invalid",
            "`board plugin check --name count`",
        ),
        (
            "board::plugin::run_failed",
            "`board plugin check --name count`",
        ),
        (
            "board::plugin::code_exists",
            "`board get /plugins/count/plugin`",
        ),
        (
            "board::plugin::undeclared_write",
            "`board get /plugins/count/plugin`",
        ),
    ] {
        let text = Code::parse(spelling).unwrap().hint(&fields);
        assert!(text.contains(command), "{spelling}: {text}");
    }
    for spelling in STARLARK {
        let text = hint(Code::parse(spelling).unwrap());
        let commands = text.split('`').skip(1).step_by(2);
        let placeholders: Vec<&str> = commands.filter(|quoted| quoted.contains('<')).collect();
        assert!(placeholders.is_empty(), "{spelling}: {text}");
    }
}

#[test]
fn the_invalid_config_hint_offers_a_min_board_object_with_the_keys_it_may_hold_and_no_other() {
    let text = hint(Code::ConfigInvalid);
    for offered in ["`version`", "`board_id`", r#"{"version": "0.4.0"}"#] {
        assert!(text.contains(offered), "{offered}: {text}");
    }
    for gone in ["`ids`", "`built`", "timestamp"] {
        assert!(!text.contains(gone), "{gone}: {text}");
    }
}

#[test]
fn a_refusal_that_lists_several_faults_says_to_change_each_and_a_task_gives_the_listing_command() {
    let fault = |pointer: &str| crate::SchemaFault {
        pointer: pointer.to_owned(),
        fix: "give a string".to_owned(),
    };
    let one = Fields {
        pointer: Some("/due".to_owned()),
        faults: vec![fault("/due")],
        ..Fields::default()
    };
    assert_eq!(
        Code::RecordInvalid.hint(&one),
        "change the value at `/due` so the record satisfies its schema in `.board/types/`"
    );
    let several = Fields {
        faults: vec![fault("/due"), fault("/title")],
        ..one
    };
    assert_eq!(
        Code::RecordInvalid.hint(&several),
        "change each value the message lists so the record satisfies its schema in `.board/types/`"
    );
    // The owner's text 2, word for word.
    assert_eq!(
        several_faults(Some("`board get /n/a | board put /n/a --strict --json`")),
        "change the record to satisfy its schema in `.board/types/`; to list up to 8 of its faults, run `board get /n/a | board put /n/a --strict --json`, which saves nothing while a fault remains"
    );
    assert_eq!(
        several_faults(None),
        "change the record to satisfy its schema in `.board/types/`; to list up to 8 of its faults, pass what `board get` prints for the record to `board put` at the same path with `--strict --json`, which saves nothing while a fault remains"
    );
}
