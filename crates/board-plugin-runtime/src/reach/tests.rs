use super::*;

fn reach() -> Reach {
    Reach {
        name: "schedules".to_owned(),
        writes: vec!["schedules/schedule/v1".to_owned()],
        mounts: vec!["/repos/team".to_owned()],
        customises: None,
    }
}

#[test]
fn plugin_code_never_reaches_board_settings_effects_or_orders_and_a_path_beside_them_is_admitted() {
    for path in [
        "/effects/answered/a",
        "/orders/deadband",
        "/EFFECTS/a",
        "/Orders",
        "/repos/notes/.board/board",
        "/.Board/types/a",
        "/schedules/../effects/a",
        "/schedules/./a",
        "/repos/team/effects/pending/a",
        "/Repos/Team/ORDERS/deadband",
    ] {
        assert!(protected(path, &reach().mounts), "{path}");
        let refused = reach().read(path).unwrap_err();
        assert_eq!(
            refused.code().as_str(),
            "board::plugin::protected",
            "{path}"
        );
    }
    for path in [
        "/schedules/a",
        "/notes/effects/a",
        "/repos/orders/a",
        "/board/a",
        "/repos/team/notes/effects/a",
        "/repos/teams/effects/a",
        "/repos/team",
    ] {
        assert!(!protected(path, &reach().mounts), "{path}");
        assert_eq!(reach().read(path), Ok(()), "{path}");
    }
}

#[test]
fn an_undeclared_type_is_refused_and_a_declared_one_or_the_plugins_own_folder_is_admitted() {
    let reach = reach();
    let refused = reach.write("/tasks/a", "tasks/task/v3").unwrap_err();
    assert_eq!(refused.code().as_str(), "board::plugin::undeclared_write");
    assert_eq!(reach.write("/schedules/a", "schedules/schedule/v1"), Ok(()));
    assert!(
        refused.to_string().contains("schedules/schedule/v1"),
        "{refused}"
    );
    assert_eq!(reach.write("/plugins/schedules/data", "x/y/v1"), Ok(()));
    assert_eq!(reach.write("/plugins/schedules/data/a", "x/y/v1"), Ok(()));
    let beside = reach
        .write("/plugins/schedules/plugin", "x/y/v1")
        .unwrap_err();
    assert_eq!(beside.code().as_str(), "board::plugin::undeclared_write");
    let protected = reach
        .write("/effects/a", "schedules/schedule/v1")
        .unwrap_err();
    assert_eq!(protected.code().as_str(), "board::plugin::protected");
}

/// Each reach error's code is the spelling plugins and users have always
/// seen; a variant mapped to another `Code` fails here.
#[test]
fn each_reach_error_keeps_its_code_spelling() {
    let text = || "x".to_owned();
    let cases = [
        (
            ReachError::Path { path: text() },
            "board::plugin::protected",
        ),
        (
            ReachError::Type {
                name: text(),
                path: text(),
                record_type: text(),
                declared: text(),
            },
            "board::plugin::undeclared_write",
        ),
        (
            ReachError::CopyType {
                name: text(),
                customised: text(),
                path: text(),
                record_type: text(),
                declared: text(),
            },
            "board::plugin::undeclared_write",
        ),
        (
            ReachError::Untyped {
                name: text(),
                path: text(),
                customised: None,
            },
            "board::plugin::undeclared_write",
        ),
    ];
    for (error, spelling) in cases {
        assert_eq!(error.code().as_str(), spelling, "{error}");
    }
}
