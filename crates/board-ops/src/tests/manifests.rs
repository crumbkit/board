//! A plugin manifest with no `run` passes `check` and `put` only when it
//! names a plugin built into the Board that reads it.

use std::path::Path;

use board_model::{CapabilityName, Code, LogicalPath, ObjectId, Reading, RecordType, Role};
use board_plugin::Manifest;
use board_scenario::{Item, Scenario};
use board_tree::Status;
use serde_json::{Value, json};

use super::{MANIFEST, board, open};
use crate::Board;
use crate::host::{Host, Plugin, PluginError};
use crate::index::transact;
use crate::put::Expect;

/// A plugin built into Board under its name, shipping no types.
struct Named(&'static str);

impl Plugin for Named {
    fn manifest(&self) -> Manifest {
        let mut manifest: Value = serde_json::from_str(MANIFEST).unwrap();
        manifest["name"] = json!(self.0);
        manifest.as_object_mut().unwrap().remove("run");
        Manifest::built_in(manifest, board_validate::Schema::compile).unwrap()
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        Vec::new()
    }

    fn call(&self, _: &dyn Host, _: &CapabilityName, _: Value) -> Result<Value, PluginError> {
        Ok(json!({}))
    }
}

pub(crate) static BUILT_IN_P: [&dyn Plugin; 1] = [&Named("p")];
pub(crate) static BUILT_IN_Q: [&dyn Plugin; 1] = [&Named("q")];

/// `MANIFEST`, named `name`, with no `run` key.
pub(crate) fn without_run(name: &str) -> String {
    let mut manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    manifest["name"] = json!(name);
    manifest.as_object_mut().unwrap().remove("run");
    manifest.to_string()
}

/// The board in `scenario` with `plugins` built in.
fn built(scenario: &Scenario, plugins: &'static [&'static dyn Plugin]) -> Board {
    let mut board = open(scenario);
    board.build_in(plugins);
    board
}

/// The status `check`, run by `board` with its index in `cache`, gives
/// the entry at `path`.
fn status(board: &Board, cache: Option<&Path>, path: &str) -> Status {
    let report = board.check(None, cache).unwrap();
    (report.entries.into_iter())
        .find(|entry| entry.path == path)
        .unwrap_or_else(|| panic!("{path} is not an entry"))
        .status
}

/// The code a strict `put` of `bytes` at `at`, by `board`, refuses with,
/// or `None` when it writes them. A put that is not strict writes a
/// degraded record with a warning.
fn put_code(mut board: Board, at: &str, bytes: &str) -> Option<Code> {
    board.put_strictly();
    let path: LogicalPath = at.parse().unwrap();
    (board.put(&path, Expect::Any, bytes.as_bytes()))
        .err()
        .map(|error| error.code())
}

#[test]
fn check_degrades_a_manifest_with_no_run_whose_name_is_not_built_in_and_admits_its_built_in_twin() {
    let scenario = board();
    scenario.write("plugins/p/plugin.json", Item::File(&without_run("p")));
    let degraded = Status::Degraded(Code::PluginBadManifest);
    let path = "plugins/p/plugin.json";
    assert_eq!(status(&built(&scenario, &BUILT_IN_Q), None, path), degraded);
    assert_eq!(status(&open(&scenario), None, path), degraded);
    assert_eq!(
        status(&built(&scenario, &BUILT_IN_P), None, path),
        Status::Ok
    );
}

/// The status of a manifest with no `run` named `p`, checked first by a
/// Board with `first` built in and then by one with `then` built in, both
/// keeping their index in one cache.
fn shared(
    first: &'static [&'static dyn Plugin],
    then: &'static [&'static dyn Plugin],
) -> (Status, Status) {
    let scenario = board();
    scenario.write("plugins/p/plugin.json", Item::File(&without_run("p")));
    let folder = tempfile::tempdir().unwrap();
    let cache = Some(folder.path());
    let path = "plugins/p/plugin.json";
    let before = status(&built(&scenario, first), cache, path);
    (before, status(&built(&scenario, then), cache, path))
}

#[test]
fn a_board_without_the_plugin_built_in_then_one_with_it_sharing_one_index_each_judge_a_manifest_with_no_run_by_their_own()
 {
    let degraded = Status::Degraded(Code::PluginBadManifest);
    assert_eq!(shared(&BUILT_IN_Q, &BUILT_IN_P), (degraded, Status::Ok));
}

#[test]
fn a_board_with_the_plugin_built_in_then_one_without_it_sharing_one_index_each_judge_a_manifest_with_no_run_by_their_own()
 {
    let degraded = Status::Degraded(Code::PluginBadManifest);
    assert_eq!(shared(&BUILT_IN_P, &BUILT_IN_Q), (Status::Ok, degraded));
}

#[test]
fn put_refuses_a_manifest_with_no_run_whose_name_is_not_built_in_and_writes_its_built_in_twin() {
    let scenario = board();
    scenario.identified();
    let manifest = without_run("p");
    let at = "/plugins/p/plugin";
    assert_eq!(
        put_code(built(&scenario, &BUILT_IN_Q), at, &manifest),
        Some(Code::PluginBadManifest)
    );
    assert_eq!(put_code(built(&scenario, &BUILT_IN_P), at, &manifest), None);
}

/// Sets, in the index `board` keeps in `cache`, the verdict on the
/// manifest `blob` that an older Board kept: `code`, or valid when `code`
/// is `None`.
fn keep_verdict(board: &Board, cache: &Path, blob: ObjectId, code: Option<Code>) {
    let index = board.index(Some(cache)).unwrap();
    let reading = Reading::untyped(Role::Json);
    transact(index, crate::index::short_wait, |writer| {
        let mut fact = writer.blob(blob, &reading)?.unwrap();
        fact.code = code;
        fact.reason = code.map(|_| "is invalid: the manifest has an empty run".to_owned());
        writer.put_blob(blob, &reading, &fact)?;
        Ok(((), Vec::new()))
    })
    .unwrap();
}

/// Moves the index file at `file` to where a Board of `format` kept it.
#[expect(
    clippy::disallowed_methods,
    reason = "a test moves the cache's file where an older Board kept it"
)]
fn as_format(file: &Path, format: u32) {
    let older = file.with_file_name(format!("index-{format}.sqlite"));
    std::fs::rename(file, older).unwrap();
    for suffix in ["-wal", "-shm"] {
        let mut name = file.as_os_str().to_owned();
        name.push(suffix);
        let _gone = std::fs::remove_file(name);
    }
}

/// Whether a Board with `p` built in, whose index of `format` kept the
/// wrong verdict on a built-in manifest with no `run` (bad, as 0.3.7 kept
/// it) and on a third-party one (valid, as 0.3.8 and formats 40 and 42 kept it),
/// gives each its right verdict after the upgrade.
fn upgraded_from(format: u32) {
    let scenario = board();
    let (built_in, third_party) = (without_run("p"), without_run("x"));
    scenario
        .write("plugins/p/plugin.json", Item::File(&built_in))
        .write("plugins/x/plugin.json", Item::File(&third_party));
    let board = built(&scenario, &BUILT_IN_P);
    let folder = tempfile::tempdir().unwrap();
    let cache = Some(folder.path());
    let (p, x) = ("plugins/p/plugin.json", "plugins/x/plugin.json");
    let bad = Code::PluginBadManifest;
    assert_eq!(status(&board, cache, p), Status::Ok);
    assert_eq!(status(&board, cache, x), Status::Degraded(bad));
    let root = std::fs::canonicalize(scenario.workdir()).unwrap();
    let file = board_index::location(folder.path(), &root);
    keep_verdict(&board, folder.path(), scenario.blob(&built_in), Some(bad));
    keep_verdict(&board, folder.path(), scenario.blob(&third_party), None);
    // A new file makes check decide again from the verdicts the index keeps.
    scenario.write("notes/new.md", Item::File("new"));
    // A Board of the same format reads the verdicts its index keeps: the
    // bad one on a built-in manifest is what the index stores for every
    // Board, which the reading Board admits, and the valid one on the
    // third-party manifest is stale.
    assert_eq!(status(&board, cache, p), Status::Ok);
    assert_eq!(status(&board, cache, x), Status::Ok);
    as_format(&file, format);
    assert_eq!(status(&board, cache, p), Status::Ok, "format {format}");
    assert_eq!(
        status(&board, cache, x),
        Status::Degraded(bad),
        "format {format}"
    );
}

#[test]
fn a_board_whose_index_of_format_39_40_or_42_kept_stale_manifest_verdicts_gets_the_right_ones_after_the_upgrade()
 {
    upgraded_from(39);
    upgraded_from(40);
    upgraded_from(42);
}
