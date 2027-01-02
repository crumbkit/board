//! The journeys plugin through the binary: what `check` reads from a
//! journey and its `use:` lines, what `run` decides and writes to
//! steps.json, how `judge` and `record` finish a run, and what `tree` and
//! `affected` answer. The commands the journeys run are echo, printf, true
//! and false, so no test needs a browser or another tool.

use super::*;

mod lines;
mod output;
mod pins;
mod running;
mod tree;
mod values;

const FENCE: &str = "```";

/// A board that enables journeys and runs, which it needs, and a folder
/// outside it for runs.
struct Journeys {
    board: Fixture,
    runs: tempfile::TempDir,
}

impl Journeys {
    fn new() -> Self {
        Self {
            board: Fixture::enabling(&["journeys", "runs"]),
            runs: tempfile::tempdir().unwrap(),
        }
    }

    /// Writes a journey at `/journeys/app/<name>.md`, returning its path.
    fn journey(&self, name: &str, changes: &str, steps: &str) -> String {
        self.journey_with(name, changes, steps, "", "")
    }

    fn journey_with(
        &self,
        name: &str,
        changes: &str,
        steps: &str,
        before: &str,
        after: &str,
    ) -> String {
        self.board.write(
            &format!("journeys/app/{name}.md"),
            &journey_text(changes, "app list", steps, before, after),
        );
        format!("/journeys/app/{name}.md")
    }

    /// Writes a steps record at `/journeys/app/steps/<name>.md` with
    /// `params` as its frontmatter's params.
    fn steps(&self, name: &str, params: &Value, steps: &str) -> String {
        let text = format!(
            "---\n$type: journeys/steps/v1\ntitle: Shared steps\nsurface: web\nparams: {params}\n---\n\nShared.\n\n## Steps\n\n{steps}\n"
        );
        self.board
            .write(&format!("journeys/app/steps/{name}.md"), &text);
        format!("/journeys/app/steps/{name}.md")
    }

    /// The absolute folder `name` under the runs folder.
    fn out(&self, name: &str) -> String {
        self.runs.path().join(name).display().to_string()
    }

    /// `journeys.run` of `path` into the folder `out` with `flags`.
    fn run(&self, path: &str, out: &str, flags: &[&str]) -> Value {
        let mut arguments = vec!["--path", path, "--out", out];
        arguments.extend_from_slice(flags);
        self.board.call("journeys.run", &arguments)
    }
}

/// A journey's text with `changes`, `entry` and the given sections.
fn journey_text(changes: &str, entry: &str, steps: &str, before: &str, after: &str) -> String {
    format!(
        "---\n$type: journeys/journey/v1\ntitle: T\njob: When I test, I want to run it, so I can know.\nsurface: cli\nentry: {entry}\nchanges: {changes}\ncovers: {{}}\n---\n\nStory.\n\n## Before\n\n{before}\n\n## Steps\n\n{steps}\n\n## After\n\n{after}\n"
    )
}

/// A step titled `title` whose console block is `block`, then `lines`.
fn console(title: &str, block: &str, lines: &str) -> String {
    format!("### {title}\n\n{FENCE}console\n{block}\n{FENCE}\n\n{lines}\n")
}

#[test]
fn enabling_the_plugin_writes_its_schemas_and_journeys_check_against_them() {
    let journeys = Journeys {
        board: Fixture::enabling_via_cli(&["journeys", "runs"]),
        runs: tempfile::tempdir().unwrap(),
    };
    let shipped = shipped("journeys");
    let paths: Vec<&str> = shipped.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        paths,
        [
            ".board/types/journeys/evidence/v1.schema.json",
            ".board/types/journeys/journey/v1.schema.json",
            ".board/types/journeys/pin/v1.schema.json",
            ".board/types/journeys/steps/v1.schema.json"
        ]
    );
    journeys.journey("good", "reads", "### 1. A\n");
    journeys.steps(
        "sign-in",
        &json!({"agent": {"description": "Who."}}),
        "### 1. B\n",
    );
    journeys.board.write(
        "journeys/app/bad.md",
        &journey_text("reads", "app list", "### 1. A\n", "", "")
            .replace("changes: reads", "changes: often"),
    );
    assert_eq!(
        journeys.board.checked("/journeys/"),
        codes(&[
            ("/journeys/app/bad.md", Some("board::record::invalid")),
            ("/journeys/app/good.md", None),
            ("/journeys/app/steps/sign-in.md", None),
        ])
    );
}

#[test]
fn the_manifest_description_is_the_skill_description() {
    let manifest: Value =
        serde_json::from_str(include_str!("../../../../plugins/journeys/plugin.json")).unwrap();
    let skill = include_str!("../../../../plugins/journeys/SKILL.md");
    let description = manifest["description"].as_str().unwrap();
    assert!(
        skill.contains(&format!("description: '{description}'")),
        "{skill}"
    );
}

/// The steps.json `run` wrote into `out`.
fn steps_file(out: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(format!("{out}/steps.json")).unwrap()).unwrap()
}

/// Writes `bytes` at `out/<name>`, as an agent saves a snapshot or a
/// screenshot.
fn save(out: &str, name: &str, bytes: &[u8]) {
    std::fs::create_dir_all(out).unwrap();
    std::fs::write(format!("{out}/{name}"), bytes).unwrap();
}

/// Each step's id and verdict in `out`'s steps.json.
fn verdicts(out: &str) -> Vec<(String, String)> {
    (steps_file(out)["steps"].as_array().unwrap().iter())
        .map(|step| {
            (
                step["id"].as_str().unwrap().to_owned(),
                step["verdict"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}
