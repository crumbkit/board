//! A file of a mounted board whose path is too long from the root says why
//! and names the mount it is in, as a cold check and a warm one; a
//! malformed path of the root board names no mount.

use board_model::{Code, Fields};
use board_scenario::{Item, Scenario};
use board_tree::Status;

use super::mount_text;
use crate::tests::{board, open};
use crate::{Checked, Detail};

#[test]
fn a_too_long_path_in_a_mounted_board_names_the_mount_and_a_root_one_names_none() {
    let segment = "a".repeat(200);
    let long = format!("{}/{}.md", [segment.as_str(); 20].join("/"), "b".repeat(67));
    let library = Scenario::new();
    let commit = library.commit(&[(long.as_str(), "text")]);
    let scenario = board();
    scenario
        .write(
            "repos/lib.json",
            Item::File(&mount_text(&library.path(), commit)),
        )
        .write("zz/.json", Item::File("{"));
    let cache = tempfile::tempdir().unwrap();
    let checked = |cache: Option<&std::path::Path>| -> Vec<Checked> {
        open(&scenario).check(None, cache).unwrap().entries
    };
    let cold = checked(None);
    let find = |path: &str| cold.iter().find(|entry| entry.path == path).unwrap();
    let mounted = find(&long);
    assert_eq!(mounted.status, Status::Degraded(Code::PathMalformed));
    assert_eq!(mounted.logical, None);
    let expected = Detail {
        reason: "is over 4096 bytes as a path from the root".to_owned(),
        failures: 1,
        mount: Some("/repos/lib".parse().unwrap()),
        ..Detail::default()
    };
    assert_eq!(mounted.detail.as_ref(), Some(&expected));
    let plain = Code::PathMalformed.hint(&Fields::default());
    assert_eq!(mounted.hint(), Some(plain));
    let root = find("zz/.json");
    assert_eq!(root.status, Status::Degraded(Code::PathMalformed));
    assert_eq!(root.detail, None);
    // A warm check keeps the detail it decided.
    assert_eq!(checked(Some(cache.path())), cold);
    assert_eq!(checked(Some(cache.path())), cold);
}
