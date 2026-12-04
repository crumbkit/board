use super::*;
use crate::Code;

#[test]
fn a_process_gate_code_is_class_process_and_a_code_board_gives_when_it_cannot_act_is_no_gate() {
    assert_eq!(
        class("changes::wip::full", "/changes/a"),
        Some(Class::Process)
    );
    assert_eq!(class("board::json::parse", "/changes/a"), None);
    assert_eq!(class("board::put::locked", "/changes/a"), None);
}

#[test]
fn credential_and_boundary_codes_are_class_leak_and_the_board_signature_codes_class_owner() {
    for code in ["board::put::credential", "boundary::check::failed"] {
        assert_eq!(class(code, "/x@0a1b"), Some(Class::Leak), "{code}");
    }
    for code in ["board::settings::unsigned", "autosync::board::unsigned"] {
        assert_eq!(class(code, "/x@sha256:0a1b"), Some(Class::Owner), "{code}");
    }
}

#[test]
fn an_unmet_flow_check_takes_its_class_from_the_check_id_in_the_scope() {
    let scoped = |check: &str| class(FLOW_CHECK, &format!("/changes/a#{check}"));
    assert_eq!(scoped("plan-sections"), Some(Class::Process));
    assert_eq!(scoped("owner-approval@r1"), Some(Class::Owner));
    assert_eq!(scoped("signing-review@abc123"), Some(Class::Signing));
}

#[test]
fn an_unmet_flow_check_whose_scope_names_no_check_id_is_no_gate() {
    assert_eq!(class(FLOW_CHECK, "/changes/a"), None);
    assert_eq!(class(FLOW_CHECK, "/changes/a#"), None);
    assert_eq!(
        class(FLOW_CHECK, "/changes/a#head@0123abcd"),
        Some(Class::Process)
    );
}

#[test]
fn the_registry_lists_the_74_gates_of_the_inventory_the_written_once_guard_and_the_config_guard_each_once()
 {
    assert_eq!(GATES.len(), 76);
    for (at, gate) in GATES.iter().enumerate() {
        assert!(
            !GATES[..at].iter().any(|each| each.name == gate.name),
            "{} is listed twice",
            gate.name
        );
    }
}

#[test]
fn every_board_code_in_the_registry_is_a_code_board_gives() {
    for gate in GATES.iter().filter(|gate| gate.name.starts_with("board::")) {
        assert!(Code::parse(gate.name).is_some(), "{}", gate.name);
    }
}

#[test]
fn only_owner_signing_and_leak_grants_need_the_owner() {
    assert!(!Class::Process.signed());
    assert!(Class::Owner.signed() && Class::Signing.signed() && Class::Leak.signed());
    assert_eq!(
        [Class::Process, Class::Owner, Class::Signing, Class::Leak].map(Class::as_str),
        ["process", "owner", "signing", "leak"]
    );
}

#[test]
fn the_overwrite_and_edited_sync_guards_are_class_owner_and_put_stale_stays_process() {
    for code in ["board::sync::edited", "board::put::written_once"] {
        assert_eq!(
            class(code, "/bypasses/a@0a1b"),
            Some(Class::Owner),
            "{code}"
        );
    }
    assert_eq!(class("board::put::stale", "/x"), Some(Class::Process));
}

#[test]
fn the_removal_and_rewound_sync_guards_whose_bypass_is_a_named_flag_are_class_process() {
    for code in ["board::rm::referenced", "board::sync::rewound"] {
        assert_eq!(
            class(code, "/bypasses/a@0a1b"),
            Some(Class::Process),
            "{code}"
        );
    }
}

#[test]
fn the_merge_gate_takes_the_class_of_the_land_check_its_scope_names_and_names_none_is_no_gate() {
    let merge = |scope: &str| class(MERGE_GATE, scope);
    assert_eq!(merge("/changes/a"), None);
    assert_eq!(merge("/changes/a#owner-approval@r1"), Some(Class::Owner));
    assert_eq!(
        merge("/changes/a#signing-review@abc123"),
        Some(Class::Signing)
    );
    assert_eq!(merge("/changes/a#pull-request"), Some(Class::Process));
}

#[test]
fn a_check_the_registry_does_not_list_is_class_owner_and_a_listed_process_check_stays_process() {
    assert_eq!(
        class(FLOW_CHECK, "/changes/a#a-board-s-own-check@none"),
        Some(Class::Owner)
    );
    assert_eq!(
        class(FLOW_CHECK, "/changes/a#plan-sections"),
        Some(Class::Process)
    );
}

#[test]
fn a_gate_bound_to_a_plan_revision_or_head_needs_a_pin_in_its_scope_and_admits_one_with_it() {
    for (code, scope) in [
        (FLOW_CHECK, "/changes/a#owner-approval"),
        (FLOW_CHECK, "/changes/a#data-signed"),
        (FLOW_CHECK, "/changes/a#review"),
        (FLOW_CHECK, "/changes/a#head"),
        (FLOW_CHECK, "/changes/a#suite-run"),
        (FLOW_CHECK, "/changes/a#signing-review@"),
        (MERGE_GATE, "/changes/a#owner-approval"),
        ("github::merge::head", "/changes/a"),
    ] {
        assert_eq!(
            classify(code, scope),
            Err(Unbypassable::NoPin),
            "{code} {scope}"
        );
        let pinned = format!("{}@0123abcd", scope.trim_end_matches('@'));
        assert!(classify(code, &pinned).is_ok(), "{code} {pinned}");
    }
    assert_eq!(
        classify(FLOW_CHECK, "/changes/a"),
        Err(Unbypassable::NoCheck)
    );
    assert_eq!(
        classify("board::json::parse", "/a"),
        Err(Unbypassable::NotAGate)
    );
}

#[test]
fn a_paths_check_that_keeps_an_owner_check_on_is_class_owner_and_the_plan_paths_check_stays_process()
 {
    for check in [
        "ui-paths",
        "data-paths",
        "gates-declared",
        "gate-paths",
        "not-small",
    ] {
        let pinned = format!("/changes/x#{check}@0123abcd");
        assert_eq!(classify(FLOW_CHECK, &pinned), Ok(Class::Owner), "{check}");
        assert_eq!(classify(MERGE_GATE, &pinned), Ok(Class::Owner), "{check}");
        let bare = format!("/changes/x#{check}");
        assert_eq!(
            classify(FLOW_CHECK, &bare),
            Err(Unbypassable::NoPin),
            "{check}"
        );
    }
    assert_eq!(class(FLOW_CHECK, "/changes/x#paths"), Some(Class::Process));
    assert_eq!(
        class(FLOW_CHECK, "/changes/x#lifecycle-paths"),
        Some(Class::Process)
    );
}

#[test]
fn a_tag_of_an_unmerged_commit_and_a_merge_of_an_unrecorded_head_are_class_signing_and_ci_stays_process()
 {
    assert_eq!(
        classify("github::tag::target_not_merged", "/repos/board@0123abcd"),
        Ok(Class::Signing)
    );
    assert_eq!(
        classify("github::tag::target_not_merged", "/repos/board"),
        Err(Unbypassable::NoPin)
    );
    assert_eq!(
        classify("github::merge::head", "/changes/a@0123abcd"),
        Ok(Class::Signing)
    );
    assert_eq!(
        classify("github::ci::failed", "/changes/a"),
        Ok(Class::Process)
    );
}

#[test]
fn a_send_past_the_github_route_is_class_leak_and_pinned_like_the_boundary_check() {
    assert_eq!(
        classify("github::send::unrouted", "/repos/board@sha256:0a1b"),
        Ok(Class::Leak)
    );
    assert_eq!(
        classify("github::send::unrouted", "/repos/board"),
        Err(Unbypassable::NoPin)
    );
}

#[test]
fn the_guard_s_refusal_of_the_known_boards_file_is_class_owner_and_its_refusal_of_a_change_record_stays_process()
 {
    // The scopes the changes hook names: configRecord's file, the
    // known-boards file at $XDG_CONFIG_HOME/board/config.json or
    // ~/.config/board/config.json, and changeRecord's and mountRecord's.
    for config in [
        "/home/me/.config/board/config.json",
        "~/.config/board/config.json",
        "/home/me/xdg/board/config.json",
    ] {
        assert_eq!(
            classify("changes::guard::config", config),
            Ok(Class::Owner),
            "{config}"
        );
        assert_eq!(pin("changes::guard::config", config), None, "{config}");
    }
    let guard = "changes::guard::board_record";
    assert_eq!(
        classify(guard, "/home/me/board/changes/fix-it.json"),
        Ok(Class::Process)
    );
    assert_eq!(
        classify(guard, "/home/me/board/repos/widgets.json"),
        Ok(Class::Process)
    );
    assert_eq!(
        classify(
            "changes::guard::unknown",
            "/home/me/board/changes/fix-it.json"
        ),
        Ok(Class::Owner)
    );
}

#[test]
fn the_removal_overwrite_and_sync_guards_need_the_blob_or_commit_they_judged_and_admit_one_with_it()
{
    for code in [
        "board::rm::referenced",
        "board::put::written_once",
        "board::sync::edited",
        "board::sync::rewound",
    ] {
        assert_eq!(
            classify(code, "/bypasses/a"),
            Err(Unbypassable::NoPin),
            "{code}"
        );
        assert!(classify(code, "/bypasses/a@0123abcd").is_ok(), "{code}");
        assert_eq!(
            pin(code, "/bypasses/a@0123abcd"),
            Some("0123abcd"),
            "{code}"
        );
    }
}

#[test]
fn a_flow_check_s_own_refusal_code_takes_the_class_of_the_check_its_scope_names() {
    for code in [
        "changes::ux::not_agreed",
        "changes::ux::no_version",
        "changes::ux::not_conformed",
        "changes::ux::no_neighbours",
        "changes::data::not_signed",
        "changes::paths::outside_plan",
    ] {
        assert!(CHECK_CODES.contains(&code), "{code}");
        assert_eq!(
            classify(code, "/changes/a"),
            Err(Unbypassable::NoCheck),
            "{code}"
        );
        assert_eq!(
            classify(code, "/changes/a#mockups"),
            Err(Unbypassable::NoPin),
            "{code}"
        );
        for check in [
            "mockups@r1",
            "data-signed@r1",
            "ui-paths@r1",
            "a-board-s-own-check@none",
        ] {
            let scope = format!("/changes/a#{check}");
            assert_eq!(classify(code, &scope), Ok(Class::Owner), "{code} {scope}");
        }
        assert_eq!(
            classify(code, "/changes/a#paths"),
            Ok(Class::Process),
            "{code}"
        );
    }
    assert_eq!(
        pin(
            "changes::ux::not_agreed",
            "/changes/a#mockups@/changes/a/plans/r1"
        ),
        Some("/changes/a/plans/r1")
    );
    assert_eq!(
        classify("changes::ux::not_a_check_code", "/changes/a#mockups@r1"),
        Err(Unbypassable::NotAGate)
    );
}

#[test]
fn every_leak_gate_and_the_signature_gates_need_a_pin_and_admit_one_with_it() {
    for code in [
        "github::boundary::refused",
        "boundary::check::failed",
        "board::put::credential",
        "board::put::unscanned",
        "autosync::scan::found",
        "autosync::scan::scanner_missing",
        "autosync::origin::not_allowed",
        "github::send::unrouted",
        "board::settings::unsigned",
        "autosync::board::unsigned",
    ] {
        assert_eq!(
            classify(code, "/notes/today"),
            Err(Unbypassable::NoPin),
            "{code}"
        );
        assert!(classify(code, "/notes/today@0a1b").is_ok(), "{code}");
    }
}

#[test]
fn the_owner_design_and_loosening_checks_and_an_unlisted_check_need_a_pin() {
    for check in [
        "mockups",
        "mockup-versions",
        "design-conformance",
        "loosening-decision",
        "a-board-s-own-check",
    ] {
        let bare = format!("/changes/a#{check}");
        assert_eq!(
            classify(FLOW_CHECK, &bare),
            Err(Unbypassable::NoPin),
            "{check}"
        );
        let none = format!("/changes/a#{check}@none");
        assert_eq!(classify(FLOW_CHECK, &none), Ok(Class::Owner), "{check}");
    }
}

#[test]
fn a_pin_may_hold_a_slash_and_is_read_whole() {
    let revision = "/changes/x#owner-approval@/changes/x/plans/r1";
    assert_eq!(classify(FLOW_CHECK, revision), Ok(Class::Owner));
    assert_eq!(pin(FLOW_CHECK, revision), Some("/changes/x/plans/r1"));
    let run = "/changes/x#suite-run@/suites/s/runs/r";
    assert_eq!(classify(FLOW_CHECK, run), Ok(Class::Process));
    assert_eq!(pin(FLOW_CHECK, run), Some("/suites/s/runs/r"));
    let finding = "/notes/today@0a1b:notes/today.json:generic-api-key:3";
    assert_eq!(classify("board::put::credential", finding), Ok(Class::Leak));
    assert_eq!(
        pin("board::put::credential", finding),
        Some("0a1b:notes/today.json:generic-api-key:3")
    );
    assert_eq!(pin("changes::wip::full", "/changes/a@b"), None);
    assert_eq!(
        class("changes::wip::full", "/notes/a@b"),
        Some(Class::Process)
    );
}
