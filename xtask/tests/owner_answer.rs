//! A pull request that changes a file `.github/owner-paths` names needs the
//! owner's approval, so its body must hold exactly one line
//! `Owner-answer: <id>`. The `owner answer` step of ci.yml's `supply-chain`
//! job reads the pull request and its files from GitHub, fetches the base
//! commit, and runs `bin/owner-answer` as the base holds it on the list as
//! the base holds it. These tests drive `bin/owner-answer` with invented
//! pull requests, and run the step's own shell with real git and a stand-in
//! for gh. They prove what the step refuses and admits; they do not prove
//! that GitHub serves the pull request to the job's token, which only a run
//! in CI shows, or that an id names a real answer, which the review checks.
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]
#![expect(
    clippy::unwrap_used,
    reason = "a test support function panics on a broken fixture, as a test does"
)]

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const ID: &str = "20260101T0000Z-0a1b";
const REPO: &str = "example.invalid/owner/repo";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Writes `text` to `name` under `dir`, making its folders, and marks it
/// executable when `executable` is set. Every fixture file goes through here.
fn write(dir: &Path, name: &str, text: &str, executable: bool) -> PathBuf {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    if executable {
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    path
}

/// A pull request as GitHub's API returns it, with `body` as given (`null`
/// for none) and `changed` files.
fn pull(body: Option<&str>, changed: usize, base: &str) -> String {
    serde_json::json!({ "body": body, "changed_files": changed, "base": { "sha": base } })
        .to_string()
}

/// One page of the files list: each pair a file name and the name it was
/// renamed from.
fn page(files: &[(&str, Option<&str>)]) -> String {
    let entries: Vec<_> = files
        .iter()
        .map(|(name, from)| match from {
            Some(from) => serde_json::json!({"filename": name, "previous_filename": from, "status": "renamed"}),
            None => serde_json::json!({"filename": name, "status": "modified"}),
        })
        .collect();
    serde_json::Value::Array(entries).to_string()
}

fn list() -> String {
    std::fs::read_to_string(root().join(".github/owner-paths")).unwrap()
}

/// Runs `bin/owner-answer` on a pull request with `body` that changes
/// `files`, against `list`, or with no list when it is `None`.
fn check(body: Option<&str>, files: &[(&str, Option<&str>)], list: Option<&str>) -> Output {
    let pages = page(files);
    check_raw(&pull(body, files.len(), "0"), &pages, list)
}

fn check_raw(pull: &str, files: &str, list: Option<&str>) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let mut command = Command::new(root().join("bin/owner-answer"));
    command
        .arg(write(dir.path(), "pull.json", pull, false))
        .arg(write(dir.path(), "files.json", files, false));
    if let Some(list) = list {
        command.arg(write(dir.path(), "owner-paths", list, false));
    }
    command.output().unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[track_caller]
fn refused(output: &Output, code: &str) {
    assert!(!output.status.success(), "{output:?}");
    let prefix = format!("{code}: ");
    assert!(
        stderr(output).lines().any(|line| line.starts_with(&prefix)),
        "{output:?}"
    );
}

#[track_caller]
fn admitted(output: &Output) {
    assert!(output.status.success(), "{output:?}");
}

fn answered(text: &str) -> String {
    format!("Changes the lint gate.\n\nOwner-answer: {ID}\n{text}")
}

#[test]
fn a_change_to_clippy_toml_without_an_owner_answer_line_is_refused_and_with_one_admitted() {
    let files = [("clippy.toml", None), ("README.md", None)];
    let output = check(Some("Changes the lint gate."), &files, Some(&list()));
    refused(&output, "owner_answer_missing");
    assert!(stderr(&output).contains("changes clippy.toml, which needs the owner's approval"));
    assert!(
        stderr(&output).contains("`Owner-answer: <id>`"),
        "{output:?}"
    );
    let output = check(Some(&answered("")), &files, Some(&list()));
    admitted(&output);
    assert!(stdout(&output).contains(ID), "{output:?}");
}

#[test]
fn two_owner_answer_lines_are_refused_and_one_admitted() {
    let files = [("deny.toml", None)];
    let body = answered(&format!("Owner-answer: {ID}\n"));
    refused(
        &check(Some(&body), &files, Some(&list())),
        "owner_answer_two_lines",
    );
    admitted(&check(Some(&answered("")), &files, Some(&list())));
}

#[test]
fn a_malformed_id_is_refused_without_printing_it_and_a_well_formed_one_admitted() {
    let files = [("crates/board-cli/src/config.rs", None)];
    for id in [
        "2026-01-01",
        "20260101T0000Z-0A1B",
        "20260101T0000Z-0a1b2",
        "/questions/x",
        "",
    ] {
        let body = format!("Owner-answer: {id}\n");
        let output = check(Some(&body), &files, Some(&list()));
        refused(&output, "owner_answer_bad_id");
        if !id.is_empty() {
            assert!(!stderr(&output).contains(id), "{output:?}");
        }
    }
    let body = format!("Owner-answer:{ID}\n");
    refused(
        &check(Some(&body), &files, Some(&list())),
        "owner_answer_bad_id",
    );
    let body = format!("Owner-answer: {ID} \n");
    refused(
        &check(Some(&body), &files, Some(&list())),
        "owner_answer_bad_id",
    );
    admitted(&check(Some(&answered("")), &files, Some(&list())));
}

#[test]
fn a_pull_request_that_changes_no_owner_path_needs_no_line() {
    let files = [
        ("README.md", None),
        ("crates/board-cli/src/main.rs", None),
        ("crates/x/deny.toml", None),
        ("clippy.toml.orig", None),
        ("notclippy.toml", None),
        ("docs/config.rs", None),
    ];
    let output = check(None, &files, Some(&list()));
    admitted(&output);
    assert!(stdout(&output).contains("changes no file"), "{output:?}");
    refused(
        &check(None, &[("deny.toml", None)], Some(&list())),
        "owner_answer_missing",
    );
}

#[test]
fn a_renamed_clippy_toml_counts_under_its_old_and_its_new_name() {
    for files in [
        [("crates/x/lints.toml", Some("clippy.toml"))],
        [("clippy.toml", Some("crates/x/lints.toml"))],
    ] {
        refused(
            &check(Some(""), &files, Some(&list())),
            "owner_answer_missing",
        );
        admitted(&check(Some(&answered("")), &files, Some(&list())));
    }
}

#[test]
fn a_clippy_toml_in_the_root_or_any_folder_is_an_owner_path() {
    for name in [
        "clippy.toml",
        ".clippy.toml",
        "crates/x/clippy.toml",
        "a/b/c/.clippy.toml",
    ] {
        let files = [(name, None)];
        let output = check(Some("No line."), &files, Some(&list()));
        refused(&output, "owner_answer_missing");
        assert!(
            stderr(&output).contains(&format!("changes {name},")),
            "{output:?}"
        );
        admitted(&check(Some(&answered("")), &files, Some(&list())));
    }
}

#[test]
fn the_list_names_every_owner_path_and_anchors_the_root_ones() {
    for name in [
        "clippy.toml",
        "deny.toml",
        ".deny.toml",
        ".cargo/deny.toml",
        "crates/board-cli/src/config.rs",
        ".github/owner-paths",
        "bin/owner-answer",
    ] {
        refused(
            &check(None, &[(name, None)], Some(&list())),
            "owner_answer_missing",
        );
    }
    for name in [
        "x/.deny.toml",
        "x/.cargo/deny.toml",
        "x/bin/owner-answer",
        "x/.github/owner-paths",
    ] {
        admitted(&check(None, &[(name, None)], Some(&list())));
    }
}

#[test]
fn the_list_reads_a_bare_name_in_any_folder_and_a_slash_from_the_root_only() {
    let list = "# a comment\r\n\nlints.toml\r\n/gate/deny.toml\n";
    for name in ["lints.toml", "a/lints.toml", "gate/deny.toml"] {
        refused(
            &check(None, &[(name, None)], Some(list)),
            "owner_answer_missing",
        );
    }
    for name in [
        "x/gate/deny.toml",
        "deny.toml",
        "# a comment",
        "lints.toml.bak",
    ] {
        admitted(&check(None, &[(name, None)], Some(list)));
    }
}

/// A list line with a slash that does not start with one would match no
/// file, so the list is refused rather than read as naming nothing. The
/// repository's own list must pass, or a pull request that breaks it fails
/// its tests before it can become the base of every later check.
#[test]
fn a_list_line_with_a_slash_not_at_its_start_is_refused_and_a_rooted_one_admitted() {
    let unrooted = "lints.toml\ncrates/x/clippy.toml\n";
    for name in ["crates/x/clippy.toml", "README.md"] {
        let output = check(None, &[(name, None)], Some(unrooted));
        refused(&output, "owner_answer_bad_list");
        assert!(
            stderr(&output).contains("crates/x/clippy.toml"),
            "{output:?}"
        );
    }
    let rooted = "lints.toml\n/crates/x/clippy.toml\n";
    refused(
        &check(None, &[("crates/x/clippy.toml", None)], Some(rooted)),
        "owner_answer_missing",
    );
    admitted(&check(None, &[("README.md", None)], Some(rooted)));
    admitted(&check(None, &[("README.md", None)], Some(&list())));
}

/// A Mac's file system ignores case, so clippy there reads `Clippy.toml` as
/// `clippy.toml`; the list matches names and paths in any case.
#[test]
fn an_owner_path_in_another_case_is_refused_and_another_file_admitted() {
    for name in [
        "crates/x/Clippy.toml",
        "CLIPPY.TOML",
        "DENY.toml",
        "Crates/Board-Cli/Src/Config.rs",
    ] {
        let output = check(None, &[(name, None)], Some(&list()));
        refused(&output, "owner_answer_missing");
        assert!(stderr(&output).contains(name), "{output:?}");
        admitted(&check(Some(&answered("")), &[(name, None)], Some(&list())));
    }
    for name in ["crates/x/Clippy.toml.bak", "x/DENY.toml"] {
        admitted(&check(None, &[(name, None)], Some(&list())));
    }
}

/// Every list line that is not blank or a comment is a path from the root,
/// `/seg/seg...`, or a bare file name, made of letters, digits, `.`, `_` and
/// `-`, with no `.` or `..` segment. Any other line would match no file, or
/// not the file it seems to name, so the list is refused.
#[test]
fn a_list_line_outside_the_strict_pattern_is_refused_and_a_strict_one_admitted() {
    for line in [
        " clippy.toml",
        "clippy.toml ",
        "clippy.toml\t",
        "\t/deny.toml",
        "/crates/../deny.toml",
        "/crates//deny.toml",
        "/deny.toml/",
        "/./deny.toml",
        "..",
        "/",
        "clippy toml",
        "clippy*.toml",
        " # a comment after a space",
    ] {
        let unstrict = format!("lints.toml\n{line}\n");
        let output = check(None, &[("README.md", None)], Some(&unstrict));
        refused(&output, "owner_answer_bad_list");
    }
    let strict =
        "# a comment, with spaces\r\n\r\nlints.toml\r\n.clippy.toml\n/crates/x_y/deny-2.toml\n";
    admitted(&check(None, &[("README.md", None)], Some(strict)));
    for name in ["lints.toml", "a/.clippy.toml", "crates/x_y/deny-2.toml"] {
        refused(
            &check(None, &[(name, None)], Some(strict)),
            "owner_answer_missing",
        );
    }
}

#[test]
fn an_unreadable_input_fails_closed_and_a_whole_one_is_judged() {
    let files = page(&[("README.md", None)]);
    let unreadable = [
        (pull(None, 2, "0"), files.clone()),
        (pull(None, 1, "0"), "not json".to_owned()),
        ("not json".to_owned(), files.clone()),
        (
            r#"{"body": 7, "changed_files": 1}"#.to_owned(),
            files.clone(),
        ),
        (r#"{"body": null}"#.to_owned(), files.clone()),
        (pull(None, 1, "0"), r#"[{"status": "modified"}]"#.to_owned()),
    ];
    for (pull, files) in unreadable {
        let output = check_raw(&pull, &files, Some(&list()));
        refused(&output, "owner_answer_unreadable");
        assert!(stderr(&output).contains("Rerun this job."), "{output:?}");
    }
    admitted(&check_raw(&pull(None, 1, "0"), &files, Some(&list())));
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(root().join("bin/owner-answer"))
        .arg(write(dir.path(), "pull.json", &pull(None, 1, "0"), false))
        .arg(write(dir.path(), "files.json", &files, false))
        .arg(dir.path().join("absent"))
        .output()
        .unwrap();
    refused(&output, "owner_answer_unreadable");
}

#[test]
fn the_files_of_every_page_are_counted() {
    let pages = format!(
        "{}\n{}",
        page(&[("README.md", None)]),
        page(&[("clippy.toml", None)])
    );
    let output = check_raw(&pull(None, 2, "0"), &pages, Some(&list()));
    refused(&output, "owner_answer_missing");
    admitted(&check_raw(
        &pull(Some(&answered("")), 2, "0"),
        &pages,
        Some(&list()),
    ));
}

#[test]
fn a_base_with_no_list_needs_no_line() {
    let output = check(None, &[("clippy.toml", None)], None);
    admitted(&output);
    assert!(
        stdout(&output).contains("no .github/owner-paths"),
        "{output:?}"
    );
    refused(
        &check(None, &[("clippy.toml", None)], Some(&list())),
        "owner_answer_missing",
    );
}

#[test]
fn a_crlf_body_is_read_as_lines_and_a_null_body_as_empty() {
    let files = [("clippy.toml", None)];
    let body = format!("Changes the lint gate.\r\n\r\nOwner-answer: {ID}\r\n");
    admitted(&check(Some(&body), &files, Some(&list())));
    let body = format!("Owner-answer: {ID}\r");
    admitted(&check(Some(&body), &files, Some(&list())));
    let body = "Changes the lint gate.\r\nNo answer.\r\n";
    refused(
        &check(Some(body), &files, Some(&list())),
        "owner_answer_missing",
    );
    refused(&check(None, &files, Some(&list())), "owner_answer_missing");
}

#[test]
fn a_file_name_is_printed_without_its_control_characters() {
    let files = [("a\n::error::b/clippy.toml", None)];
    let output = check(None, &files, Some(&list()));
    refused(&output, "owner_answer_missing");
    assert!(
        stderr(&output).contains("a?::error::b/clippy.toml"),
        "{output:?}"
    );
    assert_eq!(stderr(&output).lines().count(), 1, "{output:?}");
}

/// The lines of ci.yml's `owner answer` step, from its `- name:` line to the
/// next step or job.
fn step() -> Vec<String> {
    let ci = std::fs::read_to_string(root().join(".github/workflows/ci.yml")).unwrap();
    let mut found = Vec::new();
    for line in ci.lines() {
        if found.is_empty() {
            if line == "      - name: owner answer" {
                found.push(line.to_owned());
            }
        } else if line.starts_with("      - ")
            || (!line.trim().is_empty() && !line.starts_with("        "))
        {
            break;
        } else {
            found.push(line.to_owned());
        }
    }
    assert!(!found.is_empty(), "ci.yml has no `owner answer` step");
    found
}

/// The step's `run:` block, with its indent removed.
fn script() -> String {
    let step = step();
    let start = step
        .iter()
        .position(|line| line == "        run: |")
        .unwrap();
    let mut text = String::new();
    for line in &step[start + 1..] {
        text.push_str(line.strip_prefix("          ").unwrap_or(line.trim_start()));
        text.push('\n');
    }
    text
}

#[test]
fn the_step_runs_last_in_supply_chain_on_pull_requests_only_with_values_through_env() {
    let ci = std::fs::read_to_string(root().join(".github/workflows/ci.yml")).unwrap();
    let job = &ci[ci.find("\n  supply-chain:\n").unwrap()..];
    let job = &job[..job.find("\n  zizmor:").unwrap()];
    let last = job.rfind("\n      - ").unwrap();
    assert!(
        job[last..].starts_with("\n      - name: owner answer\n"),
        "{job}"
    );
    let step = step();
    for line in [
        "        if: github.event_name == 'pull_request'",
        "          GH_TOKEN: ${{ github.token }}",
        "          REPO: ${{ github.repository }}",
        "          NUMBER: ${{ github.event.pull_request.number }}",
    ] {
        assert!(
            step.iter().any(|written| written == line),
            "the step lacks `{line}`"
        );
    }
    assert!(
        !script().contains("${{"),
        "the step's shell expands an expression"
    );
}

/// A bare origin, a checkout whose `origin` it is, and a folder for the step.
struct Run {
    dir: tempfile::TempDir,
}

impl Run {
    fn new() -> Run {
        let run = Run {
            dir: tempfile::tempdir().unwrap(),
        };
        run.git(&["init", "--quiet", "--bare", "origin.git"], None);
        run.git(&["init", "--quiet", "checkout"], None);
        run.git(
            &["-C", "checkout", "remote", "add", "origin", "../origin.git"],
            None,
        );
        let checkout = run.dir.path().join("checkout");
        let script = std::fs::read_to_string(root().join("bin/owner-answer")).unwrap();
        write(&checkout, "bin/owner-answer", &script, true);
        run
    }

    fn git(&self, args: &[&str], index: Option<&Path>) -> String {
        let mut command = Command::new("git");
        command.current_dir(self.dir.path()).args(args);
        for (key, value) in [
            ("GIT_AUTHOR_NAME", "test"),
            ("GIT_AUTHOR_EMAIL", "test@example.invalid"),
            ("GIT_COMMITTER_NAME", "test"),
            ("GIT_COMMITTER_EMAIL", "test@example.invalid"),
        ] {
            command.env(key, value);
        }
        if let Some(index) = index {
            command
                .env("GIT_DIR", self.dir.path().join("origin.git"))
                .env("GIT_INDEX_FILE", index);
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    /// A commit in the origin that holds `files`, each a path, its text and
    /// whether it is executable.
    fn base(&self, files: &[(&str, &str, bool)]) -> String {
        let index = self.dir.path().join("index");
        let _ = std::fs::remove_file(&index);
        let blobs = self.dir.path().join("blobs");
        for (path, text, executable) in files {
            let file = write(&blobs, path, text, false);
            let blob = self.git(
                &[
                    "--git-dir",
                    "origin.git",
                    "hash-object",
                    "-w",
                    file.to_str().unwrap(),
                ],
                None,
            );
            let mode = if *executable { "100755" } else { "100644" };
            self.git(
                &[
                    "update-index",
                    "--add",
                    "--cacheinfo",
                    &format!("{mode},{blob},{path}"),
                ],
                Some(&index),
            );
        }
        let tree = self.git(&["write-tree"], Some(&index));
        let commit = self.git(
            &[
                "--git-dir",
                "origin.git",
                "commit-tree",
                "-m",
                "base",
                &tree,
            ],
            None,
        );
        self.git(
            &[
                "--git-dir",
                "origin.git",
                "update-ref",
                "refs/heads/main",
                &commit,
            ],
            None,
        );
        commit
    }

    /// Runs the step's shell as GitHub does, with a stand-in for gh that
    /// answers only the two reads the step makes.
    fn step(&self, pull: &str, files: &str) -> Output {
        let stub = self.dir.path().join("stub");
        write(&stub, "pull.json", pull, false);
        write(&stub, "files.json", files, false);
        write(
            &stub,
            "gh",
            "#!/bin/sh\n\
             if [ \"$*\" = \"api repos/$REPO/pulls/$NUMBER\" ]; then exec cat \"$STUB/pull.json\"; fi\n\
             if [ \"$*\" = \"api --paginate repos/$REPO/pulls/$NUMBER/files?per_page=100\" ]; then exec cat \"$STUB/files.json\"; fi\n\
             echo \"gh stand-in: unexpected arguments: $*\" >&2\nexit 64\n",
            true,
        );
        let step = write(self.dir.path(), "step.sh", &script(), false);
        let temp = self.dir.path().join("runner-temp");
        std::fs::create_dir_all(&temp).unwrap();
        let config = self.dir.path().join("gh-config");
        std::fs::create_dir_all(&config).unwrap();
        let path = format!("{}:{}", stub.display(), std::env::var("PATH").unwrap());
        Command::new("bash")
            .args(["--noprofile", "--norc", "-eo", "pipefail"])
            .arg(step)
            .current_dir(self.dir.path().join("checkout"))
            .env("PATH", path)
            .env("STUB", &stub)
            .env("RUNNER_TEMP", temp)
            .env("GH_CONFIG_DIR", config)
            .env("GH_TOKEN", "unused")
            .env_remove("GITHUB_TOKEN")
            .env("REPO", REPO)
            .env("NUMBER", "7")
            .output()
            .unwrap()
    }
}

const PASSING_SCRIPT: &str = "#!/bin/sh\necho \"the base's script ran\"\n";

#[test]
fn the_step_fails_closed_when_the_base_cannot_be_fetched_and_judges_a_fetched_one() {
    let run = Run::new();
    let base = run.base(&[(".github/owner-paths", &list(), false)]);
    let files = page(&[("clippy.toml", None)]);
    let absent = "1".repeat(40);
    let output = run.step(&pull(None, 1, &absent), &files);
    refused(&output, "owner_answer_unreadable");
    assert!(
        stderr(&output).contains("could not fetch the base commit"),
        "{output:?}"
    );
    refused(
        &run.step(&pull(None, 1, &base), &files),
        "owner_answer_missing",
    );
    admitted(&run.step(&pull(Some(&answered("")), 1, &base), &files));
    refused(
        &run.step(&pull(None, 1, "main"), &files),
        "owner_answer_unreadable",
    );
}

#[test]
fn the_step_runs_the_bases_script_and_the_checkouts_only_when_the_base_has_none() {
    let run = Run::new();
    let files = page(&[("clippy.toml", None)]);
    let base = run.base(&[
        (".github/owner-paths", &list(), false),
        ("bin/owner-answer", PASSING_SCRIPT, true),
    ]);
    let output = run.step(&pull(None, 1, &base), &files);
    admitted(&output);
    assert!(
        stdout(&output).contains("the base's script ran"),
        "{output:?}"
    );
    let base = run.base(&[(".github/owner-paths", &list(), false)]);
    refused(
        &run.step(&pull(None, 1, &base), &files),
        "owner_answer_missing",
    );
}

#[test]
fn the_step_passes_a_base_with_no_list_and_refuses_unreadable_reads() {
    let run = Run::new();
    let base = run.base(&[("README.md", "readme\n", false)]);
    let files = page(&[("clippy.toml", None)]);
    let output = run.step(&pull(None, 1, &base), &files);
    admitted(&output);
    assert!(
        stdout(&output).contains("no .github/owner-paths"),
        "{output:?}"
    );
    let base = run.base(&[(".github/owner-paths", &list(), false)]);
    refused(
        &run.step(&pull(None, 2, &base), &files),
        "owner_answer_unreadable",
    );
    refused(&run.step("not json", &files), "owner_answer_unreadable");
}
