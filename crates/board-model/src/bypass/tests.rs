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
        assert_eq!(class(code, "/x"), Some(Class::Leak), "{code}");
    }
    for code in ["board::settings::unsigned", "autosync::board::unsigned"] {
        assert_eq!(class(code, "/x"), Some(Class::Owner), "{code}");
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
fn the_registry_lists_the_74_gates_of_the_inventory_and_the_written_once_guard_each_once() {
    assert_eq!(GATES.len(), 75);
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
fn the_sync_guards_and_the_removal_of_a_referenced_record_are_class_owner_and_put_stale_stays_process()
 {
    for code in [
        "board::rm::referenced",
        "board::sync::edited",
        "board::sync::rewound",
        "board::put::written_once",
    ] {
        assert_eq!(class(code, "/bypasses/a"), Some(Class::Owner), "{code}");
    }
    assert_eq!(class("board::put::stale", "/x"), Some(Class::Process));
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
        class(FLOW_CHECK, "/changes/a#a-board-s-own-check"),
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
