#![expect(
    clippy::disallowed_methods,
    reason = "the tests write the owner's file and swap their own fixture folders"
)]

use std::path::Path;

use board_ops::signed_rounds::{SignedRounds, SignedRoundsFile};
use serde_json::json;

use super::{MOVED, confirm};

/// An owner's file in `home` listing the folder at `root` by identity.
fn listing(home: &Path, root: &Path) -> SignedRoundsFile {
    let found = board_plugin::descriptor::identity(root).unwrap();
    let folder = home.join(".config/board");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("signed-rounds.json");
    let body = json!({"$type": "changes/signed-rounds/v1", "boards": [
        {"path": root.canonicalize().unwrap(), "device": found.device, "inode": found.inode},
    ]});
    std::fs::write(&file, body.to_string()).unwrap();
    SignedRoundsFile(Some(file))
}

/// The gates refuse with `changes::signed_rounds::moved` when another
/// folder takes the board's place between the reading and the check after
/// the reads. The twin: a board left in place is confirmed.
#[test]
fn a_root_swapped_after_the_reading_refuses_with_moved_and_one_left_in_place_is_confirmed() {
    let scenario = board_scenario::Scenario::new();
    let home = scenario.workdir();
    let board = home.join("board");
    let other = home.join("other");
    std::fs::create_dir(&board).unwrap();
    std::fs::create_dir(&other).unwrap();
    let file = listing(home, &board);
    let kept = SignedRounds::read(&file, &board);
    assert!(kept.on, "{kept:?}");
    assert!(confirm(&kept).is_ok());
    std::fs::rename(&board, home.join("aside")).unwrap();
    std::fs::rename(&other, &board).unwrap();
    let refused = confirm(&kept).unwrap_err();
    assert_eq!(refused.code, MOVED, "{}", refused.message);
    assert!(
        refused.message.contains("run the command again"),
        "{}",
        refused.message
    );
}
