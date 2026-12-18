//! Changing git's index for the paths a commit wrote or removed.

use std::io::Write;

use gix::index::entry::Mode;

use super::Executable;

/// Points the index entry for `path` at `blob`, adding it when new, with
/// the mode `executable` gives it. Its stat is cleared, so git hashes the
/// file again before trusting it. An entry there that is no regular file,
/// such as a link or a submodule, takes that mode too, and the entries at the
/// folders above `path` and below it go, as they went from the commit.
pub(super) fn stage_entry(
    index: &mut gix::index::File,
    path: &str,
    blob: gix::ObjectId,
    executable: Executable,
) {
    use gix::bstr::ByteSlice;
    let mode = if executable.bit {
        Mode::FILE_EXECUTABLE
    } else {
        Mode::FILE
    };
    index.remove_tree();
    unstage_around(index, path);
    if let Ok(at) = index.entry_index_by_path(path.as_bytes().as_bstr()) {
        let entry = &mut index.entries_mut()[at];
        entry.id = blob;
        let regular = matches!(entry.mode, Mode::FILE | Mode::FILE_EXECUTABLE);
        if executable.replaces || !regular {
            entry.mode = mode;
        }
        entry.stat = gix::index::entry::Stat::default();
    } else {
        index.dangerously_push_entry(
            gix::index::entry::Stat::default(),
            blob,
            gix::index::entry::Flags::empty(),
            mode,
            path.as_bytes().as_bstr(),
        );
        index.sort_entries();
    }
}

/// Removes the entries at each folder above `path` and every entry below it.
/// Each lookup is a binary search, and the pass that removes entries runs
/// only when one of them finds an entry.
fn unstage_around(index: &mut gix::index::File, path: &str) {
    use gix::bstr::ByteSlice;
    let below = index.prefixed_entries_range(format!("{path}/").as_bytes().as_bstr());
    let above: Vec<usize> = (path.match_indices('/'))
        .filter_map(|(end, _)| {
            index
                .entry_index_by_path(path.as_bytes()[..end].as_bstr())
                .ok()
        })
        .collect();
    if below.is_none() && above.is_empty() {
        return;
    }
    let below = below.unwrap_or_default();
    index.remove_entries(|at, _, _| below.contains(&at) || above.contains(&at));
}

/// Removes the index entry for `path`.
pub(super) fn unstage_entry(index: &mut gix::index::File, path: &str) {
    index.remove_tree();
    index.remove_entries(|_, at, _| at == path.as_bytes());
}

/// Writes `index` to `out`. The index writer makes about fifteen small
/// writes per entry, which on a file are system calls, so it writes into a
/// buffer that reaches `out` in large blocks.
pub(super) fn write_index(
    index: &gix::index::File,
    out: &mut dyn std::io::Write,
) -> std::io::Result<()> {
    let mut buffered = std::io::BufWriter::with_capacity(1 << 20, out);
    index
        .write_to(&mut buffered, gix::index::write::Options::default())
        .map_err(std::io::Error::other)?;
    buffered.flush()
}
