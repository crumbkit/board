//! The example pre-push hook and gh wrapper the boundary plugin ships,
//! run as git and a shell run them: each calls the real `board` binary's
//! `boundary.check` in a personal board whose boundary covers
//! `github:octo/*` with a pattern file that holds `acme-\d{3}`.

use std::path::PathBuf;
use std::process::{Command, Output as Ran};

use super::*;

/// The scripts, as the repository ships them.
const PRE_PUSH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../plugins/boundary/examples/pre-push"
);
const GH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../plugins/boundary/examples/gh"
);
/// A stub gh, which records its arguments and stdin in the directory
/// HERE names.
const STUB_GH: &str = r#"#!/bin/sh
printf '%s\n' "$@" > 'HERE/gh-argv.txt'
cat > 'HERE/gh-stdin.txt'
"#;
/// A checkout's own pre-push hook, which records its arguments and stdin.
const OWN_HOOK: &str = r#"#!/bin/sh
printf '%s\n' "$@" > "$(git rev-parse --git-dir)/own-argv.txt"
cat > "$(git rev-parse --git-dir)/own-stdin.txt"
"#;
const ZERO: &str = "0000000000000000000000000000000000000000";

/// The personal board, a checkout of octo/widgets, a directory of programs
/// that holds `board` and the stub gh, and a home.
struct Machine {
    personal: Personal,
    checkout: Scenario,
    bin: Scenario,
    home: tempfile::TempDir,
    with_board: bool,
}

impl Machine {
    #[expect(
        clippy::disallowed_methods,
        reason = "the test writes the owner's pattern file, outside the board"
    )]
    fn new() -> Self {
        let personal = Personal::enabling(&["boundary"]);
        let home = tempfile::tempdir().unwrap();
        let patterns = home.path().join("octo.txt");
        std::fs::write(&patterns, "acme-\\d{3}\n").unwrap();
        let boundary = json!({
            "$type": "boundary/boundary/v2",
            "to": ["github:octo/*"],
            "says": "No client codes.",
            "patterns": patterns.display().to_string(),
        });
        personal.write("boundaries/octo.json", &boundary.to_string());
        let bin = Scenario::new();
        let stub = STUB_GH.replace("HERE", &bin.workdir().display().to_string());
        bin.write("gh", Item::Executable(&stub));
        std::os::unix::fs::symlink(crate::tests::help::binary(), bin.workdir().join("board"))
            .unwrap();
        let checkout = Scenario::new();
        let machine = Self {
            personal,
            checkout,
            bin,
            home,
            with_board: true,
        };
        machine.git(&[
            "remote",
            "add",
            "origin",
            "https://github.com/Octo/Widgets.git",
        ]);
        machine.commit("README", "hello\n", "Start", "a@example.com");
        machine
    }

    /// The `PATH` the scripts run with: `board` and gh, or only gh when
    /// the board is left out, then rg and jq, `/usr/bin` and `/bin`. rg
    /// and jq are linked into a directory of their own, so no other
    /// program beside them, such as an installed board, is found.
    #[expect(
        clippy::disallowed_methods,
        reason = "the test makes directories of the programs the scripts may find"
    )]
    fn path(&self) -> String {
        let link = |directory: &str, programs: &[(&str, PathBuf)]| {
            let directory = self.home.path().join(directory);
            if !directory.exists() {
                std::fs::create_dir(&directory).unwrap();
                for (name, program) in programs {
                    std::os::unix::fs::symlink(program, directory.join(name)).unwrap();
                }
            }
            directory.display().to_string()
        };
        let first = if self.with_board {
            self.bin.workdir().display().to_string()
        } else {
            link("only-gh", &[("gh", self.bin.workdir().join("gh"))])
        };
        let tools = link(
            "tools",
            &[("rg", super::rg()), ("jq", super::program("jq"))],
        );
        format!("{first}:{tools}:{PATH}")
    }

    /// `program` with `arguments` in the checkout, as a shell with this
    /// machine's `PATH` and the personal board's config runs it.
    #[expect(
        clippy::disallowed_methods,
        reason = "git and a shell run the example scripts as child processes"
    )]
    fn run(&self, program: &str, arguments: &[&str], stdin: &str) -> Ran {
        use std::io::Write as _;
        let mut child = Command::new(program)
            .args(arguments)
            .current_dir(self.checkout.workdir())
            .env_clear()
            .env("PATH", self.path())
            .env("HOME", self.home.path())
            .env("XDG_CONFIG_HOME", self.personal.xdg.workdir())
            .env("XDG_CACHE_HOME", self.home.path().join("cache"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    /// git in the checkout, which must succeed; what it printed.
    fn git(&self, arguments: &[&str]) -> String {
        let ran = self.run("git", arguments, "");
        assert!(ran.status.success(), "git {arguments:?}: {ran:?}");
        text(&ran.stdout).trim().to_owned()
    }

    /// Commits `file` holding `content` with `message` by `email`; its SHA.
    fn commit(&self, file: &str, content: &str, message: &str, email: &str) -> String {
        self.checkout.write(file, Item::File(content));
        self.git(&["add", "-A"]);
        let author = format!("user.email={email}");
        self.git(&["-c", "user.name=T", "-c", &author, "commit", "-qm", message]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// The hook, run as git runs it for a push of `local` over `remote`
    /// to `main` at `url`.
    fn push(&self, url: &str, local: &str, remote: &str) -> Ran {
        let line = format!("refs/heads/main {local} refs/heads/main {remote}\n");
        self.run(PRE_PUSH, &["origin", url], &line)
    }

    /// The commit the remote holds: the first one.
    fn base(&self) -> String {
        self.git(&["rev-list", "--max-parents=0", "HEAD"])
    }

    /// The stub gh's recorded arguments, or none when it did not run.
    fn gh_argv(&self) -> Option<Vec<String>> {
        let argv = std::fs::read_to_string(self.bin.workdir().join("gh-argv.txt")).ok()?;
        Some(argv.lines().map(str::to_owned).collect())
    }

    fn gh_stdin(&self) -> String {
        std::fs::read_to_string(self.bin.workdir().join("gh-stdin.txt")).unwrap()
    }
}

const GITHUB: &str = "https://github.com/octo/widgets.git";

#[test]
fn a_pushed_message_that_matches_refuses_and_its_clean_twin_passes() {
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Fix acme-123's bug", "a@example.com");
    let refused = machine.push(GITHUB, &head, &base);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let said = text(&refused.stderr);
    assert!(said.contains("boundary::check::failed"), "{said}");
    assert!(said.contains("acme-123"), "{said}");
    let clean = Machine::new();
    let base = clean.base();
    let head = clean.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
    let passed = clean.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn an_added_diff_line_that_matches_refuses_and_a_removed_one_passes() {
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("a.txt", "see acme-456\n", "Add a note", "a@example.com");
    let refused = machine.push(GITHUB, &head, &base);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(text(&refused.stderr).contains("acme-456"), "{refused:?}");
    let removed = machine.commit("a.txt", "see nothing\n", "Reword the note", "a@example.com");
    let passed = machine.push(GITHUB, &removed, &head);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn an_author_email_that_matches_refuses_and_a_clean_one_passes() {
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Add a file", "dev@acme-789.example");
    let refused = machine.push(GITHUB, &head, &base);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(text(&refused.stderr).contains("acme-789"), "{refused:?}");
    let clean = Machine::new();
    let base = clean.base();
    let head = clean.commit("a.txt", "fine\n", "Add a file", "dev@example.com");
    let passed = clean.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_new_branch_sends_what_no_remote_branch_has_and_a_ref_deletion_passes() {
    let machine = Machine::new();
    let head = machine.commit("a.txt", "fine\n", "Mention acme-321", "a@example.com");
    let refused = machine.push(GITHUB, &head, ZERO);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let deleted = machine.push(GITHUB, ZERO, &head);
    assert_eq!(deleted.status.code(), Some(0), "{deleted:?}");
}

#[test]
fn the_checkouts_own_hook_runs_with_gits_arguments_and_refs_and_its_exit_is_the_hooks() {
    let machine = Machine::new();
    machine
        .checkout
        .write(".git/hooks/pre-push", Item::Executable(OWN_HOOK));
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
    let passed = machine.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    let git = machine.checkout.workdir().join(".git");
    let argv = std::fs::read_to_string(git.join("own-argv.txt")).unwrap();
    assert_eq!(argv, format!("origin\n{GITHUB}\n"));
    let stdin = std::fs::read_to_string(git.join("own-stdin.txt")).unwrap();
    assert_eq!(
        stdin,
        format!("refs/heads/main {head} refs/heads/main {base}\n")
    );
    let failing = OWN_HOOK.replace("own-stdin.txt\"", "own-stdin.txt\"; exit 3");
    machine
        .checkout
        .write(".git/hooks/pre-push", Item::Executable(&failing));
    let failed = machine.push(GITHUB, &head, &base);
    assert_eq!(failed.status.code(), Some(3), "{failed:?}");
}

#[test]
fn a_push_to_another_host_is_not_checked_and_one_to_github_is() {
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Mention acme-111", "a@example.com");
    let elsewhere = machine.push("https://gitlab.example/octo/widgets.git", &head, &base);
    assert_eq!(elsewhere.status.code(), Some(0), "{elsewhere:?}");
    let github = machine.push("git@github.com:Octo/Widgets.git", &head, &base);
    assert_eq!(github.status.code(), Some(1), "{github:?}");
}

#[test]
fn without_board_on_path_the_hook_refuses_a_push_and_with_it_passes_one() {
    let mut machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
    machine.with_board = false;
    let refused = machine.push(GITHUB, &head, &base);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(
        text(&refused.stderr).contains("board is not on PATH"),
        "{refused:?}"
    );
    machine.with_board = true;
    let passed = machine.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_gh_body_that_matches_never_reaches_gh_and_a_clean_one_does_unchanged() {
    let machine = Machine::new();
    let refused = machine.run(
        GH,
        &["pr", "create", "--title", "Fix", "--body", "for acme-222"],
        "",
    );
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(text(&refused.stderr).contains("acme-222"), "{refused:?}");
    assert_eq!(machine.gh_argv(), None);
    let clean = ["pr", "create", "--title", "Fix", "--body", "for the team"];
    let passed = machine.run(GH, &clean, "");
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.gh_argv().unwrap(), clean);
}

#[test]
fn a_gh_body_on_stdin_is_checked_and_handed_on_and_a_matching_one_is_refused() {
    let machine = Machine::new();
    let arguments = [
        "issue",
        "create",
        "--repo",
        "Octo/Widgets",
        "--title",
        "T",
        "--body-file",
        "-",
    ];
    let refused = machine.run(GH, &arguments, "about acme-333\n");
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert_eq!(machine.gh_argv(), None);
    let passed = machine.run(GH, &arguments, "about the team\n");
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.gh_argv().unwrap(), arguments);
    assert_eq!(machine.gh_stdin(), "about the team\n");
}

#[test]
fn a_gh_api_write_is_checked_and_a_read_passes_through_unchecked() {
    let machine = Machine::new();
    let write = [
        "api",
        "repos/octo/widgets/issues/7/comments",
        "-f",
        "body=acme-444",
    ];
    let refused = machine.run(GH, &write, "");
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert_eq!(machine.gh_argv(), None);
    let read = ["api", "repos/octo/widgets/issues?q=acme-444"];
    let passed = machine.run(GH, &read, "");
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.gh_argv().unwrap(), read);
}

#[test]
fn gh_pr_view_passes_through_without_board_and_a_write_without_board_is_refused() {
    let mut machine = Machine::new();
    machine.with_board = false;
    let refused = machine.run(GH, &["pr", "comment", "7", "--body", "fine"], "");
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert_eq!(machine.gh_argv(), None);
    let view = ["pr", "view", "7"];
    let passed = machine.run(GH, &view, "");
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.gh_argv().unwrap(), view);
}
