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
    use super::fsmonitor::{
        FsMonitorReply, LARGE_PACKET_MAX, MAX_REPLY_BYTES, encode_request, read_reply,
    };

    assert_eq!(encode_request(""), Some(b"0000".to_vec()));
    assert_eq!(
        encode_request("builtin:0.1:0"),
        Some(b"0011builtin:0.1:00000".to_vec())
    );
    assert!(encode_request(&"a".repeat(LARGE_PACKET_MAX - 4)).is_some());
    assert_eq!(encode_request(&"a".repeat(LARGE_PACKET_MAX - 3)), None);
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
        &b"00040000"[..],
        &b"0012builtin:0.1:0\x0000040000"[..],
        &b"+000"[..],
        &b"0012builtin:0.1:0\x00+000"[..],
        &b"fff1"[..],
        &b"zzzz0000"[..],
        &b"0005\x000000"[..],
        &b"0009token0000"[..],
        &b"0006\xff\x000000"[..],
        &b"0012builtin"[..],
    ] {
        assert_eq!(read_reply(&mut &malformed[..]), None, "{malformed:?}");
    }

    // Overflow past 1 MiB must fail closed (None), even after a valid clean token packet.
    let mut overflow = Vec::new();
    overflow.extend_from_slice(b"0012builtin:0.1:0\x00");
    let chunk_body = 32_768;
    let chunk_hdr = format!("{:04x}", chunk_body + 4);
    while overflow.len() <= MAX_REPLY_BYTES + 65_536 {
        overflow.extend_from_slice(chunk_hdr.as_bytes());
        overflow.resize(overflow.len() + chunk_body, 0);
    }
    overflow.extend_from_slice(b"0000");
    assert_eq!(
        read_reply(&mut overflow.as_slice()),
        None,
        "reply exceeding 1 MiB must fail closed"
    );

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

#[test]
fn git_stamp_invalidates_on_xdg_ignore_and_included_config() {
    let scenario = board_scenario::Scenario::new();
    scenario
        .write(
            ".git/extra.config",
            board_scenario::Item::File("[user]\n\tname = a\n"),
        )
        .write(
            ".git/config",
            board_scenario::Item::Appended("[include]\n\tpath = extra.config\n"),
        );
    let repo = Repository::open(scenario.workdir()).unwrap();

    // Included config file invalidates git_stamp.
    let before_inc = repo.git_stamp().unwrap();
    scenario.write(
        ".git/extra.config",
        board_scenario::Item::File("[user]\n\tname = b\n"),
    );
    let after_inc = repo.git_stamp().unwrap();
    assert_ne!(
        before_inc, after_inc,
        "git_stamp changes when an [include]d config file changes"
    );

    // $XDG_CONFIG_HOME/git/ignore invalidates git_stamp when XDG_CONFIG_HOME is non-empty.
    let xdg = board_scenario::Scenario::new();
    let home = board_scenario::Scenario::new();

    let stamp_with_xdg = |xdg_val: Option<&std::ffi::OsStr>| {
        repo.git_stamp_with(&mut |name| match name {
            "XDG_CONFIG_HOME" => xdg_val.map(std::ffi::OsStr::to_os_string),
            "HOME" => Some(home.workdir().as_os_str().to_os_string()),
            "GIT_CONFIG_GLOBAL" => Some(std::ffi::OsString::from("/dev/null")),
            _ => None,
        })
        .unwrap()
    };

    let s1 = stamp_with_xdg(Some(xdg.workdir().as_os_str()));
    xdg.write("git/ignore", board_scenario::Item::File("*.ignored\n"));
    let s2 = stamp_with_xdg(Some(xdg.workdir().as_os_str()));
    assert_ne!(
        s1, s2,
        "git_stamp changes when $XDG_CONFIG_HOME/git/ignore changes"
    );

    // Empty XDG_CONFIG_HOME falls back to $HOME/.config/git/ignore.
    let empty = std::ffi::OsStr::new("");
    let h1 = stamp_with_xdg(Some(empty));
    home.write(
        ".config/git/ignore",
        board_scenario::Item::File("*.home-ignored\n"),
    );
    let h2 = stamp_with_xdg(Some(empty));
    assert_ne!(
        h1, h2,
        "empty XDG_CONFIG_HOME falls back to $HOME/.config/git/ignore"
    );
}
