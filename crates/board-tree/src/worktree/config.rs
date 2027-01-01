//! Fast-path direct reading of `.board/board.json` without loading `.git/index`.

use std::fs;
use std::io::Read;

use board_model::MAX_RECORD_BYTES;

use crate::git::{Contents, Repository};

impl Repository {
    /// Reads `.board/board.json` directly without loading `.git/index`, when
    /// neither `.board` nor `.board/board.json` is a symlink, shadowed,
    /// case-colliding, a submodule, or excluded by ignore rules. Returns
    /// `None` for any edge case so the caller falls back to full resolution.
    pub fn read_plain_config(&self) -> Option<Contents> {
        let root = self.path();
        let board_dir = root.join(".board");
        let config_path = board_dir.join("board.json");
        let dir_meta = fs::symlink_metadata(&board_dir).ok()?;
        if !dir_meta.is_dir() {
            return None;
        }
        let file_meta = fs::symlink_metadata(&config_path).ok()?;
        if !file_meta.is_file() || file_meta.len() > MAX_RECORD_BYTES as u64 {
            return None;
        }
        let mut saw_board = false;
        for item in fs::read_dir(root).ok()? {
            let name = item.ok()?.file_name();
            let Some(text) = name.to_str() else {
                continue;
            };
            if text == ".board" {
                saw_board = true;
            } else if text.eq_ignore_ascii_case(".board")
                || text.eq_ignore_ascii_case(".board.json")
            {
                return None;
            }
        }
        if !saw_board {
            return None;
        }
        let mut saw_config = false;
        for item in fs::read_dir(&board_dir).ok()? {
            let name = item.ok()?.file_name();
            let Some(text) = name.to_str() else {
                continue;
            };
            if text == "board.json" {
                saw_config = true;
            } else if text == ".git"
                || text.eq_ignore_ascii_case("board.json")
                || text.eq_ignore_ascii_case("board")
            {
                return None;
            }
        }
        if !saw_config {
            return None;
        }
        let mut excludes = if let Some(stack) = self.excludes_kept().any_kept() {
            gix::AttributeStack::new(stack, self.git())
        } else {
            let empty = gix::index::State::new(self.git().object_hash());
            self.git()
                .excludes(
                    &empty,
                    None,
                    gix::worktree::stack::state::ignore::Source::WorktreeThenIdMappingIfNotSkipped,
                )
                .ok()?
        };
        if excludes
            .at_path(".board", Some(gix::index::entry::Mode::DIR))
            .ok()?
            .is_excluded()
            || excludes
                .at_path(".board/board.json", None)
                .ok()?
                .is_excluded()
        {
            return None;
        }
        self.opened_one();
        let mut bytes = Vec::with_capacity(usize::try_from(file_meta.len()).ok()?);
        fs::File::open(&config_path)
            .ok()?
            .take(MAX_RECORD_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() > MAX_RECORD_BYTES {
            return None;
        }
        Some(Contents {
            blob: self.blob_id(&bytes),
            bytes,
        })
    }
}
