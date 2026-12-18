use board_model::ObjectId;

use super::{Change, File, IndexEntry};

fn file(byte: u8) -> File {
    File {
        blob: ObjectId::Sha1([byte; 20]),
        executable: false,
    }
}

/// A path that held blob 1, holds blob 2 after the sync, and that an
/// earlier checkout wrote with blob 3.
fn change() -> Change {
    Change {
        path: "a.json".to_owned(),
        was: Some(file(1)),
        now: Some(file(2)),
        written: vec![Some(file(3))],
    }
}

#[test]
fn a_conflicted_entry_is_a_staged_edit_whatever_the_blobs() {
    assert!(change().is_staged_edit(Some(IndexEntry::Conflicted)));
}

#[test]
fn an_entry_holding_an_accepted_blob_or_no_entry_is_not_a_staged_edit_and_another_blob_is() {
    let change = change();
    for byte in [1, 2, 3] {
        let blob = ObjectId::Sha1([byte; 20]);
        assert!(
            !change.is_staged_edit(Some(IndexEntry::Blob(blob))),
            "{byte}"
        );
    }
    assert!(!change.is_staged_edit(None));
    let staged = ObjectId::Sha1([9; 20]);
    assert!(change.is_staged_edit(Some(IndexEntry::Blob(staged))));
}

#[test]
fn an_index_with_merge_stages_at_a_path_reads_as_conflicted_and_one_entry_as_its_blob() {
    use gix::bstr::ByteSlice;
    use gix::index::entry::{Flags, Mode, Stat};
    let mut index = gix::index::State::new(gix::hash::Kind::Sha1);
    let id = gix::ObjectId::from_bytes_or_panic(&[7; 20]);
    for (path, flags) in [
        ("a.json", Flags::from_stage(gix::index::entry::Stage::Base)),
        ("a.json", Flags::from_stage(gix::index::entry::Stage::Ours)),
        ("b.json", Flags::empty()),
    ] {
        index.dangerously_push_entry(
            Stat::default(),
            id,
            flags,
            Mode::FILE,
            path.as_bytes().as_bstr(),
        );
    }
    index.sort_entries();
    assert!(matches!(
        IndexEntry::at(&index, "a.json"),
        Some(IndexEntry::Conflicted)
    ));
    assert!(matches!(
        IndexEntry::at(&index, "b.json"),
        Some(IndexEntry::Blob(blob)) if blob == ObjectId::Sha1([7; 20])
    ));
    assert!(IndexEntry::at(&index, "c.json").is_none());
}
