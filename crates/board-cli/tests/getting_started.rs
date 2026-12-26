//! The shell blocks of README.md and docs/guide/getting-started.md run as
//! written, in order, against the `board` this commit builds, each walk in a
//! fresh home. The tests run every block under the README's "Try it" and the
//! guide's "Make your board", "Your first decision" and "More plugins". A
//! block tagged `sh` must exit 0. A block tagged `sh exit=1` must exit 1 and
//! name, as a dangling reference, the decision that `plans decide` printed.
//! Any other fence tag under those sections is refused.
#![cfg(test)]
#![expect(
    clippy::disallowed_methods,
    reason = "the tests run the pages' shell blocks as child processes and write the home's git config"
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

/// The sentence that says what Board is for, which opens the README.
const PURPOSE: &str = "Board keeps the decisions your coding agents work from in git, links each one to the code and docs it is about, and tells you when a link breaks.";

/// A file of the repository, read from its root.
fn read(name: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(name)).unwrap()
}

/// The getting-started page.
fn page() -> String {
    read("docs/guide/getting-started.md")
}

/// How a block must exit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Exit {
    /// Tagged `sh`: the block exits 0.
    Zero,
    /// Tagged `sh exit=1`: the block exits 1 and names a dangling reference.
    Dangling,
}

/// One fenced block and how it must exit.
struct Block {
    body: String,
    exit: Exit,
}

/// The number of `#` that open a Markdown heading line, if it is one.
fn heading_level(line: &str) -> Option<usize> {
    let level = line.chars().take_while(|c| *c == '#').count();
    (level > 0 && line[level..].starts_with(' ')).then_some(level)
}

/// Every fenced block under `heading`, such as `## Try it`, up to the next
/// heading of the same or a higher level, in order. Each must be tagged `sh`
/// or `sh exit=1`, so that no block in a tested section goes untested.
fn blocks(page: &str, heading: &str) -> Vec<Block> {
    let level = heading_level(heading).unwrap();
    let mut lines = page.lines().skip_while(|line| *line != heading).skip(1);
    let mut found = Vec::new();
    while let Some(line) = lines.next() {
        if heading_level(line).is_some_and(|other| other <= level) {
            break;
        }
        if let Some(tag) = line.strip_prefix("```") {
            let exit = match tag {
                "sh" => Exit::Zero,
                "sh exit=1" => Exit::Dangling,
                other => panic!("a block under {heading} is tagged {other:?}"),
            };
            let body: Vec<&str> = lines.by_ref().take_while(|line| *line != "```").collect();
            found.push(Block {
                body: body.join("\n"),
                exit,
            });
        }
    }
    assert!(!found.is_empty(), "no sh block under {heading}");
    found
}

/// A fresh home whose git config names a person, as a colleague's does.
fn home() -> TempDir {
    let home = tempfile::tempdir().unwrap();
    let identity = "[user]\n\tname = Ana Example\n\temail = ana@example.com\n";
    std::fs::write(home.path().join(".gitconfig"), identity).unwrap();
    home
}

/// The directory that holds the built `board`.
fn bin() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_board"))
        .parent()
        .unwrap()
        .to_owned()
}

/// A command that runs in `home` with only that home's settings.
fn command(home: &Path, program: &str) -> Command {
    let mut command = Command::new(program);
    command
        .current_dir(home)
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("PATH", format!("{}:/usr/bin:/bin", bin().display()));
    command
}

/// Runs one block with `sh -e`.
fn output(home: &Path, block: &str) -> Output {
    command(home, "sh")
        .args(["-e", "-c", block])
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

/// Runs one block with `sh -e` and asserts it exits 0.
fn run(home: &Path, block: &str) -> Output {
    let output = output(home, block);
    assert!(
        output.status.success(),
        "{block}\nexited {}\n{}",
        output.status,
        said(&output)
    );
    output
}

/// The first `/decisions/<id>.md` path in `text`, without the full stop
/// that may end its sentence.
fn decision_path(text: &str) -> Option<String> {
    let start = text.find("/decisions/")?;
    let path: String = text[start..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'))
        .collect();
    let path = path.trim_end_matches('.');
    let markdown = Path::new(path)
        .extension()
        .is_some_and(|extension| extension == "md");
    (path.len() > "/decisions/".len() && markdown).then(|| path.to_owned())
}

/// Runs every block under each of `headings` of `page`, in order, in one
/// fresh home, and returns that home. A block tagged `sh exit=1` must exit 1
/// and print `board::ref::dangling` with the path of the decision that the
/// last `plans decide` before it printed.
fn walk(page: &str, headings: &[&str]) -> TempDir {
    let home = home();
    let mut decision = None;
    for heading in headings {
        for block in blocks(page, heading) {
            match block.exit {
                Exit::Zero => {
                    let ran = run(home.path(), &block.body);
                    if block.body.contains("plans decide") {
                        let said = said(&ran);
                        let path = decision_path(&said);
                        decision = Some(path.unwrap_or_else(|| {
                            panic!("{}\nprinted no decision path\n{said}", block.body)
                        }));
                    }
                }
                Exit::Dangling => {
                    let ran = output(home.path(), &block.body);
                    let said = said(&ran);
                    assert_eq!(ran.status.code(), Some(1), "{}\n{said}", block.body);
                    assert!(said.contains("board::ref::dangling"), "{said}");
                    let decision = decision.as_deref().expect("no plans decide before it");
                    assert!(said.contains(decision), "{decision} is not named\n{said}");
                }
            }
        }
    }
    home
}

/// `board --personal --json <arguments>`, which must exit 0.
fn board(home: &Path, arguments: &[&str]) -> Value {
    let output = command(home, env!("CARGO_BIN_EXE_board"))
        .args(["--personal", "--json"])
        .args(arguments)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn the_readme_blocks_record_a_decision_that_check_names_once_its_file_is_deleted() {
    let readme = read("README.md");
    let home = walk(&readme, &["## Try it"]);
    assert!(home.path().join("board/.git").is_dir());
}

/// The page's sections whose blocks the tests run, in the page's order.
/// "Your first decision" and the sections under "More plugins" need only the
/// board that "Make your board" makes, so the page's walk runs as three
/// parts, each in a fresh home.
const SECTIONS: [&str; 5] = [
    "## Make your board",
    "## Your first decision",
    "### Write a first record",
    "### Plan a project",
    "### Test something",
];

/// The part that records a decision and checks it once its file is deleted.
const DECISION: &[&str] = &["## Make your board", "## Your first decision"];

/// The part that adds a project and a task, and asks and answers a question.
const QUESTION: &[&str] = &[
    "## Make your board",
    "### Write a first record",
    "### Plan a project",
];

/// The part that records an eval about the project.
const EVAL: &[&str] = &[
    "## Make your board",
    "### Write a first record",
    "### Test something",
];

/// Every part of the page's walk. Each walk test passes one of these constants
/// to `walk`, so that the coverage test checks what the tests run.
const PARTS: [&[&str]; 3] = [DECISION, QUESTION, EVAL];

/// The bodies of every block under each of `headings`, in order.
fn bodies(page: &str, headings: &[&str]) -> Vec<String> {
    headings
        .iter()
        .flat_map(|heading| blocks(page, heading))
        .map(|block| block.body)
        .collect()
}

/// The parts together run every block of the three sections the page's walk
/// covers, and each part runs its sections in the page's order.
#[test]
fn the_parts_of_the_pages_walk_run_every_block_of_its_sections() {
    let page = page();
    assert_eq!(
        bodies(&page, &SECTIONS),
        bodies(
            &page,
            &[
                "## Make your board",
                "## Your first decision",
                "## More plugins"
            ]
        )
    );
    for section in SECTIONS {
        assert!(
            PARTS.iter().any(|part| part.contains(&section)),
            "no part walks {section}"
        );
    }
    for part in PARTS {
        let mut at = SECTIONS.iter();
        for section in part {
            assert!(
                at.any(|other| other == section),
                "{part:?} walks {section} out of the page's order"
            );
        }
    }
}

/// The first entry under `folder` that `board ls` lists, such as
/// `/decisions/<id>`.
fn first_listed(home: &Path, folder: &str) -> String {
    let listed = board(home, &["ls", folder]).to_string();
    let start = (listed.find(&format!("{folder}/20"))).unwrap_or_else(|| panic!("{listed}"));
    listed[start..].split('"').next().unwrap().to_owned()
}

#[test]
fn the_pages_blocks_make_a_board_and_check_a_decision_whose_file_is_deleted() {
    let home = walk(&page(), DECISION);
    first_listed(home.path(), "/decisions");
}

#[test]
fn the_pages_blocks_add_a_project_a_task_and_a_question_that_is_answered() {
    let home = walk(&page(), QUESTION);

    let plugins = board(home.path(), &["plugin", "list", "--fields", "name,enabled"]);
    let mut enabled: Vec<&str> = plugins["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["enabled"] == true)
        .map(|row| row["name"].as_str().unwrap())
        .collect();
    enabled.sort_unstable();
    assert_eq!(
        enabled,
        [
            "evals", "plans", "projects", "rules", "runs", "tasks", "workflow"
        ]
    );

    let shown = board(
        home.path(),
        &[
            "projects",
            "show",
            "--path",
            "/projects/my-first-project.md",
        ],
    );
    let output = &shown["data"]["output"];
    assert_eq!(output["project"]["title"], "My first project", "{shown}");
    let tasks = output["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 1, "{shown}");
    assert_eq!(tasks[0]["title"], "My first task");

    let open = board(
        home.path(),
        &["plans", "open", "--context", "/projects/my-first-project"],
    );
    let questions = open["data"]["output"]["questions"].as_array().unwrap();
    assert!(
        questions.is_empty(),
        "the answered question is still open: {open}"
    );
    first_listed(home.path(), "/answers");
    let got = board(
        home.path(),
        &["get", &first_listed(home.path(), "/questions")],
    );
    let question: Value = serde_json::from_str(got["data"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(question["by"]["person"], "ana@example.com", "{question}");
    assert_eq!(
        question["refs"],
        serde_json::json!(["/projects/my-first-project.md"])
    );
}

#[test]
fn the_pages_blocks_record_an_eval_about_the_project_concluded_by_its_run() {
    let home = walk(&page(), EVAL);

    let about = board(
        home.path(),
        &[
            "evals",
            "about",
            "--subject",
            "/projects/my-first-project.md",
        ],
    );
    let evals = about["data"]["output"]["evals"].as_array().unwrap();
    assert_eq!(evals.len(), 1, "{about}");
    assert_eq!(evals[0]["path"], "/evals/wc-last-line", "{about}");
    assert_eq!(evals[0]["status"], "concluded", "{about}");
    assert_eq!(evals[0]["verdict"], "refuted", "{about}");
    let latest = board(
        home.path(),
        &["runs", "latest", "--suite", "/suites/wc-last-line"],
    );
    let run = &latest["data"]["output"]["run"];
    let path = run["path"].as_str().unwrap_or_default();
    assert!(path.starts_with("/suites/wc-last-line/runs/"), "{latest}");
    assert_eq!(run["outcome"], "pass", "{latest}");
    let got = board(home.path(), &["get", "/evals/wc-last-line"]);
    let eval: Value = serde_json::from_str(got["data"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(eval["runs"], serde_json::json!([path]), "{eval}");
}

/// A block tagged `sh exit=1` that exits 0 fails the walk, so the tag is
/// checked and not only read.
#[test]
#[should_panic(expected = "Some(1)")]
fn a_block_tagged_exit_1_that_exits_0_fails() {
    let page = "## Steps\n\n```sh\necho plans decide /decisions/20260101T0000Z-abcd.md\n```\n\n```sh exit=1\ntrue\n```\n";
    walk(page, &["## Steps"]);
}

/// A fence tag other than `sh` and `sh exit=1` is refused.
#[test]
#[should_panic(expected = "is tagged")]
fn a_block_with_another_tag_is_refused() {
    blocks("## Steps\n\n```bash\ntrue\n```\n", "## Steps");
}

/// Whether any entry `board ls` printed, at any depth of its JSON, is the
/// directory whose logical path is `/repos`.
fn lists_repos(listed: &Value) -> bool {
    match listed {
        Value::Object(fields) => {
            fields.get("logical") == Some(&Value::from("/repos"))
                || fields.values().any(lists_repos)
        }
        Value::Array(items) => items.iter().any(lists_repos),
        _ => false,
    }
}

/// A home with the board the page's "Make your board" blocks make.
fn made_board() -> TempDir {
    walk(&page(), &["## Make your board"])
}

/// The evals skill tells an agent that a board whose top level lists no
/// `repos` directory mounts no repositories, so `board ls /` must answer in
/// a fresh board and list none.
#[test]
fn board_ls_of_the_root_answers_in_a_fresh_board_and_lists_no_repos_directory() {
    let home = made_board();
    let listed = board(home.path(), &["ls", "/"]);
    assert!(!lists_repos(&listed), "{listed}");
}

#[test]
fn board_ls_of_the_root_lists_the_repos_directory_once_the_board_mounts_a_repository() {
    let home = made_board();
    let repo = home.path().join("x");
    run(
        home.path(),
        "git init -q -b main x && git -C x commit -q --allow-empty -m first",
    );
    let commit = run(home.path(), "git -C x rev-parse HEAD");
    let commit = String::from_utf8_lossy(&commit.stdout).trim().to_owned();
    let mount = serde_json::json!({
        "$type": "board/mount/v1",
        "repo": repo.to_str().unwrap(),
        "follow": "main",
        "commit": commit,
    });
    run(
        home.path(),
        &format!("echo '{mount}' | board --personal put /repos/x"),
    );
    let listed = board(home.path(), &["ls", "/"]);
    assert!(lists_repos(&listed), "{listed}");
}

/// No page names a dmg or Board.app until one is published, and the README
/// opens with the sentence that says what Board is for.
#[test]
fn no_page_names_the_dmg_and_the_readme_opens_with_what_board_is_for() {
    for name in ["README.md", "docs/guide/getting-started.md", "DOCS.md"] {
        let text = read(name);
        assert!(!text.to_lowercase().contains("dmg"), "{name} names the dmg");
        assert!(!text.contains("Board.app"), "{name} names Board.app");
    }
    let readme = read("README.md");
    let first = readme
        .split("\n\n")
        .map(str::trim)
        .find(|paragraph| !paragraph.starts_with('#'))
        .unwrap();
    assert_eq!(
        first.split_whitespace().collect::<Vec<_>>().join(" "),
        PURPOSE
    );
}

/// A failed `put --new` prints no path, so the block must stop before it
/// concludes the eval with an empty run.
#[test]
fn the_test_something_block_stops_when_the_run_has_no_path() {
    let page = page();
    let blocks = blocks(&page, "### Test something");
    let lines: Vec<&str> = blocks.iter().flat_map(|block| block.body.lines()).collect();
    let at = lines
        .iter()
        .position(|line| line.starts_with("run=$("))
        .unwrap();
    assert_eq!(lines[at + 1], "[ -n \"$run\" ]");
}

#[test]
fn the_readme_links_the_page_and_the_docs_map_names_it() {
    assert!(read("README.md").contains("](docs/guide/getting-started.md)"));
    assert!(read("DOCS.md").contains("`docs/guide/getting-started.md`"));
}
