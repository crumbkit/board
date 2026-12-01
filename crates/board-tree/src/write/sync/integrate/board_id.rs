//! Keeping a clone's board id through the merge a sync makes: Board never
//! changes a held id (docs/architecture/records/ids/board.md).

use board_model::{BOARD_ID_KEY, ObjectId, canonical_json, parse_json};
use gix::object::tree::EntryKind;
use serde_json::Value;

use super::super::SyncError;
use crate::git::{Repository, model_id};
use crate::transport::Upstream;

/// The configuration's path in a board's tree.
const CONFIG_FILE: &str = ".board/board.json";

impl Repository {
    /// The merge's tree `merged`, holding the board id HEAD's tree `local`
    /// holds, where `base` and `remote` are the merge base's and the
    /// fetched commit's trees.
    /// A HEAD with no id takes the merge's. A merge that took a
    /// `.board/board.json` holding no id, such as one a clone on an older
    /// Board changed before it pulled the id, gets the id back: its
    /// `min_board` becomes HEAD's when the remote left `min_board` as the
    /// merge base held it, and the remote's with the id added when the
    /// remote changed it to an object. Any other merge that would hold
    /// another id, or none, is refused, such as when two clones each drew
    /// an id before either pulled the other's.
    pub(super) fn keep_board_id(
        &self,
        upstream: &Upstream,
        base: Option<gix::ObjectId>,
        local: gix::ObjectId,
        remote: gix::ObjectId,
        merged: ObjectId,
    ) -> Result<ObjectId, SyncError> {
        let Some(held) = self.board_id_in(local)? else {
            return Ok(merged);
        };
        let tree = self.gix_id(merged)?;
        let found = self.board_id_in(tree)?;
        if found.as_deref() == Some(held.as_str()) {
            return Ok(merged);
        }
        let fetched = self.board_id_in(remote)?;
        let refused = |held: String, fetched: Option<String>| SyncError::BoardIdChanged {
            remote: upstream.remote.clone(),
            branch: upstream.branch.clone(),
            held,
            fetched,
            unrestored: false,
        };
        if found.is_some() || fetched.is_some() {
            return Err(refused(held, fetched));
        }
        let Some(Value::Object(mut settings)) = self.settings_in(tree)? else {
            return Err(refused(held, fetched));
        };
        let floor_in = |tree: gix::ObjectId| -> Result<Option<Value>, SyncError> {
            Ok(self
                .settings_in(tree)?
                .and_then(|settings| settings.get("min_board").cloned()))
        };
        let theirs = floor_in(remote)?;
        let before = base.map(floor_in).transpose()?.flatten();
        let floor = match theirs {
            theirs if theirs == before => floor_in(local)?,
            Some(Value::Object(mut pair)) => {
                pair.insert(BOARD_ID_KEY.to_owned(), Value::String(held.clone()));
                Some(Value::Object(pair))
            }
            _ => None,
        };
        let Some(floor) = floor else {
            return Err(refused(held, fetched));
        };
        settings.insert("min_board".to_owned(), floor);
        let git = self.git();
        let bytes = canonical_json(&Value::Object(settings)).into_bytes();
        let blob = (git.write_blob(&bytes))
            .map_err(|source| self.unreadable(source))?
            .detach();
        let mut editor = git
            .edit_tree(tree)
            .map_err(|source| self.unreadable(source))?;
        editor
            .upsert(CONFIG_FILE, EntryKind::Blob, blob)
            .map_err(|source| self.unreadable(source))?;
        let kept = editor
            .write()
            .map_err(|source| self.unreadable(source))?
            .detach();
        Ok(model_id(&kept))
    }

    /// The text `min_board.board_id` holds in the tree `tree`'s
    /// `.board/board.json`, if it holds one. A file that does not parse
    /// holds none here; opening the board reports it.
    fn board_id_in(&self, tree: gix::ObjectId) -> Result<Option<String>, SyncError> {
        let settings = self.settings_in(tree)?;
        let id = (settings.as_ref()).and_then(|value| value.get("min_board")?.get(BOARD_ID_KEY));
        Ok(id.and_then(Value::as_str).map(str::to_owned))
    }

    /// The tree `tree`'s `.board/board.json`, if it holds one that parses.
    fn settings_in(&self, tree: gix::ObjectId) -> Result<Option<Value>, SyncError> {
        let Some(blob) = self.entry_in(tree, CONFIG_FILE)? else {
            return Ok(None);
        };
        let Some(bytes) = self.read_blob(model_id(&blob))? else {
            return Ok(None);
        };
        Ok(parse_json(&bytes).ok())
    }
}
