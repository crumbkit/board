//! The autosync plugin through the binary, in a personal board, over
//! boards cloned from local remotes, with the real git, the real gitleaks
//! named by its trusted path as the command line names Homebrew's, the
//! built `board` for the guarded sync, and stubs first on the plugin's PATH
//! for `osascript`, `launchctl` and `plutil`. Each secret is built at run
//! time and never written to a test file. What `board sync --guarded`
//! refuses is tested in board-cli's `src/tests/sync.rs` and board-tree's
//! `src/write/sync/guard/tests.rs`.

use std::path::{Path, PathBuf};

use super::*;

mod copies;
mod scan;
mod tasks;

/// The machine label the rounds run on unless a test names another.
const MACHINE: &str = "mac-a";

/// The personal board, its known boards file, the home autosync finds the
/// fingerprints file under, a directory first on the plugin's PATH holding
/// the stubs, and the gitleaks autosync runs, which Board names by path as
/// the command line names Homebrew's.
struct Mac {
    personal: Personal,
    home: Scenario,
    bin: Scenario,
    gitleaks: PathBuf,
}

/// One board and the remote it follows.
struct Shared {
    remote: Scenario,
    clone: Scenario,
}

/// The gitleaks on the PATH the tests run with.
#[expect(
    clippy::disallowed_methods,
    reason = "the test finds the gitleaks it runs, as a person's shell would"
)]
fn gitleaks() -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    (std::env::split_paths(&path))
        .map(|directory| directory.join("gitleaks"))
        .find(|program| program.is_file())
        .expect("these tests run the real gitleaks; install 8.27.0 or later on the PATH")
}

/// Runs git in `directory`, as a person resolving a merge by hand would.
#[expect(
    clippy::disallowed_methods,
    reason = "the owner fetches, merges and tags with git outside Board"
)]
fn git(directory: &Path, arguments: &[&str]) -> String {
    let ran = std::process::Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        ran.status.success(),
        "git {arguments:?}: {}",
        text(&ran.stderr)
    );
    text(&ran.stdout)
}

/// A GitHub token that gitleaks flags, made for this run, so no secret is
/// ever written in a test file.
fn secret() -> String {
    board_scenario::credentials::github()
}

impl Mac {
    fn new() -> Self {
        let personal = Personal::enabling(&["autosync", "tasks"]);
        let mac = Self {
            personal,
            home: Scenario::new(),
            bin: Scenario::new(),
            gitleaks: gitleaks(),
        };
        mac.stub("osascript");
        mac
    }

    /// Puts a stub `name` on the plugin's PATH that logs its last argument.
    fn stub(&self, name: &str) {
        let log = self.bin.workdir().join(format!("{name}.log"));
        let script = format!(
            "#!/bin/sh\nfor last; do :; done\nprintf '%s\\n' \"$last\" >> '{}'\n",
            log.display()
        );
        self.bin.write(name, Item::Executable(&script));
    }

    /// Each line a stub logged.
    fn logged(&self, name: &str) -> Vec<String> {
        std::fs::read_to_string(self.bin.workdir().join(format!("{name}.log")))
            .map_or_default(|log| log.lines().map(str::to_owned).collect())
    }

    /// Runs `board --json <arguments>` in the personal board on `machine`,
    /// with the plugin's PATH `path`, and `inherited` among Board's
    /// variables.
    fn run_with(
        &self,
        arguments: &[&str],
        path: &str,
        inherited: &[(&str, &str)],
        machine: &str,
    ) -> (u8, Value) {
        let output = self.output_with(arguments, path, inherited, machine);
        let shown = format!("{}{}", text(&output.stdout), text(&output.stderr));
        (
            output.code,
            serde_json::from_str(&text(&output.stdout)).unwrap_or(json!(shown)),
        )
    }

    /// What [`Mac::run_with`] printed, as printed.
    fn output_with(
        &self,
        arguments: &[&str],
        path: &str,
        inherited: &[(&str, &str)],
        machine: &str,
    ) -> crate::report::Output {
        let mut inherited: Vec<(OsString, OsString)> = (inherited.iter())
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect();
        inherited.push(("BOARD_MACHINE".into(), machine.into()));
        let context = Context {
            start: self.personal.board.workdir().to_path_buf(),
            home: None,
            cache: Some(self.personal.cache.path().to_path_buf()),
            plugins: None,
            boards: Some(self.personal.xdg.workdir().join("board/config.json")),
            environment: board_plugin::Environment {
                path: Some(path.into()),
                home: Some(self.home.workdir().as_os_str().to_owned()),
                inherited: inherited.into_iter().collect(),
                gitleaks: Some(self.gitleaks.clone().into_os_string()),
                binary: Some(super::super::help::binary().into()),
                cache: Some(self.personal.cache.path().into()),
                config: Some(self.personal.xdg.workdir().into()),
                ..board_plugin::Environment::default()
            },
            terminal: false,
            built_in: board_plugins::BUILT_IN,
        };
        let arguments = [BINARY_NAME, "--json"]
            .into_iter()
            .chain(arguments.iter().copied())
            .map(OsString::from);
        run(arguments, &context, &mut &b""[..], &mut Ran::default())
    }

    fn path(&self) -> String {
        format!("{}:/usr/bin:/bin", self.bin.workdir().display())
    }

    fn run(&self, arguments: &[&str]) -> (u8, Value) {
        self.run_with(arguments, &self.path(), &[], MACHINE)
    }

    /// `autosync run` on `machine`: each board's entry by name, and whether
    /// it exited 0.
    fn round_on(&self, machine: &str) -> (bool, BTreeMap<String, Value>) {
        let (code, report) = self.run_with(&["autosync", "run"], &self.path(), &[], machine);
        let boards = if code == 0 {
            report["data"]["output"]["boards"].clone()
        } else {
            assert_eq!(report["code"], "autosync::run::failed", "{report}");
            report["fields"]["boards"].clone()
        };
        let boards = (boards.as_array().unwrap().iter())
            .map(|entry| (entry["name"].as_str().unwrap().to_owned(), entry.clone()))
            .collect();
        (code == 0, boards)
    }

    fn round(&self) -> (bool, BTreeMap<String, Value>) {
        self.round_on(MACHINE)
    }

    /// `autosync add` of `shared` as `name`, allowing `origins`.
    fn add(&self, name: &str, shared: &Shared, origins: &[&str]) {
        let path = shared.clone.workdir().display().to_string();
        let origins = origins.join(" ");
        let arguments = [
            "autosync", "add", "--name", name, "--path", &path, "--origin", &origins,
        ];
        let (code, report) = self.run(&arguments);
        assert_eq!(code, 0, "{report}");
    }

    /// Every file autosync left on this Mac and every task in the personal
    /// board, as text.
    fn everything(&self) -> String {
        let mut found = String::new();
        let mut pending = vec![
            self.home.workdir().to_path_buf(),
            self.personal.board.workdir().join("tasks"),
        ];
        while let Some(directory) = pending.pop() {
            for entry in std::fs::read_dir(directory).into_iter().flatten() {
                let entry = entry.unwrap().path();
                if entry.is_dir() {
                    pending.push(entry);
                } else {
                    found += &std::fs::read_to_string(&entry).unwrap_or_default();
                }
            }
        }
        found + &self.logged("osascript").join("\n")
    }

    /// Each open task's title and text, by title.
    fn open_tasks(&self) -> BTreeMap<String, String> {
        let tasks = self.personal.board.workdir().join("tasks");
        (std::fs::read_dir(tasks).into_iter().flatten())
            .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
            .filter(|text| text.contains("status: \"open\""))
            .filter_map(|text| {
                let line = text.lines().find(|line| line.starts_with("title: "))?;
                let title = line.trim_start_matches("title: ").trim_matches('"');
                Some((title.to_owned(), text.clone()))
            })
            .collect()
    }

    /// The open tasks' titles.
    fn tasks(&self) -> Vec<String> {
        self.open_tasks().into_keys().collect()
    }
}

impl Shared {
    /// A remote that takes pushes, holding a board, and a clone of it.
    fn new() -> Self {
        let remote = Scenario::new();
        remote.identified().accepting_pushes();
        remote.commit(&[(".board/board.json", CONFIG)]);
        let clone = Scenario::clone_of(&remote);
        clone.identified();
        Self { remote, clone }
    }

    /// Commits `files` beside the board's config in the clone, written and
    /// staged as a put leaves them.
    fn commit(&self, files: &[(&str, &str)]) -> ObjectId {
        self.commit_saying(files, "commit")
    }

    /// [`Shared::commit`] with `message` as the commit's message.
    fn commit_saying(&self, files: &[(&str, &str)], message: &str) -> ObjectId {
        let mut tree = vec![(".board/board.json", CONFIG)];
        tree.extend_from_slice(files);
        let before: Vec<String> = self.clone.head().unwrap().files.into_keys().collect();
        let parent = self.clone.head().unwrap().id;
        let id = self
            .clone
            .commit_at(&tree, &[parent], 1_700_000_000, message);
        for path in before {
            if !tree.iter().any(|(kept, _)| *kept == path) {
                self.clone.write(&path, Item::Deleted);
            }
        }
        for (path, text) in &tree {
            self.clone.write(path, Item::File(text));
        }
        self.clone.track(id);
        id
    }

    fn origin(&self) -> String {
        self.remote.path()
    }

    fn remote_head(&self) -> ObjectId {
        self.remote.head().unwrap().id
    }
}

/// A Mac with one board, `team`, added with its own remote allowed.
fn team() -> (Mac, Shared) {
    let mac = Mac::new();
    let shared = Shared::new();
    mac.add("team", &shared, &[&shared.origin()]);
    (mac, shared)
}

#[test]
fn clean_commits_are_pushed_and_the_remote_branch_equals_the_local_one() {
    let (mac, shared) = team();
    let new = shared.commit(&[("notes/a.json", "{}")]);
    let (ok, boards) = mac.round();
    assert!(ok, "{boards:?}");
    assert_eq!(boards["team"]["outcome"], "synced");
    assert_eq!(boards["team"]["pushed"], true);
    assert_eq!(shared.remote_head(), new);
    let (code, status) = mac.run(&["autosync", "status"]);
    assert_eq!(code, 0, "{status}");
    let listed = &status["data"]["output"];
    assert_eq!(listed["machine"], MACHINE);
    assert_eq!(listed["boards"][0]["name"], "team");
    assert_eq!(listed["boards"][0]["outcome"], Value::Null);
    assert_eq!(mac.logged("osascript"), Vec::<String>::new());
    assert_eq!(mac.tasks(), Vec::<String>::new());
}

#[test]
fn a_board_in_step_pushes_nothing_and_says_it_is_in_step() {
    let (mac, shared) = team();
    let before = shared.remote_head();
    let (ok, boards) = mac.round();
    assert!(ok, "{boards:?}");
    assert_eq!(boards["team"]["outcome"], "synced");
    assert_eq!(boards["team"]["pushed"], false);
    assert_eq!(shared.remote_head(), before);
}

#[test]
fn a_remote_without_the_branch_gets_it_from_a_scanned_push_and_a_secret_still_holds_it() {
    for held in [true, false] {
        let mac = Mac::new();
        let remote = Scenario::new();
        remote.identified().accepting_pushes();
        let clone = Scenario::new();
        clone.identified();
        let config = if held {
            format!("{{\"token\": \"{}\"}}", secret())
        } else {
            "{}".to_owned()
        };
        let first = clone.commit(&[(".board/board.json", CONFIG), ("notes/a.json", &config)]);
        clone.write(".board/board.json", Item::File(CONFIG));
        clone.write("notes/a.json", Item::File(&config));
        clone.track(first);
        clone.write(
            ".git/config",
            Item::Appended(&format!(
                "[remote \"origin\"]\n\turl = {}\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n[branch \"main\"]\n\tremote = origin\n\tmerge = refs/heads/main\n",
                remote.path()
            )),
        );
        let shared = Shared { remote, clone };
        mac.add("team", &shared, &[&shared.origin()]);
        let (ok, boards) = mac.round();
        let team = &boards["team"];
        if held {
            assert!(!ok);
            assert_eq!(team["outcome"], "findings", "{team}");
            assert!(shared.remote.head().is_none());
        } else {
            assert!(ok, "{team}");
            assert_eq!(team["pushed"], true, "{team}");
            assert_eq!(shared.remote_head(), first);
        }
    }
}

#[test]
fn a_push_url_outside_the_records_origins_is_refused_before_the_fetch_and_its_twin_syncs() {
    let mac = Mac::new();
    let shared = Shared::new();
    mac.add("team", &shared, &["git@example.com:someone/else.git"]);
    let new = shared.commit(&[("notes/a.json", "{}")]);
    let before = shared.remote_head();
    let (_, boards) = mac.round();
    assert_eq!(boards["team"]["code"], "autosync::origin::not_allowed");
    assert_eq!(shared.remote_head(), before);
    mac.add("team", &shared, &[&shared.origin()]);
    let (ok, _) = mac.round();
    assert!(ok);
    assert_eq!(shared.remote_head(), new);
}

#[test]
fn a_push_instead_of_that_rewrites_to_another_url_is_refused() {
    let (mac, shared) = team();
    let rewrite = format!(
        "[url \"/nowhere/else\"]\n\tpushInsteadOf = {}\n",
        shared.origin()
    );
    shared.clone.write(".git/config", Item::Appended(&rewrite));
    shared.commit(&[("notes/a.json", "{}")]);
    let (_, boards) = mac.round();
    assert_eq!(boards["team"]["code"], "autosync::origin::not_allowed");
}

#[test]
fn a_board_inside_another_checkout_is_refused_as_nested_and_its_twin_at_the_top_syncs() {
    let mac = Mac::new();
    let shared = Shared::new();
    shared.commit(&[("notes/a.json", "{}")]);
    let inside = shared.clone.workdir().join("notes").display().to_string();
    let origin = shared.origin();
    let arguments = [
        "autosync", "add", "--name", "team", "--path", &inside, "--origin", &origin,
    ];
    assert_eq!(mac.run(&arguments).0, 0);
    let (_, boards) = mac.round();
    assert_eq!(boards["team"]["code"], "autosync::board::nested");
    mac.add("team", &shared, &[&origin]);
    assert!(mac.round().0);
}

/// The git on the PATH the tests run with, which a stub `git` hands every
/// command it does not fail.
#[expect(
    clippy::disallowed_methods,
    reason = "the test finds the git a stub hands its commands to, as a person's shell would"
)]
fn real_git() -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    (std::env::split_paths(&path))
        .map(|directory| directory.join("git"))
        .find(|program| program.is_file())
        .expect("these tests run the real git")
}

/// An outer board and an inner board cloned into the outer board's folder
/// `inner`, each with its own remote, both added to the Mac.
struct Nest {
    mac: Mac,
    outer: Shared,
    inner_remote: Scenario,
    inner: PathBuf,
}

impl Nest {
    /// The outer board, with `.gitignore` committed holding `ignore`, and the
    /// inner board cloned into its folder `inner`.
    fn new(ignore: &str) -> Self {
        Self::named(ignore, "inner")
    }

    /// [`Nest::new`] with the inner board cloned into the folder `folder`.
    fn named(ignore: &str, folder: &str) -> Self {
        let mac = Mac::new();
        let outer = Shared::new();
        outer.commit(&[(".gitignore", ignore)]);
        let inner_remote = Scenario::new();
        inner_remote.identified().accepting_pushes();
        inner_remote.commit(&[(".board/board.json", CONFIG)]);
        git(
            outer.clone.workdir(),
            &["clone", "--quiet", &inner_remote.path(), folder],
        );
        let inner = outer.clone.workdir().join(folder);
        git(&inner, &["config", "user.name", "Board Test"]);
        git(&inner, &["config", "user.email", "board@example.com"]);
        mac.add("outer", &outer, &[&outer.origin()]);
        let path = inner.display().to_string();
        let origin = inner_remote.path();
        let arguments = [
            "autosync", "add", "--name", "inner", "--path", &path, "--origin", &origin,
        ];
        let (code, report) = mac.run(&arguments);
        assert_eq!(code, 0, "{report}");
        Self {
            mac,
            outer,
            inner_remote,
            inner,
        }
    }

    /// Commits `file` in the inner board.
    #[expect(
        clippy::disallowed_methods,
        reason = "the owner writes a file in the inner board outside Board"
    )]
    fn commit_inside(&self, file: &str) -> String {
        std::fs::write(self.inner.join(file), "{}").unwrap();
        git(&self.inner, &["add", file]);
        git(&self.inner, &["commit", "--quiet", "-m", "inner"]);
        git(&self.inner, &["rev-parse", "HEAD"]).trim().to_owned()
    }

    /// Records `mode` and `object` at `path` in the outer board's index and
    /// commits it, as `git add` of a file or a submodule would.
    fn track_in_outer(&self, mode: &str, object: &str, path: &str) {
        let outer = self.outer.clone.workdir();
        let info = format!("{mode},{object},{path}");
        git(outer, &["update-index", "--add", "--cacheinfo", &info]);
        git(outer, &["commit", "--quiet", "-m", "track"]);
    }

    /// Puts a `git` first on the plugin's PATH that exits `code` when its
    /// command is `command`, and hands every other command to the real git.
    fn failing_git(&self, command: &str, code: u8) {
        let script = format!(
            "#!/bin/sh\nfor word; do [ \"$word\" = {command} ] && exit {code}; done\nexec '{}' \"$@\"\n",
            real_git().display()
        );
        self.mac.bin.write("git", Item::Executable(&script));
    }
}

#[test]
fn a_board_its_outer_checkout_ignores_syncs_to_its_own_remote_and_the_outer_remote_gets_none_of_it()
{
    let nest = Nest::new("inner/\n");
    let pushed = nest.commit_inside("a.json");
    let (ok, boards) = nest.mac.round();
    assert!(ok, "{boards:?}");
    assert_eq!(boards["inner"]["outcome"], "synced", "{boards:?}");
    assert_eq!(boards["outer"]["outcome"], "synced", "{boards:?}");
    assert_eq!(nest.inner_remote.head().unwrap().id.to_string(), pushed);
    let outer_files = nest.outer.remote.head().unwrap().files;
    assert!(
        !outer_files.keys().any(|path| path.starts_with("inner")),
        "{:?}",
        outer_files.keys()
    );
}

#[test]
fn a_board_its_outer_checkout_does_not_ignore_is_refused_as_nested_and_the_outer_board_syncs() {
    let nest = Nest::new("other/\n");
    nest.commit_inside("a.json");
    let before = nest.inner_remote.head().unwrap().id;
    let (ok, boards) = nest.mac.round();
    assert!(!ok);
    assert_eq!(boards["inner"]["code"], "autosync::board::nested");
    let message = boards["inner"]["message"].as_str().unwrap();
    assert!(message.contains(".gitignore"), "{message}");
    assert_eq!(boards["outer"]["outcome"], "synced", "{boards:?}");
    assert_eq!(nest.inner_remote.head().unwrap().id, before);
}

#[test]
fn a_folder_named_with_pathspec_magic_that_the_outer_checkout_does_not_ignore_is_refused_as_nested()
{
    // Read as a pathspec, `:(top)b/` is `b/`, which the outer checkout
    // ignores; the folder itself is not ignored.
    let nest = Nest::named("b/\n", ":(top)b");
    nest.commit_inside("a.json");
    let before = nest.inner_remote.head().unwrap().id;
    let (ok, boards) = nest.mac.round();
    assert!(!ok);
    assert_eq!(
        boards["inner"]["code"], "autosync::board::nested",
        "{boards:?}"
    );
    assert_eq!(boards["outer"]["outcome"], "synced", "{boards:?}");
    assert_eq!(nest.inner_remote.head().unwrap().id, before);
}

#[test]
fn a_file_the_outer_checkout_tracks_under_the_ignored_folder_refuses_the_board_as_nested() {
    let nest = Nest::new("inner/\n");
    let outer = nest.outer.clone.workdir();
    let blob = git(outer, &["hash-object", "-w", ".gitignore"]);
    // The file is on disk with the bytes the outer checkout tracks, so the
    // outer checkout stays clean.
    std::fs::copy(outer.join(".gitignore"), nest.inner.join("tracked.json")).unwrap();
    nest.track_in_outer("100644", blob.trim(), "inner/tracked.json");
    nest.commit_inside("a.json");
    let (ok, boards) = nest.mac.round();
    assert!(!ok);
    assert_eq!(boards["inner"]["code"], "autosync::board::nested");
    assert_eq!(boards["outer"]["outcome"], "synced", "{boards:?}");
}

#[test]
fn a_submodule_at_the_ignored_folder_refuses_the_board_as_nested() {
    let nest = Nest::new("inner/\n");
    let head = nest.commit_inside("a.json");
    nest.track_in_outer("160000", &head, "inner");
    let (ok, boards) = nest.mac.round();
    assert!(!ok);
    assert_eq!(boards["inner"]["code"], "autosync::board::nested");
    assert_eq!(boards["outer"]["outcome"], "synced", "{boards:?}");
}

#[test]
fn a_board_outside_the_work_tree_its_parent_s_checkout_names_is_refused_as_nested() {
    // The parent directory's repository names another directory as its work
    // tree, so the board's path does not lie under the outer checkout.
    let mac = Mac::new();
    let shared = Shared::new();
    let parent = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let parent_path = parent.path();
    git(parent_path, &["init", "--quiet"]);
    let worktree = elsewhere.path().display().to_string();
    git(parent_path, &["config", "core.worktree", &worktree]);
    let board = parent_path.join("board");
    let remote = shared.remote.path();
    git(parent_path, &["clone", "--quiet", &remote, "board"]);
    let path = board.display().to_string();
    let arguments = [
        "autosync", "add", "--name", "team", "--path", &path, "--origin", &remote,
    ];
    assert_eq!(mac.run(&arguments).0, 0);
    let (_, boards) = mac.round();
    assert_eq!(
        boards["team"]["code"], "autosync::board::nested",
        "{boards:?}"
    );
}

#[test]
fn a_git_error_or_an_unexpected_exit_while_checking_the_outer_checkout_refuses_the_board_as_nested()
{
    for (command, code) in [
        ("check-ignore", 128),
        ("check-ignore", 2),
        ("ls-files", 128),
        ("ls-files", 1),
    ] {
        let nest = Nest::new("inner/\n");
        nest.failing_git(command, code);
        nest.commit_inside("a.json");
        let before = nest.inner_remote.head().unwrap().id;
        let (ok, boards) = nest.mac.round();
        assert!(!ok, "{command} {code}");
        assert_eq!(
            boards["inner"]["code"], "autosync::board::nested",
            "{command} {code}: {boards:?}"
        );
        assert_eq!(boards["outer"]["outcome"], "synced", "{command} {code}");
        assert_eq!(nest.inner_remote.head().unwrap().id, before);
    }
}

#[test]
fn a_missing_directory_is_refused_as_missing_and_does_not_stop_the_next_board() {
    let mac = Mac::new();
    let good = Shared::new();
    let gone = tempfile::tempdir().unwrap().path().join("gone");
    let origin = good.origin();
    let arguments = [
        "autosync",
        "add",
        "--name",
        "a-gone",
        "--path",
        gone.to_str().unwrap(),
        "--origin",
        &origin,
    ];
    assert_eq!(mac.run(&arguments).0, 0);
    mac.add("b-good", &good, &[&origin]);
    let new = good.commit(&[("notes/a.json", "{}")]);
    let (ok, boards) = mac.round();
    assert!(!ok);
    assert_eq!(boards["a-gone"]["code"], "autosync::board::missing");
    assert_eq!(boards["b-good"]["outcome"], "synced");
    assert_eq!(good.remote_head(), new);
}

#[test]
fn a_record_an_agent_puts_with_a_home_path_and_a_signature_syncs_its_board() {
    let mac = Mac::new();
    let shared = Shared::new();
    std::os::unix::fs::symlink(shared.clone.workdir(), mac.home.workdir().join("team")).unwrap();
    let record = json!({
        "$type": "autosync/board/v1",
        "path": "~/team",
        "origins": [shared.origin()],
        "signature": "-----BEGIN SSH SIGNATURE-----\nx\n-----END SSH SIGNATURE-----\n",
    });
    let directory = mac.personal.board.workdir().to_path_buf();
    let put = (mac.personal).run_in(
        &directory,
        &["put", "/autosync/boards/team"],
        &record.to_string(),
    );
    assert_eq!(put.code, 0, "{}", text(&put.stderr));
    let new = shared.commit(&[("notes/a.json", "{}")]);
    let (synced, boards) = mac.round();
    assert!(synced, "{boards:?}");
    assert_eq!(shared.remote_head(), new);
}

#[test]
fn a_record_that_fails_its_schema_is_refused_as_invalid_and_opens_a_task() {
    let mac = Mac::new();
    let directory = mac.personal.board.workdir().to_path_buf();
    mac.personal.board.write(
        "autosync/boards/team.json",
        Item::File(r#"{"$type": "autosync/board/v1", "path": "relative", "origins": []}"#),
    );
    let (ok, boards) = mac.round();
    assert!(!ok);
    assert_eq!(boards["team"]["outcome"], "invalid", "{boards:?}");
    assert_eq!(
        mac.tasks(),
        ["Board sync stopped for the team board on mac-a"]
    );
    let _ = directory;
}

#[test]
fn without_gitleaks_at_its_trusted_path_a_board_merges_and_pushes_nothing() {
    let (mut mac, shared) = team();
    // The real gitleaks stays on the PATH below, which autosync never reads.
    let missing = tempfile::tempdir().unwrap();
    mac.gitleaks = missing.path().join("gitleaks");
    let on_path = gitleaks();
    let path = format!(
        "{}:{}:/usr/bin:/bin",
        mac.bin.workdir().display(),
        on_path.parent().unwrap().display()
    );
    let theirs = shared
        .remote
        .commit(&[(".board/board.json", CONFIG), ("theirs.json", "{}")]);
    shared.commit(&[("notes/a.json", "{}")]);
    let output = mac.output_with(&["autosync", "run"], &path, &[], MACHINE);
    let shown = format!("{}{}", text(&output.stdout), text(&output.stderr));
    assert_eq!(output.code, 1, "{shown}");
    // Board cannot scan what the failed run printed without gitleaks, so
    // it prints the unshown refusal, naming the missing gitleaks, in place
    // of the report, and keeps the exit code.
    let missing = format!("no gitleaks is installed at {}", mac.gitleaks.display());
    assert_eq!(
        crate::tests::credential::unshown_reason(&output),
        Some(missing),
        "{shown}"
    );
    assert_eq!(shared.remote_head(), theirs);
    assert!(
        shared
            .clone
            .head()
            .unwrap()
            .files
            .contains_key("theirs.json")
    );
}

#[test]
fn a_conflict_moves_nothing_and_pushes_nothing() {
    let (mac, shared) = team();
    shared
        .remote
        .commit(&[(".board/board.json", CONFIG), ("notes/a.json", "1")]);
    let theirs = shared.remote_head();
    let mine = shared.commit(&[("notes/a.json", "2")]);
    let (_, boards) = mac.round();
    assert_eq!(boards["team"]["code"], "board::sync::conflicted");
    assert_eq!(boards["team"]["outcome"], "refused");
    assert_eq!(shared.clone.head().unwrap().id, mine);
    assert_eq!(shared.remote_head(), theirs);
}

#[test]
fn uncommitted_files_are_byte_identical_after_a_run() {
    let (mac, shared) = team();
    shared.commit(&[("notes/a.json", "{}")]);
    shared.clone.write("notes/draft.md", Item::File("draft\n"));
    shared
        .clone
        .write("notes/a.json", Item::File("{\"edited\": true}"));
    mac.round();
    let read = |path: &str| std::fs::read_to_string(shared.clone.workdir().join(path)).unwrap();
    assert_eq!(read("notes/draft.md"), "draft\n");
    assert_eq!(read("notes/a.json"), "{\"edited\": true}");
}

#[test]
fn a_board_on_another_branch_is_skipped_and_back_on_its_branch_syncs() {
    let (mac, shared) = team();
    let new = shared.commit(&[("notes/a.json", "{}")]);
    let before = shared.remote_head();
    shared
        .clone
        .write(".git/HEAD", Item::File("ref: refs/heads/other\n"));
    shared
        .clone
        .write(".git/refs/heads/other", Item::File(&format!("{new}\n")));
    let (_, boards) = mac.round();
    assert_eq!(boards["team"]["outcome"], "skipped");
    assert_eq!(boards["team"]["code"], "board::sync::other_branch");
    assert_eq!(shared.remote_head(), before);
    shared
        .clone
        .write(".git/HEAD", Item::File("ref: refs/heads/main\n"));
    assert!(mac.round().0);
    assert_eq!(shared.remote_head(), new);
}

/// A key held in an ssh agent reaches git's ssh through `SSH_AUTH_SOCK`,
/// so the guarded sync's fetch and the push both get it from Board's
/// environment, and a variable the capability does not name gets to
/// neither.
#[test]
fn the_fetch_and_the_push_get_ssh_auth_sock_and_no_variable_the_capability_does_not_name() {
    let (mac, shared) = team();
    let log = mac.bin.workdir().join("git.log");
    let script = format!(
        "#!/bin/sh\nprintf '%s sock=%s other=%s\\n' \"$*\" \"${{SSH_AUTH_SOCK-unset}}\" \"${{OTHER_SECRET-unset}}\" >> '{}'\nexec /usr/bin/git \"$@\"\n",
        log.display()
    );
    mac.bin.write("git", Item::Executable(&script));
    let new = shared.commit(&[("notes/a.json", "{}")]);
    let inherited = [
        ("SSH_AUTH_SOCK", "/tmp/agent.sock"),
        ("OTHER_SECRET", "kept"),
    ];
    let (code, report) = mac.run_with(&["autosync", "run"], &mac.path(), &inherited, MACHINE);
    assert_eq!(code, 0, "{report}");
    assert_eq!(shared.remote_head(), new);
    let ran = std::fs::read_to_string(log).unwrap();
    for verb in ["fetch", "push"] {
        let lines: Vec<&str> = (ran.lines())
            .filter(|line| line.split_whitespace().any(|word| word == verb))
            .collect();
        assert!(!lines.is_empty(), "no {verb} in {ran}");
        for line in lines {
            assert!(line.contains("sock=/tmp/agent.sock"), "{line}");
        }
    }
    for line in ran.lines() {
        assert!(line.contains("other=unset"), "{line}");
    }
}

#[test]
fn install_writes_a_plist_that_runs_the_board_on_path_and_uninstall_removes_it() {
    let mac = Mac::new();
    mac.stub("launchctl");
    // plutil prints or writes the JSON it is given, as plutil -convert xml1
    // would write its plist.
    let plutil = "#!/bin/sh\nif [ \"$4\" = - ]; then cat; else cat > \"$4\"; fi\n";
    mac.bin.write("plutil", Item::Executable(plutil));
    let (code, dry) = mac.run(&["autosync", "install", "--dry-run"]);
    assert_eq!(code, 0, "{dry}");
    let dry = &dry["data"]["output"];
    let plist = mac
        .home
        .workdir()
        .join("Library/LaunchAgents/board.autosync.plist");
    assert_eq!(dry["plist"], plist.display().to_string());
    assert_eq!(dry["loaded"], false);
    let written: Value = serde_json::from_str(dry["text"].as_str().unwrap()).unwrap();
    let arguments = written["ProgramArguments"].as_array().unwrap();
    assert_eq!(arguments.len(), 3, "{arguments:?}");
    assert_eq!(arguments[..2], [json!("/bin/sh"), json!("-c")]);
    let script = arguments[2].as_str().unwrap();
    assert!(script.starts_with("umask 077;"), "{script}");
    assert!(
        script.contains("exec board --personal call autosync.run >> \"$log\" 2>&1;"),
        "{script}"
    );
    assert!(
        script.ends_with("exec board --personal call autosync.run > /dev/null 2>&1"),
        "{script}"
    );
    assert_eq!(written["StartInterval"], 300);
    assert_eq!(written["EnvironmentVariables"]["PATH"], mac.path());
    assert!(!plist.exists());
    assert_eq!(mac.logged("launchctl"), Vec::<String>::new());
    let (code, installed) = mac.run(&["autosync", "install", "--interval", "600"]);
    assert_eq!(code, 0, "{installed}");
    let on_disk: Value = serde_json::from_str(&std::fs::read_to_string(&plist).unwrap()).unwrap();
    assert_eq!(on_disk["StartInterval"], 600);
    let logged = mac.logged("launchctl");
    assert_eq!(logged.len(), 2, "{logged:?}");
    assert!(logged[0].ends_with("/board.autosync"), "{logged:?}");
    assert_eq!(logged[1], plist.display().to_string());
    let (code, removed) = mac.run(&["autosync", "uninstall"]);
    assert_eq!(code, 0, "{removed}");
    assert!(!plist.exists());
    assert_eq!(mac.logged("launchctl").len(), 3);
}

/// The plist's `/bin/sh -c` script, as `install --dry-run` prints it.
fn log_script() -> String {
    let mac = Mac::new();
    let plutil = "#!/bin/sh\nif [ \"$4\" = - ]; then cat; else cat > \"$4\"; fi\n";
    mac.bin.write("plutil", Item::Executable(plutil));
    let (code, dry) = mac.run(&["autosync", "install", "--dry-run"]);
    assert_eq!(code, 0, "{dry}");
    let written: Value =
        serde_json::from_str(dry["data"]["output"]["text"].as_str().unwrap()).unwrap();
    written["ProgramArguments"][2].as_str().unwrap().to_owned()
}

/// Runs `script` as launchd would, with `home` as HOME and a stub `board`
/// first on PATH that prints `said` to stdout and to stderr and appends it
/// to `ran.log` in `bin`.
#[expect(
    clippy::disallowed_methods,
    reason = "the test runs the plist's script as launchd would"
)]
fn run_logged(script: &str, home: &Path, bin: &Scenario, said: &str) {
    let ran_log = bin.workdir().join("ran.log");
    let board = format!(
        "#!/bin/sh\necho '{said}' >> '{}'\necho '{said} out' \"$@\"\necho '{said} err' >&2\n",
        ran_log.display()
    );
    bin.write("board", Item::Executable(&board));
    let path = format!("{}:/usr/bin:/bin", bin.workdir().display());
    let ran = std::process::Command::new("/bin/sh")
        .args(["-c", script])
        .env_clear()
        .env("HOME", home)
        .env("PATH", path)
        .output()
        .unwrap();
    assert!(ran.status.success(), "{}", text(&ran.stderr));
}

#[test]
fn the_agent_s_script_appends_each_run_to_a_log_only_the_owner_can_read() {
    use std::os::unix::fs::PermissionsExt as _;
    let script = log_script();
    let home = Scenario::new();
    let bin = Scenario::new();
    run_logged(&script, home.workdir(), &bin, "first");
    run_logged(&script, home.workdir(), &bin, "second");
    let directory = home.workdir().join(".local/state/board/autosync");
    let log = directory.join("autosync.log");
    assert_eq!(
        std::fs::read_to_string(&log).unwrap(),
        "first out --personal call autosync.run\nfirst err\n\
         second out --personal call autosync.run\nsecond err\n"
    );
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&log), 0o600);
    for made in [
        ".local",
        ".local/state",
        ".local/state/board",
        ".local/state/board/autosync",
    ] {
        assert_eq!(mode(&home.workdir().join(made)), 0o700, "{made}");
    }
    assert!(!directory.join("autosync.log.1").exists());
}

#[test]
fn the_agent_s_script_moves_a_log_past_one_mebibyte_aside_and_starts_a_new_one() {
    let script = log_script();
    let home = Scenario::new();
    let bin = Scenario::new();
    let at_limit = "x".repeat(1024 * 1024);
    let log = ".local/state/board/autosync/autosync.log";
    home.write(log, Item::File(&at_limit));
    home.write(&format!("{log}.1"), Item::File("older\n"));
    run_logged(&script, home.workdir(), &bin, "first");
    let read = |path: &str| std::fs::read_to_string(home.workdir().join(path)).unwrap();
    // A log of exactly 1 MiB is not past it, so the run appends.
    let appended = read(log);
    assert!(appended.starts_with(&at_limit));
    assert!(
        appended.ends_with("first err\n"),
        "{}",
        &appended[at_limit.len()..]
    );
    assert_eq!(read(&format!("{log}.1")), "older\n");
    run_logged(&script, home.workdir(), &bin, "second");
    assert_eq!(read(&format!("{log}.1")), appended);
    assert_eq!(
        read(log),
        "second out --personal call autosync.run\nsecond err\n"
    );
}

#[test]
fn the_agent_s_script_still_runs_the_round_when_the_log_cannot_be_made_written_or_moved() {
    use std::os::unix::fs::PermissionsExt as _;
    let chmod = |path: &Path, mode: u32| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    let script = log_script();
    let folder = ".local/state/board/autosync";
    let log = ".local/state/board/autosync/autosync.log";
    let past_limit = "x".repeat(1024 * 1024 + 1);
    for case in [
        "a home autosync cannot write",
        "a log folder path that is a file",
        "a log autosync cannot write",
        "a log past 1 MiB in a folder autosync cannot write",
    ] {
        let home = Scenario::new();
        let bin = Scenario::new();
        let locked = match case {
            "a home autosync cannot write" => home.workdir().to_path_buf(),
            "a log folder path that is a file" => {
                home.write(folder, Item::File("not a folder\n"));
                home.workdir().to_path_buf()
            }
            "a log autosync cannot write" => {
                home.write(log, Item::File("older\n"));
                home.workdir().join(log)
            }
            _ => {
                home.write(log, Item::File(&past_limit));
                home.workdir().join(folder)
            }
        };
        let mode = if locked.is_file() { 0o400 } else { 0o500 };
        if case != "a log folder path that is a file" {
            chmod(&locked, mode);
        }
        run_logged(&script, home.workdir(), &bin, "ran");
        let ran = std::fs::read_to_string(bin.workdir().join("ran.log")).unwrap_or_default();
        // The temporary directories are removed only once they are writable.
        chmod(&locked, 0o700);
        assert_eq!(ran, "ran\n", "{case}");
    }
}
