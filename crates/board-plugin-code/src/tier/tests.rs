use super::*;

fn reach(tier: Tier) -> Reach {
    Reach {
        name: "schedules".to_owned(),
        tier,
        writes: vec!["schedules/schedule/v1".to_owned()],
    }
}

#[test]
fn no_tier_reaches_board_settings_effects_or_orders_and_a_path_beside_them_is_admitted() {
    for path in [
        "/effects/answered/a",
        "/orders/deadband",
        "/EFFECTS/a",
        "/Orders",
        "/repos/notes/.board/board",
        "/.Board/types/a",
        "/schedules/../effects/a",
        "/schedules/./a",
    ] {
        assert!(protected(path), "{path}");
        for tier in [Tier::Owner, Tier::Lower] {
            let refused = reach(tier).read(path).unwrap_err();
            assert_eq!(refused.code(), "plugin-code::tier::path", "{path}");
        }
    }
    for path in ["/schedules/a", "/notes/effects/a", "/repos/orders/a", "/board/a"] {
        assert!(!protected(path), "{path}");
        assert_eq!(reach(Tier::Lower).read(path), Ok(()), "{path}");
    }
}

#[test]
fn the_lower_tier_refuses_an_undeclared_type_and_admits_a_declared_one_or_its_own_folder() {
    let lower = reach(Tier::Lower);
    let refused = lower.write("/tasks/a", "tasks/task/v3").unwrap_err();
    assert_eq!(refused.code(), "plugin-code::tier::type");
    assert!(refused.to_string().contains("schedules/schedule/v1"), "{refused}");
    assert_eq!(lower.write("/schedules/a", "schedules/schedule/v1"), Ok(()));
    assert_eq!(lower.write("/plugins/schedules/code", "plugin-code/code/v1"), Ok(()));
    assert_eq!(lower.write("/plugins/schedules/code/notes", "x/y/v1"), Ok(()));
    let beside = lower.write("/plugins/schedules/codex", "x/y/v1").unwrap_err();
    assert_eq!(beside.code(), "plugin-code::tier::type");
}

#[test]
fn the_owner_tier_writes_any_type_outside_the_protected_paths() {
    let owner = reach(Tier::Owner);
    assert_eq!(owner.write("/tasks/a", "tasks/task/v3"), Ok(()));
    let refused = owner.write("/effects/a", "tasks/task/v3").unwrap_err();
    assert_eq!(refused.code(), "plugin-code::tier::path");
}

#[test]
fn the_lower_tier_refuses_a_call_that_may_write_and_admits_a_read_only_one() {
    let refused = reach(Tier::Lower).call("tasks.add", false).unwrap_err();
    assert_eq!(refused.code(), "plugin-code::tier::write_call");
    assert_eq!(reach(Tier::Lower).call("tasks.available", true), Ok(()));
    assert_eq!(reach(Tier::Owner).call("tasks.add", false), Ok(()));
}
