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
    assert_eq!(scoped("owner-approval"), Some(Class::Owner));
    assert_eq!(scoped("signing-review"), Some(Class::Signing));
    assert_eq!(scoped("a-board-s-own-check"), Some(Class::Process));
}

#[test]
fn an_unmet_flow_check_whose_scope_names_no_check_id_is_no_gate() {
    assert_eq!(class(FLOW_CHECK, "/changes/a"), None);
    assert_eq!(class(FLOW_CHECK, "/changes/a#"), None);
    assert_eq!(class(FLOW_CHECK, "/changes/a#head"), Some(Class::Process));
}

#[test]
fn the_registry_lists_the_74_gates_of_the_inventory_each_once() {
    assert_eq!(GATES.len(), 74);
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
