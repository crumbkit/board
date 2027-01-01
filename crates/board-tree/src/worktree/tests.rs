//! Hashing, reading and listing names in the working tree.

use super::*;
use crate::git::model_id;

#[test]
fn a_stream_longer_or_shorter_than_its_length_has_no_id() {
    let directory = tempfile::tempdir().unwrap();
    gix::init(directory.path()).unwrap();
    let repository = Repository::open(directory.path()).unwrap();
    let expected =
        gix::objs::compute_hash(gix::hash::Kind::Sha1, gix::objs::Kind::Blob, b"abc").unwrap();
    assert_eq!(
        repository.hash(&mut &b"abc"[..], 3),
        Some(model_id(&expected))
    );
    assert_eq!(repository.hash(&mut &b"abcd"[..], 3), None);
    assert_eq!(repository.hash(&mut &b"ab"[..], 3), None);
}

#[test]
fn a_stream_longer_or_shorter_than_its_length_is_not_read() {
    assert_eq!(read_exactly(&b"abc"[..], 3), Some(b"abc".to_vec()));
    assert_eq!(read_exactly(&b"abcd"[..], 3), None);
    assert_eq!(read_exactly(&b"ab"[..], 3), None);
}

#[test]
fn a_name_is_listed_only_in_its_own_spelling() {
    for (written, listed) in [(".board", true), (".Board", false)] {
        let scenario = board_scenario::Scenario::new();
        scenario.write(&format!("{written}/x.md"), board_scenario::Item::File(""));
        assert_eq!(lists(scenario.workdir(), ".board"), listed, "{written}");
    }
}

#[test]
fn a_name_is_found_in_the_entries_given_even_when_they_are_not_the_listing() {
    let scenario = board_scenario::Scenario::new();
    let empty = board_scenario::Item::File("{}");
    scenario.write("a.json", empty).write("b.json", empty);
    let repository = Repository::open(scenario.workdir()).unwrap();
    let mut tree = repository.working_tree(None).unwrap();
    let root = PathBuf::new();
    let listed = tree.list(&root).unwrap();
    let reversed: Vec<RawEntry<PathBuf>> = listed.iter().rev().cloned().collect();
    for entries in [&listed[..], &reversed[..]] {
        let Named::One(found) = tree
            .named(&root, entries, "a", &mut Pointers::default())
            .unwrap()
        else {
            panic!("a.json is the one entry named a");
        };
        assert_eq!(found.name, b"a.json");
    }
}

#[test]
fn hash_seen_directories_matches_seen_directories_order() {
    let scenario = board_scenario::Scenario::new();
    let empty = board_scenario::Item::File("");
    scenario
        .write("a/b/c.md", empty)
        .write("a-b/x.md", empty)
        .write("a.b/x.md", empty)
        .write("a_b/x.md", empty)
        .write("b/x.md", empty);
    let repository = Repository::open(scenario.workdir()).unwrap();
    let (_, listings) = repository
        .walk_working_tree(
            (&mut |_, _| None, &Directories::new(), &BlobSet::default()),
            &|_, _| (),
            &mut |()| Ok::<(), GitError>(()),
        )
        .unwrap();
    let mut from_vec = board_model::FieldHasher::default();
    let seen = listings.seen_directories();
    from_vec.field(&(seen.len() as u64).to_le_bytes());
    for (path, submodule) in &seen {
        from_vec.field(path.as_os_str().as_encoded_bytes());
        from_vec.field(&[u8::from(*submodule)]);
    }
    let mut streamed = board_model::FieldHasher::default();
    listings.hash_seen_directories(&mut streamed);
    assert_eq!(streamed.digest(), from_vec.digest());
}

#[test]
fn fsmonitor_pkt_line_encoding_and_reply_parsing() {
    use super::fsmonitor::{FsMonitorReply, encode_request, read_reply};

    assert_eq!(encode_request(""), Some(b"0000".to_vec()));
    assert_eq!(
        encode_request("builtin:0.1:0"),
        Some(b"0011builtin:0.1:00000".to_vec())
    );
    assert_eq!(encode_request(&"a".repeat(0x10000)), None);

    assert_eq!(
        read_reply(&mut &b"0012builtin:0.1:0\x000000"[..]),
        Some(FsMonitorReply::Clean("builtin:0.1:0".to_owned()))
    );
    assert_eq!(
        read_reply(&mut &b"0013builtin:0.1:0\x00\x000000"[..]),
        Some(FsMonitorReply::Clean("builtin:0.1:0".to_owned()))
    );
    assert_eq!(
        read_reply(&mut &b"0012builtin:0.1:0\x000006/\x000000"[..]),
        Some(FsMonitorReply::Dirty("builtin:0.1:0".to_owned()))
    );
    assert_eq!(
        read_reply(&mut &b"0012builtin:0.1:1\x00000ab.txt\x000000"[..]),
        Some(FsMonitorReply::Dirty("builtin:0.1:1".to_owned()))
    );
    for malformed in [
        &b""[..],
        &b"0000"[..],
        &b"0003"[..],
        &b"zzzz0000"[..],
        &b"0005\x000000"[..],
        &b"0009token0000"[..],
        &b"0006\xff\x000000"[..],
        &b"0012builtin"[..],
    ] {
        assert_eq!(read_reply(&mut &malformed[..]), None, "{malformed:?}");
    }

    let scenario = board_scenario::Scenario::new();
    let repo = Repository::open(scenario.workdir()).unwrap();
    assert_eq!(repo.fsmonitor_query("builtin:0.1:0"), None);
    let stamp1 = repo.git_stamp().unwrap();
    scenario.write(".git/info/exclude", board_scenario::Item::File("*.tmp\n"));
    let stamp2 = repo.git_stamp().unwrap();
    assert_ne!(
        stamp1, stamp2,
        "git_stamp changes when info/exclude changes"
    );
}
