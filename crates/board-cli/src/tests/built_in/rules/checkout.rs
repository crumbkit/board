//! `board --checkout call controls.check` from a linked worktree of a
//! mounted repository measures the branch committed there, and says which
//! commit it read; without the flag it measures the mount's pin
//! (crumbkit/board#127).

use super::*;

/// `count` words.
fn words(count: usize) -> String {
    vec!["word"; count].join(" ")
}

/// A board that enables controls, with a budget of 300 words on the mounted
/// repository's `docs/usage.md`, and a known boards file listing it.
/// `library` is mounted at `/repos/lib` at commit A, where usage.md holds
/// 294 words. Its linked worktree `linked` is at commit B, where the file
/// holds 326, and its main worktree is at a later commit C.
struct Checkout {
    board: Fixture,
    xdg: Scenario,
    library: Scenario,
    /// A plugins directory, empty until a test installs one.
    data: Scenario,
    linked: std::path::PathBuf,
    pinned: ObjectId,
    head: ObjectId,
}

impl Checkout {
    fn new() -> Self {
        let board = board();
        board.write(
            "controls/usage.json",
            &control(
                "Short usage.",
                &json!({
                    "paths": ["repos/lib/docs/usage.md"],
                    "rule": {"check": "budget", "unit": "words", "max": 300},
                }),
            ),
        );
        let library = Scenario::new();
        let pinned = library.commit(&[("docs/usage.md", &words(294))]);
        let head = library.commit(&[("docs/usage.md", &words(326))]);
        library.commit(&[("docs/usage.md", &words(400))]);
        mount(&board, "repos/lib.json", &library, pinned);
        // A linked worktree as `git worktree add --detach` lays it out.
        let linked = format!("{}/linked", library.path());
        let git_dir = format!("{}/.git/worktrees/linked", library.path());
        library
            .write(
                ".git/worktrees/linked/HEAD",
                Item::File(&format!("{head}\n")),
            )
            .write(".git/worktrees/linked/commondir", Item::File("../..\n"))
            .write(
                ".git/worktrees/linked/gitdir",
                Item::File(&format!("{linked}/.git\n")),
            )
            .write("linked/.git", Item::File(&format!("gitdir: {git_dir}\n")))
            .write("linked/docs/usage.md", Item::File(&words(326)));
        let xdg = Scenario::new();
        let known = json!({"boards": [board.board.path()]}).to_string();
        xdg.write("board/config.json", Item::File(&known));
        Self {
            board,
            xdg,
            library,
            data: Scenario::new(),
            linked: linked.into(),
            pinned,
            head,
        }
    }

    /// Runs `board --json` in `directory` with the known boards file, and
    /// the board's index cache unless `cold`.
    fn run_in(&self, directory: &Path, arguments: &[&str], cold: bool) -> Output {
        self.fed(directory, arguments, cold, "")
    }

    /// [`Self::run_in`] with `stdin` as standard input.
    fn fed(&self, directory: &Path, arguments: &[&str], cold: bool, stdin: &str) -> Output {
        let context = Context {
            start: directory.to_path_buf(),
            home: None,
            cache: (!cold).then(|| self.board.cache.path().to_path_buf()),
            plugins: Some(self.data.workdir().join("plugins")),
            boards: Some(self.xdg.workdir().join("board/config.json")),
            signer: None,
            allowed_signers: None,
            attention_allowed_signers: None,
            signed_rounds: None,
            environment: board_plugin::Environment {
                path: Some(PATH.into()),
                ..board_plugin::Environment::default()
            },
            complete: None,
            terminal: false,
            browser: None,
            binary: None,
            cursor: None,
            built_in: board_plugins::BUILT_IN,
        };
        let arguments = [BINARY_NAME, "--json"]
            .into_iter()
            .chain(arguments.iter().copied())
            .map(OsString::from);
        run(
            arguments,
            &context,
            &mut stdin.as_bytes(),
            &mut Ran::default(),
        )
    }

    /// `controls.check --path .` from the linked worktree, with `flags`
    /// before `call`.
    fn check(&self, flags: &[&str], cold: bool) -> Value {
        let arguments: Vec<&str> = (flags.iter().copied())
            .chain(["call", "rules.check", "--path", "."])
            .collect();
        let output = self.run_in(&self.linked, &arguments, cold);
        assert_eq!(output.code, 0, "{}", text(&output.stdout));
        json(&output)["data"]["output"].clone()
    }
}

/// The code of a refused run's `--json` failure.
fn refused_code(output: &Output) -> Value {
    assert_ne!(output.code, 0, "{}", text(&output.stdout));
    json(output)["code"].clone()
}

#[test]
fn with_checkout_the_check_measures_the_linked_worktrees_head_and_without_it_the_pin() {
    let checkout = Checkout::new();
    let branch = checkout.check(&["--checkout"], false);
    assert_eq!(branch["passed"], false, "{branch}");
    assert_eq!(branch["measured"][0]["used"], 326);
    assert_eq!(
        branch["read"],
        json!([{"mount": "/repos/lib", "commit": checkout.head.to_string()}])
    );
    let pin = checkout.check(&[], false);
    assert_eq!(pin["passed"], true, "{pin}");
    assert_eq!(pin["measured"][0]["used"], 294);
    assert_eq!(
        pin["read"],
        json!([{"mount": "/repos/lib", "commit": checkout.pinned.to_string()}])
    );
    let pointer = checkout.board.read("repos/lib.json");
    assert!(pointer.contains(&checkout.pinned.to_string()), "{pointer}");
}

#[test]
fn a_plain_check_after_a_checkout_one_reads_the_pin_from_a_warm_index_as_from_a_cold_one() {
    let checkout = Checkout::new();
    checkout.check(&["--checkout"], false);
    let warm = checkout.check(&[], false);
    assert_eq!(warm["measured"][0]["used"], 294);
    assert_eq!(warm, checkout.check(&[], true));
    let again = checkout.check(&["--checkout"], false);
    assert_eq!(again, checkout.check(&["--checkout"], true));
}

#[test]
fn checkout_from_the_boards_own_tree_is_refused_and_from_the_mounted_checkout_is_admitted() {
    let checkout = Checkout::new();
    let arguments = ["--checkout", "call", "rules.check", "--path", "/"];
    let own = checkout.run_in(checkout.board.board.workdir(), &arguments, false);
    assert_eq!(refused_code(&own), "board::cli::usage");
    let hint = json(&own)["recovery"]["text"].to_string();
    assert!(
        hint.contains("from a checkout of a repository a known board mounts"),
        "{hint}"
    );
    let mounted = checkout.run_in(&checkout.linked, &arguments, false);
    assert_eq!(mounted.code, 0, "{}", text(&mounted.stdout));
}

#[test]
fn checkout_from_a_separate_clone_is_refused_and_from_the_mounted_repository_is_admitted() {
    let checkout = Checkout::new();
    let arguments = ["--checkout", "get", "/repos/lib/docs/usage.md"];
    // A clone with the same origin is matched by origin, not as the mount.
    let origin = "https://example.com/acme/lib.git";
    checkout.library.write(
        ".git/config",
        Item::Appended(&format!("[remote \"origin\"]\n\turl = {origin}\n")),
    );
    let clone = Scenario::new();
    clone.commit(&[("docs/usage.md", "x")]);
    clone.write(
        ".git/config",
        Item::Appended(&format!("[remote \"origin\"]\n\turl = {origin}\n")),
    );
    let separate = checkout.run_in(clone.workdir(), &arguments, false);
    assert_eq!(refused_code(&separate), "board::cli::usage");
    let own = checkout.run_in(checkout.library.workdir(), &arguments, false);
    assert_eq!(own.code, 0, "{}", text(&own.stdout));
}

#[test]
fn checkout_with_put_is_refused_and_the_same_put_without_it_is_admitted() {
    let checkout = Checkout::new();
    let record = control("R.", &json!({}));
    let put = |flags: &[&str]| {
        let arguments: Vec<&str> = (flags.iter().copied())
            .chain(["put", "/controls/new"])
            .collect();
        checkout.fed(&checkout.linked, &arguments, false, &record)
    };
    assert_eq!(refused_code(&put(&["--checkout"])), "board::cli::usage");
    let admitted = put(&[]);
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stdout));
}

#[test]
fn checkout_with_personal_is_refused_and_checkout_alone_is_admitted() {
    let checkout = Checkout::new();
    let both = checkout.run_in(
        &checkout.linked,
        &["--checkout", "--personal", "ls", "."],
        false,
    );
    assert_eq!(both.code, 2, "{}", text(&both.stdout));
    assert_eq!(refused_code(&both), "board::cli::usage");
    let alone = checkout.run_in(&checkout.linked, &["--checkout", "ls", "."], false);
    assert_eq!(alone.code, 0, "{}", text(&alone.stdout));
}

#[test]
fn checkout_with_two_pointers_mounting_the_repository_is_refused_and_with_one_is_admitted() {
    let checkout = Checkout::new();
    let arguments = ["--checkout", "ls", "."];
    let one = checkout.run_in(&checkout.linked, &arguments, false);
    assert_eq!(one.code, 0, "{}", text(&one.stdout));
    mount(
        &checkout.board,
        "repos/again.json",
        &checkout.library,
        checkout.pinned,
    );
    let two = checkout.run_in(&checkout.linked, &arguments, false);
    assert_eq!(refused_code(&two), "board::config::ambiguous");
    // Both places are in one board, so the hint does not send the person to
    // --board, which chooses among boards.
    let hint = json(&two)["recovery"]["text"].to_string();
    assert!(!hint.contains("--board"), "{hint}");
    assert!(
        hint.contains("leave one mount or repo record of this repository in the board listed"),
        "{hint}"
    );
}

#[test]
fn checkout_whose_head_names_no_commit_is_refused_and_one_at_a_commit_is_admitted() {
    let checkout = Checkout::new();
    let arguments = ["--checkout", "ls", "."];
    let at_commit = checkout.run_in(&checkout.linked, &arguments, false);
    assert_eq!(at_commit.code, 0, "{}", text(&at_commit.stdout));
    checkout.library.write(
        ".git/worktrees/linked/HEAD",
        Item::File("ref: refs/heads/unborn\n"),
    );
    let unborn = checkout.run_in(&checkout.linked, &arguments, false);
    assert_eq!(refused_code(&unborn), "board::cli::usage");
    let message = json(&unborn)["message"].to_string();
    assert!(message.contains("HEAD that names no commit"), "{message}");
}

#[test]
fn checkout_with_a_process_plugin_is_refused_and_the_same_call_without_it_is_admitted() {
    let checkout = Checkout::new();
    crate::tests::plugins::install(
        &checkout.data,
        "errands",
        &crate::tests::plugins::answering(crate::tests::plugins::RESULT, 0),
    );
    let mut config: Value =
        serde_json::from_str(&checkout.board.read(".board/board.json")).unwrap();
    config["plugins"]
        .as_array_mut()
        .unwrap()
        .push(json!("errands"));
    checkout
        .board
        .write(".board/board.json", &config.to_string());
    let call = |flags: &[&str]| {
        let arguments: Vec<&str> = (flags.iter().copied())
            .chain(["call", "errands.due"])
            .collect();
        checkout.fed(&checkout.linked, &arguments, false, "{}")
    };
    let admitted = call(&[]);
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stdout));
    let refused = call(&["--checkout"]);
    assert_eq!(refused_code(&refused), "board::cli::usage");
    let hint = json(&refused)["recovery"]["text"].to_string();
    assert!(hint.contains("built-in"), "{hint}");
    let admitted = call(&[]);
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stdout));
}

#[test]
fn checkout_with_init_answer_serve_or_ui_is_refused_and_each_without_it_is_admitted() {
    let checkout = Checkout::new();
    let id = "0".repeat(64);
    let refused: [&[&str]; 4] = [
        &["init"],
        &["answer", &id, "refuse"],
        &["serve"],
        &["ui", "kinds"],
    ];
    for command in refused {
        let arguments: Vec<&str> = std::iter::once("--checkout")
            .chain(command.iter().copied())
            .collect();
        let output = checkout.run_in(&checkout.linked, &arguments, false);
        assert_eq!(refused_code(&output), "board::cli::usage", "{command:?}");
        let hint = json(&output)["recovery"]["text"].to_string();
        assert!(hint.contains("without --checkout"), "{command:?}: {hint}");
    }
    let kinds = checkout.run_in(&checkout.linked, &["ui", "kinds"], false);
    assert_eq!(kinds.code, 0, "{}", text(&kinds.stdout));
    let fresh = Scenario::new();
    fresh.commit(&[("README.md", "x")]);
    let init = checkout.run_in(fresh.workdir(), &["init"], false);
    assert_eq!(init.code, 0, "{}", text(&init.stdout));
    let alone = checkout.run_in(&checkout.linked, &["--checkout", "ls", "."], false);
    assert_eq!(alone.code, 0, "{}", text(&alone.stdout));
}

/// The `checkout` a check without `--checkout` carries when the checkout
/// it ran from is at `head` and the pin is `read`; `uncommitted` appears
/// only when `head` is `read`.
fn unmeasured(read: ObjectId, head: ObjectId, note: &str) -> Value {
    let mut entry = json!({
        "mount": "/repos/lib",
        "read": read.to_string(),
        "head": head.to_string(),
        "run": "board --checkout rules check --path /repos/lib",
        "note": note,
    });
    if read == head {
        entry["uncommitted"] = json!(true);
    }
    entry
}

#[test]
fn a_check_from_a_checkout_off_the_pin_names_both_commits_and_the_command_and_with_checkout_it_does_not()
 {
    let checkout = Checkout::new();
    let pin = checkout.check(&[], false);
    assert_eq!(pin["passed"], true, "{pin}");
    let note = format!(
        "This check read /repos/lib at {}, the commit its pointer pins, but the checkout Board ran from has HEAD at {}, so the checkout's files were not measured. The command in `run` measures the checkout's HEAD; it does not read uncommitted edits.",
        checkout.pinned, checkout.head
    );
    assert_eq!(
        pin["checkout"],
        unmeasured(checkout.pinned, checkout.head, &note)
    );
    let branch = checkout.check(&["--checkout"], false);
    assert_eq!(branch.get("checkout"), None, "{branch}");
}

#[test]
fn a_check_from_a_checkout_at_the_pin_carries_no_checkout_and_with_uncommitted_edits_it_does() {
    let checkout = Checkout::new();
    checkout
        .library
        .write(
            ".git/worktrees/linked/HEAD",
            Item::File(&format!("{}\n", checkout.pinned)),
        )
        .write("linked/docs/usage.md", Item::File(&words(294)));
    let clean = checkout.check(&[], false);
    assert_eq!(clean.get("checkout"), None, "{clean}");
    checkout
        .library
        .write("linked/docs/usage.md", Item::File(&words(310)));
    let edited = checkout.check(&[], false);
    let note = format!(
        "This check read /repos/lib at {}, the commit its pointer pins, which is the checkout's HEAD, so it measured the checkout's last commit. The checkout has uncommitted changes to tracked files, which no check reads; commit them, then run the command in `run`.",
        checkout.pinned
    );
    assert_eq!(
        edited["checkout"],
        unmeasured(checkout.pinned, checkout.pinned, &note)
    );
}

#[test]
fn a_check_from_the_boards_own_tree_carries_no_checkout_and_from_a_checkout_off_the_pin_it_does() {
    let checkout = Checkout::new();
    let arguments = ["call", "rules.check", "--path", "/repos/lib"];
    let own = checkout.run_in(checkout.board.board.workdir(), &arguments, false);
    assert_eq!(own.code, 0, "{}", text(&own.stdout));
    let own = json(&own)["data"]["output"].clone();
    assert_eq!(own.get("checkout"), None, "{own}");
    let linked = checkout.run_in(&checkout.linked, &arguments, false);
    let linked = json(&linked)["data"]["output"].clone();
    assert_eq!(linked["checkout"]["head"], checkout.head.to_string());
}

#[test]
fn a_check_of_a_path_outside_the_mount_carries_no_checkout_and_of_the_mount_it_does() {
    let checkout = Checkout::new();
    checkout.board.write("docs/notes.md", "notes");
    let output = |path: &str| {
        let arguments = ["call", "rules.check", "--path", path];
        let ran = checkout.run_in(&checkout.linked, &arguments, false);
        assert_eq!(ran.code, 0, "{}", text(&ran.stdout));
        json(&ran)["data"]["output"].clone()
    };
    let outside = output("/controls");
    assert_eq!(outside.get("checkout"), None, "{outside}");
    let mounted = output("/repos/lib");
    assert_eq!(mounted["checkout"]["head"], checkout.head.to_string());
}

impl Checkout {
    /// A second board, which mounts the same repository at the same pin
    /// with a budget of `max` words on `docs/usage.md`, listed beside the
    /// first in the known boards file.
    fn second(&self, max: usize) -> Fixture {
        let other = board();
        other.write(
            "controls/usage.json",
            &control(
                "Short usage.",
                &json!({
                    "paths": ["repos/lib/docs/usage.md"],
                    "rule": {"check": "budget", "unit": "words", "max": max},
                }),
            ),
        );
        mount(&other, "repos/lib.json", &self.library, self.pinned);
        let both = [self.board.board.path(), other.board.path()];
        let known = json!({ "boards": both }).to_string();
        self.xdg.write("board/config.json", Item::File(&known));
        other
    }
}

#[test]
fn checkout_from_a_boards_own_tree_that_a_known_board_mounts_reads_the_mount_at_its_head() {
    let checkout = Checkout::new();
    // The linked worktree is itself a board's tree, as a clone of a board is.
    checkout.library.write(
        "linked/.board/board.json",
        Item::File(r#"{"$type": "board/config/v1"}"#),
    );
    let branch = checkout.check(&["--checkout"], false);
    assert_eq!(branch["passed"], false, "{branch}");
    assert_eq!(branch["measured"][0]["used"], 326);
    assert_eq!(
        branch["read"],
        json!([{"mount": "/repos/lib", "commit": checkout.head.to_string()}])
    );
    // Without --checkout the run opens that board's own tree.
    let arguments = ["ls", "/"];
    let own = checkout.run_in(&checkout.linked, &arguments, false);
    assert_eq!(own.code, 0, "{}", text(&own.stdout));
    let opened = json(&own)["summary"]["location"]["repository"].clone();
    let linked = checkout.linked.canonicalize().unwrap();
    assert_eq!(opened, json!(linked.display().to_string()));
}

#[test]
fn checkout_from_a_clone_two_known_boards_mount_is_ambiguous_and_board_chooses_one() {
    let checkout = Checkout::new();
    let other = checkout.second(400);
    let arguments = ["--checkout", "call", "rules.check", "--path", "."];
    let both = checkout.run_in(&checkout.linked, &arguments, false);
    assert_eq!(refused_code(&both), "board::config::ambiguous");
    let hint = json(&both)["recovery"]["text"].to_string();
    assert!(hint.contains("board --board <dir>"), "{hint}");
    let first = checkout.board.board.path();
    let one = checkout.check(&["--checkout", "--board", &first], false);
    assert_eq!(one["passed"], false, "{one}");
    assert_eq!(one["measured"][0]["used"], 326);
    let second = other.board.path();
    let two = checkout.check(&["--checkout", "--board", &second], false);
    assert_eq!(two["passed"], true, "{two}");
    assert_eq!(two["measured"][0]["used"], 326);
    let pinned = checkout.check(&["--board", &second], false);
    assert_eq!(pinned["measured"][0]["used"], 294);
}

#[test]
fn board_naming_a_directory_that_is_no_board_is_refused_and_a_boards_root_is_admitted() {
    let checkout = Checkout::new();
    let nowhere = checkout.library.path();
    let refused = checkout.run_in(&checkout.linked, &["--board", &nowhere, "ls", "."], false);
    assert_eq!(refused_code(&refused), "board::config::not_found");
    let message = json(&refused)["message"].to_string();
    assert!(message.contains(&nowhere), "{message}");
    let root = checkout.board.board.path();
    let admitted = checkout.run_in(&checkout.linked, &["--board", &root, "ls", "."], false);
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stdout));
}

#[test]
fn board_with_personal_is_refused_and_board_alone_is_admitted() {
    let checkout = Checkout::new();
    let root = checkout.board.board.path();
    let both = checkout.run_in(
        &checkout.linked,
        &["--board", &root, "--personal", "ls", "."],
        false,
    );
    assert_eq!(both.code, 2, "{}", text(&both.stdout));
    assert_eq!(refused_code(&both), "board::cli::usage");
    let alone = checkout.run_in(&checkout.linked, &["--board", &root, "ls", "."], false);
    assert_eq!(alone.code, 0, "{}", text(&alone.stdout));
}

#[test]
fn board_with_init_or_answer_is_refused_and_each_without_it_is_admitted() {
    let checkout = Checkout::new();
    let root = checkout.board.board.path();
    let fresh = Scenario::new();
    fresh.commit(&[("README.md", "x")]);
    let refused = checkout.run_in(fresh.workdir(), &["--board", &root, "init"], false);
    assert_eq!(refused_code(&refused), "board::cli::usage");
    let hint = json(&refused)["recovery"]["text"].to_string();
    assert!(hint.contains("without --board"), "{hint}");
    assert!(!fresh.workdir().join(".board").exists());
    let init = checkout.run_in(fresh.workdir(), &["init"], false);
    assert_eq!(init.code, 0, "{}", text(&init.stdout));
    let id = "0".repeat(64);
    let answer = ["answer", id.as_str(), "refuse"];
    let with: Vec<&str> = ["--board", root.as_str()]
        .into_iter()
        .chain(answer)
        .collect();
    let refused = checkout.run_in(&checkout.linked, &with, false);
    assert_eq!(refused_code(&refused), "board::cli::usage");
    let hint = json(&refused)["recovery"]["text"].to_string();
    assert!(hint.contains("without --board"), "{hint}");
    let without = checkout.run_in(&checkout.linked, &answer, false);
    assert_ne!(
        json(&without)["code"],
        "board::cli::usage",
        "{}",
        text(&without.stdout)
    );
}

#[test]
fn a_relative_board_is_read_from_the_start_directory_and_not_from_the_c_directory() {
    let checkout = Checkout::new();
    let root = checkout.board.board.workdir();
    let (parent, name) = (root.parent().unwrap(), root.file_name().unwrap());
    let name = name.to_str().unwrap();
    let from_start = ["-C", name, "--board", name, "ls", "/"];
    let admitted = checkout.run_in(parent, &from_start, false);
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stdout));
    // `.` is the start directory, which is no board, though -C is one.
    let dot = checkout.run_in(parent, &["-C", name, "--board", ".", "ls", "/"], false);
    assert_eq!(refused_code(&dot), "board::config::not_found");
    let message = json(&dot)["message"].as_str().unwrap().to_owned();
    let named = format!("--board names {}, which", parent.display());
    assert!(message.contains(&named), "{message}");
}
