//! docs/guide/check-in-ci.md works as written against the `board` this
//! commit builds. Its setup blocks, run in order in a fresh repository, make
//! a board whose decision names a file. The check step of its workflow, run
//! in a shallow, detached clone with an empty home, as a GitHub runner has,
//! passes, and fails once the file is deleted, printing the output the page
//! shows. The install step needs the network, so these tests read its text
//! and do not run it.
#![cfg(test)]
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

/// The page these tests run.
const PAGE: &str = "docs/guide/check-in-ci.md";

/// The file the page's decision names, from the repository's root.
const NAMED: &str = "src/pay.rs";

/// The name of the workflow step that runs the check.
const CHECK_STEP: &str = "Check the decisions";

/// A file of the repository, read from its root.
fn read(name: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// The number of `#` that open a Markdown heading line, if it is one.
fn heading_level(line: &str) -> Option<usize> {
    let level = line.chars().take_while(|c| *c == '#').count();
    (level > 0 && line[level..].starts_with(' ')).then_some(level)
}

/// The bodies of the fenced blocks under `heading`, up to the next heading of
/// the same or a higher level, in order. Every block there must be tagged
/// `tag`, so that none goes untested.
fn fenced(page: &str, heading: &str, tag: &str) -> Vec<String> {
    let level = heading_level(heading).unwrap();
    let mut lines = page.lines().skip_while(|line| *line != heading).skip(1);
    let mut found = Vec::new();
    while let Some(line) = lines.next() {
        if heading_level(line).is_some_and(|other| other <= level) {
            break;
        }
        if let Some(other) = line.strip_prefix("```") {
            assert_eq!(other, tag, "a block under {heading} is tagged {other:?}");
            let body: Vec<&str> = lines.by_ref().take_while(|line| *line != "```").collect();
            found.push(body.join("\n"));
        }
    }
    assert!(!found.is_empty(), "no {tag} block under {heading}");
    found
}

/// The page's one workflow block.
fn workflow() -> String {
    let blocks = fenced(&read(PAGE), "## Add the workflow", "yaml");
    assert_eq!(blocks.len(), 1, "the workflow is not one block");
    blocks.into_iter().next().unwrap()
}

/// The single-line `run:` of the workflow step named `name`.
fn step_run(workflow: &str, name: &str) -> String {
    let mut lines = workflow
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != format!("- name: {name}"))
        .skip(1);
    let run = lines
        .next()
        .and_then(|line| line.strip_prefix("run: "))
        .unwrap_or_else(|| panic!("no one-line run under the step {name:?}\n{workflow}"));
    assert_ne!(run, "|", "the step {name:?} runs more than one line");
    run.to_owned()
}

/// The value the workflow's `env` gives `key`.
fn env_value(workflow: &str, key: &str) -> String {
    let prefix = format!("{key}: ");
    workflow
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix(&prefix))
        .unwrap_or_else(|| panic!("no {key}\n{workflow}"))
        .to_owned()
}

/// Asserts `version` has the form `<major>.<minor>.<patch>`.
fn assert_version(version: &str) {
    let parts: Vec<&str> = version.split('.').collect();
    assert_eq!(parts.len(), 3, "{version}");
    assert!(
        parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())),
        "{version}"
    );
}

/// Asserts `sum` is 64 lowercase hex digits.
fn assert_sha256(sum: &str) {
    assert_eq!(sum.len(), 64, "{sum}");
    assert!(
        sum.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "{sum}"
    );
}

/// The names of the workflow's steps that have one, in order.
fn step_names(workflow: &str) -> Vec<String> {
    workflow
        .lines()
        .filter_map(|line| line.trim().strip_prefix("- name: "))
        .map(str::to_owned)
        .collect()
}

/// The lines of the step named `name`, after its `- name:` line, up to the
/// next step or the end of the workflow.
fn step_lines(workflow: &str, name: &str) -> Vec<String> {
    let mut lines = workflow
        .lines()
        .skip_while(|line| line.trim() != format!("- name: {name}"));
    let start = lines
        .next()
        .unwrap_or_else(|| panic!("no step {name:?}\n{workflow}"));
    let indent = start.len() - start.trim_start().len();
    lines
        .take_while(|line| {
            let own = line.len() - line.trim_start().len();
            line.trim().is_empty() || own > indent
        })
        .map(str::to_owned)
        .collect()
}

/// The gitleaks version `bin/install-gitleaks` builds for Board's CI.
fn ci_gitleaks_version() -> String {
    read("bin/install-gitleaks")
        .lines()
        .find_map(|line| line.strip_prefix("version="))
        .expect("bin/install-gitleaks sets no version=")
        .to_owned()
}

/// The directory a workflow's `tar -xzf ... -C <dir> gitleaks` line extracts
/// gitleaks into.
fn gitleaks_dir(lines: &[String]) -> String {
    let tar = lines
        .iter()
        .find(|line| line.contains("tar -xzf") && line.trim_end().ends_with(" gitleaks"))
        .unwrap_or_else(|| panic!("no tar line extracts gitleaks\n{}", lines.join("\n")));
    let words: Vec<&str> = tar.split_whitespace().collect();
    let at = words
        .iter()
        .position(|word| *word == "-C")
        .unwrap_or_else(|| panic!("the tar line names no -C\n{tar}"));
    words
        .get(at + 1)
        .unwrap_or_else(|| panic!("-C ends the tar line\n{tar}"))
        .to_string()
}

/// A fresh home. With `identity`, its git config names a person, as the
/// owner's machine does; without, it is empty, as a GitHub runner's is.
fn home(identity: bool) -> TempDir {
    let home = tempfile::tempdir().unwrap();
    if identity {
        let config = "[user]\n\tname = Ana Example\n\temail = ana@example.com\n";
        std::fs::write(home.path().join(".gitconfig"), config).unwrap();
    }
    home
}

/// The directory that holds the built `board`.
fn bin() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_board"))
        .parent()
        .unwrap()
        .to_owned()
}

/// Runs `script` with `sh -e` in `dir`, with only `home`'s settings.
fn sh(home: &Path, dir: &Path, script: &str) -> Output {
    Command::new("sh")
        .args(["-e", "-c", script])
        .current_dir(dir)
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("PATH", format!("{}:/usr/bin:/bin", bin().display()))
        .output()
        .unwrap()
}

/// What a run printed, stdout then stderr.
fn said(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// Runs `script` and asserts it exits 0.
fn run(home: &Path, dir: &Path, script: &str) -> Output {
    let output = sh(home, dir, script);
    assert!(
        output.status.success(),
        "{script}\nexited {}\n{}",
        output.status,
        said(&output)
    );
    output
}

/// The first `/decisions/<id>` path in `text`.
fn decision_path(text: &str) -> Option<String> {
    let start = text.find("/decisions/")?;
    let path: String = text[start..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_'))
        .collect();
    (path.len() > "/decisions/".len()).then_some(path)
}

/// `text` with every decision id replaced by `<id>`.
fn without_ids(text: &str) -> String {
    let mut rest = text;
    let mut out = String::new();
    while let Some(path) = decision_path(rest) {
        let at = rest.find(&path).unwrap();
        out.push_str(&rest[..at]);
        out.push_str("/decisions/<id>");
        rest = &rest[at + path.len()..];
    }
    out.push_str(rest);
    out
}

/// A repository with the board the page's setup blocks make, and the path of
/// the decision they recorded.
struct Repository {
    home: TempDir,
    decision: String,
}

impl Repository {
    fn root(&self) -> PathBuf {
        self.home.path().join("repo")
    }
}

/// A fresh repository holding `src/pay.rs`, set up by the page's blocks.
fn set_up() -> Repository {
    let home = home(true);
    let root = home.path().join("repo");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join(NAMED), "pub fn pay() {}\n").unwrap();
    run(
        home.path(),
        &root,
        "git init -q -b main && git add src && git commit -q -m 'Add pay'",
    );
    let mut decision = None;
    for block in fenced(&read(PAGE), "## Set up the board", "sh") {
        let ran = run(home.path(), &root, &block);
        if block.contains("plans decide") {
            decision = decision_path(&said(&ran));
        }
    }
    let decision = decision.expect("no setup block printed a decision path");
    Repository { home, decision }
}

/// Runs the workflow's check step as a runner would: in a shallow, detached
/// clone of `repo` at its head, with an empty home.
fn check_on_a_runner(repo: &Repository) -> Output {
    let runner = home(false);
    let source = repo.root();
    let clone = format!(
        "git clone -q --depth 1 file://{} work && git -C work checkout -q --detach",
        source.display()
    );
    run(runner.path(), runner.path(), &clone);
    sh(
        runner.path(),
        &runner.path().join("work"),
        &step_run(&workflow(), CHECK_STEP),
    )
}

#[test]
fn the_setup_blocks_leave_a_board_whose_decisions_check_cleanly_and_are_committed() {
    let repo = set_up();
    let checked = run(repo.home.path(), &repo.root(), "board check /decisions");
    assert!(said(&checked).contains("1 entry checked, 0 degraded"));
    let status = run(repo.home.path(), &repo.root(), "git status --porcelain");
    assert!(status.stdout.is_empty(), "{}", said(&status));
}

#[test]
fn the_check_step_passes_on_a_runner_while_the_named_file_exists() {
    let repo = set_up();
    let ran = check_on_a_runner(&repo);
    assert_eq!(ran.status.code(), Some(0), "{}", said(&ran));
}

#[test]
fn the_check_step_fails_on_a_runner_once_the_named_file_is_deleted_and_prints_what_the_page_shows()
{
    let repo = set_up();
    run(
        repo.home.path(),
        &repo.root(),
        &format!("git rm -q {NAMED} && git commit -q -m 'Remove pay'"),
    );
    let ran = check_on_a_runner(&repo);
    let printed = said(&ran);
    assert_eq!(ran.status.code(), Some(1), "{printed}");
    assert!(printed.contains("board::ref::dangling"), "{printed}");
    assert!(printed.contains(&repo.decision), "{printed}");
    assert!(
        printed.contains(&format!("nothing is at /{NAMED}")),
        "{printed}"
    );

    let shown = fenced(
        &read(PAGE),
        "## When a pull request breaks a reference",
        "text",
    );
    assert_eq!(shown.len(), 1, "the failing output is not one block");
    assert_eq!(without_ids(&shown[0]), without_ids(printed.trim_end()));
}

#[test]
fn the_workflow_runs_on_pull_requests_reads_only_and_installs_a_pinned_checked_release() {
    let workflow = workflow();
    let lines: Vec<&str> = workflow.lines().map(str::trim).collect();
    for needed in ["pull_request:", "contents: read", "runs-on: ubuntu-latest"] {
        assert!(lines.contains(&needed), "no {needed:?}\n{workflow}");
    }
    assert_version(&env_value(&workflow, "BOARD_VERSION"));
    assert_sha256(&env_value(&workflow, "BOARD_SHA256"));
    let install = step_lines(&workflow, "Install Board").join("\n");
    assert!(
        install.contains("https://github.com/crumbkit/board/releases/download/"),
        "{install}"
    );
    assert!(
        install.contains("x86_64-unknown-linux-gnu.tar.gz"),
        "{install}"
    );
    assert!(install.contains("sha256sum -c -"), "{install}");
    assert_eq!(step_run(&workflow, CHECK_STEP), "board check /decisions");
}

#[test]
fn the_workflow_installs_a_checked_gitleaks_where_board_runs_it() {
    let workflow = workflow();
    let steps = step_names(&workflow);
    let install = steps
        .iter()
        .position(|name| name == "Install gitleaks")
        .unwrap_or_else(|| panic!("no step Install gitleaks\n{workflow}"));
    let check = steps
        .iter()
        .position(|name| name == CHECK_STEP)
        .unwrap_or_else(|| panic!("no step {CHECK_STEP}\n{workflow}"));
    assert!(
        install < check,
        "gitleaks is installed after the check\n{workflow}"
    );

    let version = env_value(&workflow, "GITLEAKS_VERSION");
    assert_version(&version);
    assert_eq!(version, ci_gitleaks_version());
    assert_sha256(&env_value(&workflow, "GITLEAKS_SHA256"));

    let lines = step_lines(&workflow, "Install gitleaks");
    let run = lines.join("\n");
    assert!(
        run.contains("https://github.com/gitleaks/gitleaks/releases/download/"),
        "{run}"
    );
    assert!(run.contains("sha256sum -c -"), "{run}");
    let dir = gitleaks_dir(&lines);
    let trusted = if cfg!(target_os = "linux") {
        board_ops::gitleaks::TRUSTED
    } else {
        "/home/linuxbrew/.linuxbrew/bin/gitleaks"
    };
    assert_eq!(format!("{dir}/gitleaks"), trusted);
}

/// The step finder refuses a step whose `run` spans lines, so the check the
/// tests run is the whole step.
#[test]
#[should_panic(expected = "runs more than one line")]
fn a_check_step_whose_run_spans_lines_is_refused() {
    step_run(
        "      - name: Check the decisions\n        run: |\n          board check\n",
        CHECK_STEP,
    );
}

/// A block under a tested heading with another tag is refused.
#[test]
#[should_panic(expected = "is tagged")]
fn a_block_with_another_tag_is_refused() {
    fenced("## Steps\n\n```bash\ntrue\n```\n", "## Steps", "sh");
}

#[test]
fn the_readme_links_the_page_and_the_docs_map_names_it() {
    assert!(read("README.md").contains("](docs/guide/check-in-ci.md)"));
    assert!(read("DOCS.md").contains("`docs/guide/check-in-ci.md`"));
}
