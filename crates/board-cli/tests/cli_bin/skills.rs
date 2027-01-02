//! `board skills install` and `list` run against a skills directory in a
//! temporary directory, outside any board (docs/plugins.md, Skills).

use std::path::{Path, PathBuf};
use std::process::Command;

use board_scenario::{Item, Scenario};
use serde_json::Value;

use super::common::board_bin;

#[path = "../../build/skills.rs"]
mod build_skills;

/// The sample shipped folder board-ops' tests embed.
const FOLDERS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../board-ops/tests/fixtures/plugins"
);

#[test]
fn a_shipped_folders_skills_are_embedded_when_its_feature_is_on_and_not_when_it_is_off() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let on = build_skills::found(Path::new(FOLDERS), &root, &|name| name == "sample").unwrap();
    let names: Vec<(&str, &str)> = (on.iter())
        .map(|(name, plugin, ..)| (name.as_str(), plugin.as_str()))
        .collect();
    assert_eq!(names, [("sample", "sample"), ("sample-guide", "sample")]);
    let own: Vec<String> = (on[0].3.iter())
        .map(|(within, _)| within.display().to_string())
        .collect();
    assert_eq!(own, ["SKILL.md"]);
    let off = build_skills::found(Path::new(FOLDERS), &root, &|_| false).unwrap();
    assert_eq!(off.len(), 0);
}

/// One run of `board` in `home`, its exit code and its JSON document.
fn board(home: &Scenario, arguments: &[&str]) -> (i32, Value) {
    let output = Command::new(board_bin())
        .arg("--json")
        .args(arguments)
        .current_dir(home.workdir())
        .env_clear()
        .env("HOME", home.workdir())
        .env("XDG_CACHE_HOME", home.workdir().join(".cache"))
        .env("XDG_CONFIG_HOME", home.workdir().join(".config"))
        .output()
        .unwrap();
    let document = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "{error}: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    (output.status.code().unwrap(), document)
}

/// `skills <command> --dir skills`, with `more` after it.
fn skills(home: &Scenario, command: &str, more: &[&str]) -> (i32, Value) {
    let arguments = [&["skills", command, "--dir", "skills"], more].concat();
    board(home, &arguments)
}

/// Each row's name and state.
fn states(document: &Value) -> Vec<(String, String)> {
    let rows = document["data"].as_array().unwrap();
    rows.iter()
        .map(|row| {
            let field = |name: &str| row[name].as_str().unwrap().to_owned();
            (field("name"), field("state"))
        })
        .collect()
}

/// The state of `name` in `document`.
fn state_of(document: &Value, name: &str) -> String {
    let states = states(document);
    let found = states.into_iter().find(|(row, _)| row == name);
    found.unwrap_or_else(|| panic!("no row {name}")).1
}

/// The one row install reported as `backed_up`, its name and its path.
fn backed_up(document: &Value) -> (String, String) {
    let rows = document["data"].as_array().unwrap();
    let mut backups = rows.iter().filter(|row| row["state"] == "backed_up");
    let row = backups
        .next()
        .unwrap_or_else(|| panic!("no backup in {document}"));
    assert!(backups.next().is_none(), "{document}");
    let field = |name: &str| row[name].as_str().unwrap().to_owned();
    (field("name"), field("path"))
}

fn path(home: &Scenario, relative: &str) -> PathBuf {
    home.workdir().join(relative)
}

fn text(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn a_fresh_install_writes_every_skill_with_its_marker_and_a_second_changes_nothing() {
    let home = Scenario::new();
    let (code, listed) = skills(&home, "list", &[]);
    assert_eq!(code, 0);
    assert_eq!(listed["schema"], "board/skills-list-report/v2");
    let names: Vec<String> = states(&listed).into_iter().map(|(name, _)| name).collect();
    assert!(states(&listed).iter().all(|(_, state)| state == "missing"));
    assert!(names.contains(&"workflow".to_owned()) && names.contains(&"handoff".to_owned()));

    let (code, installed) = skills(&home, "install", &[]);
    assert_eq!(code, 0);
    assert_eq!(installed["schema"], "board/skills-install-report/v2");
    assert_eq!(states(&installed).len(), names.len());
    assert!(
        states(&installed)
            .iter()
            .all(|(_, state)| state == "written")
    );
    for name in &names {
        let marker = text(&path(&home, &format!("skills/{name}/.board-skill")));
        let words: Vec<&str> = marker.split_whitespace().collect();
        assert!(
            words.len() == 3 && words[0] == "board" && words[2] == name && marker.ends_with('\n'),
            "{marker}"
        );
        assert!(path(&home, &format!("skills/{name}/SKILL.md")).is_file());
    }
    assert!(path(&home, "skills/workflow/README.md").is_file());

    let (code, again) = skills(&home, "install", &[]);
    assert_eq!(code, 0);
    assert!(states(&again).iter().all(|(_, state)| state == "unchanged"));
    let (_, listed) = skills(&home, "list", &[]);
    assert!(states(&listed).iter().all(|(_, state)| state == "current"));
}

#[test]
fn an_edited_skill_is_listed_stale_and_install_restores_it() {
    let home = Scenario::new();
    skills(&home, "install", &[]);
    let skill = path(&home, "skills/evals/SKILL.md");
    let shipped = text(&skill);
    home.write("skills/evals/SKILL.md", Item::File("edited\n"));
    let (_, listed) = skills(&home, "list", &[]);
    assert_eq!(state_of(&listed, "evals"), "stale");
    assert_eq!(state_of(&listed, "workflow"), "current");

    let (code, installed) = skills(&home, "install", &[]);
    assert_eq!(code, 0);
    assert_eq!(state_of(&installed, "evals"), "updated");
    assert_eq!(state_of(&installed, "workflow"), "unchanged");
    assert_eq!(text(&skill), shipped);
    let leftovers = std::fs::read_dir(path(&home, "skills")).unwrap().flatten();
    let hidden: Vec<_> = leftovers
        .filter(|entry| entry.file_name().to_string_lossy().starts_with('.'))
        .collect();
    assert!(hidden.is_empty(), "install left {hidden:?}");
}

#[test]
fn list_names_each_state_and_changes_nothing() {
    let home = Scenario::new();
    home.write("skills/workflow/notes.md", Item::File("mine\n"))
        .write(
            "skills/evals/.board-skill",
            Item::File("board 0.0.0 evals\n"),
        )
        .write("skills/evals/SKILL.md", Item::File("old\n"))
        .write("skills/old/.board-skill", Item::File("board 0.0.0 old\n"))
        .write("skills/old/SKILL.md", Item::File("old\n"))
        .write("skills/unrelated/SKILL.md", Item::File("mine\n"));
    let (code, listed) = skills(&home, "list", &[]);
    assert_eq!(code, 0);
    assert_eq!(state_of(&listed, "workflow"), "not_board");
    assert_eq!(state_of(&listed, "evals"), "stale");
    assert_eq!(state_of(&listed, "old"), "retired");
    assert_eq!(state_of(&listed, "tasks"), "missing");
    assert!(!states(&listed).iter().any(|(name, _)| name == "unrelated"));
    assert_eq!(text(&path(&home, "skills/evals/SKILL.md")), "old\n");
    assert!(!path(&home, "skills/tasks").exists());

    skills(&home, "install", &["--force"]);
    home.write("skills/tasks", Item::Deleted);
    let (_, listed) = skills(&home, "list", &[]);
    assert_eq!(state_of(&listed, "workflow"), "current");
    assert_eq!(state_of(&listed, "tasks"), "missing");
}

#[test]
fn a_folder_that_is_not_boards_is_refused_before_any_write_and_moved_aside_with_force() {
    let home = Scenario::new();
    home.write("skills/workflow/notes.md", Item::File("mine\n"));
    let (code, refused) = skills(&home, "install", &[]);
    assert_eq!(code, 1);
    assert_eq!(refused["code"], "board::skills::not_board");
    assert_eq!(
        refused["fields"]["folders"],
        serde_json::json!(["workflow"])
    );
    assert_eq!(refused["fields"]["dir"], "skills");
    assert_eq!(
        (&refused["recovery"], &refused["alternatives"]),
        (
            &serde_json::json!({"kind": "hint", "text": "move each folder out of skills, or move them aside to a backup"}),
            &serde_json::json!([{"kind": "run", "call": "board skills install --dir=skills --force"}])
        )
    );
    assert!(!path(&home, "skills/evals").exists());
    assert!(!path(&home, "skills/workflow/SKILL.md").exists());

    let (code, admitted) = skills(&home, "install", &["--force"]);
    assert_eq!(code, 0);
    assert_eq!(state_of(&admitted, "workflow"), "written");
    assert!(!path(&home, "skills/workflow/notes.md").exists());
    assert!(path(&home, "skills/workflow/.board-skill").is_file());
    let (name, shown) = backed_up(&admitted);
    let stamp = name.strip_prefix(".board-backups/workflow-").unwrap();
    assert!(stamp.len() == 16 && stamp.ends_with('Z'), "{name}");
    assert_eq!(shown, format!("skills/{name}"));
    let top: Vec<String> = std::fs::read_dir(path(&home, "skills"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|entry| !entry.starts_with('.'))
        .collect();
    assert!(
        top.iter().all(|entry| !entry.contains("workflow-")),
        "a backup sits where agents load skills: {top:?}"
    );
    assert_eq!(
        text(&path(&home, &format!("skills/{name}/notes.md"))),
        "mine\n"
    );

    let (_, listed) = skills(&home, "list", &[]);
    assert!(
        !states(&listed)
            .iter()
            .any(|(row, _)| row.starts_with(".board-backups"))
    );
    let (code, again) = skills(&home, "install", &[]);
    assert_eq!(code, 0);
    assert!(
        !states(&again)
            .iter()
            .any(|(row, _)| row.starts_with(".board-backups"))
    );
    assert_eq!(
        text(&path(&home, &format!("skills/{name}/notes.md"))),
        "mine\n"
    );
}

#[test]
fn a_symlink_at_a_skills_name_is_refused_and_with_force_the_link_alone_is_moved_aside() {
    let home = Scenario::new();
    let checkout = Scenario::new();
    checkout.write("SKILL.md", Item::File("from a checkout\n"));
    home.write("skills/workflow", Item::Symlink(&checkout.path()));
    let (code, refused) = skills(&home, "install", &[]);
    assert_eq!(code, 1);
    assert_eq!(refused["code"], "board::skills::not_board");

    let (code, admitted) = skills(&home, "install", &["--force"]);
    assert_eq!(code, 0);
    assert_eq!(state_of(&admitted, "workflow"), "written");
    let link = std::fs::symlink_metadata(path(&home, "skills/workflow")).unwrap();
    assert!(link.is_dir() && !link.file_type().is_symlink());
    assert_eq!(
        text(&checkout.workdir().join("SKILL.md")),
        "from a checkout\n"
    );
    assert!(!checkout.workdir().join(".board-skill").exists());
    assert!(!checkout.workdir().join("README.md").exists());
    let (name, _) = backed_up(&admitted);
    let backup = path(&home, &format!("skills/{name}"));
    assert!(
        std::fs::symlink_metadata(&backup)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        std::fs::read_link(&backup).unwrap(),
        Path::new(&checkout.path())
    );
}

#[test]
fn install_removes_a_board_folder_for_a_skill_it_does_not_ship_and_leaves_others_alone() {
    let home = Scenario::new();
    home.write("skills/gone/.board-skill", Item::File("board 0.0.0 gone\n"))
        .write("skills/gone/SKILL.md", Item::File("gone\n"))
        .write("skills/mine/SKILL.md", Item::File("mine\n"))
        .write("skills/stray.md", Item::File("mine\n"));
    let (code, installed) = skills(&home, "install", &[]);
    assert_eq!(code, 0);
    assert_eq!(state_of(&installed, "gone"), "removed");
    assert!(!path(&home, "skills/gone").exists());
    assert_eq!(text(&path(&home, "skills/mine/SKILL.md")), "mine\n");
    assert_eq!(text(&path(&home, "skills/stray.md")), "mine\n");
}

#[test]
fn board_no_longer_ships_the_flow_skill_and_install_removes_an_installed_copy() {
    let home = Scenario::new();
    let (code, listed) = skills(&home, "list", &[]);
    assert_eq!(code, 0);
    let names: Vec<String> = states(&listed).into_iter().map(|(name, _)| name).collect();
    assert!(!names.contains(&"flow".to_owned()), "{names:?}");

    home.write(
        "skills/flow/.board-skill",
        Item::File("board 0.1.10 flow\n"),
    )
    .write("skills/flow/SKILL.md", Item::File("flow\n"));
    let (code, installed) = skills(&home, "install", &[]);
    assert_eq!(code, 0);
    assert_eq!(state_of(&installed, "flow"), "removed");
    assert!(!path(&home, "skills/flow").exists());
    assert!(path(&home, "skills/workflow/SKILL.md").is_file());
}

#[test]
fn board_no_longer_ships_the_ask_and_lead_skills_and_install_removes_installed_copies() {
    let home = Scenario::new();
    let (code, listed) = skills(&home, "list", &[]);
    assert_eq!(code, 0);
    let names: Vec<String> = states(&listed).into_iter().map(|(name, _)| name).collect();
    for retired in ["ask", "lead"] {
        assert!(!names.contains(&retired.to_owned()), "{names:?}");
        home.write(
            &format!("skills/{retired}/.board-skill"),
            Item::File(&format!("board 0.10.0 {retired}\n")),
        )
        .write(&format!("skills/{retired}/SKILL.md"), Item::File(retired));
    }
    let (code, installed) = skills(&home, "install", &[]);
    assert_eq!(code, 0);
    for retired in ["ask", "lead"] {
        assert_eq!(state_of(&installed, retired), "removed");
        assert!(!path(&home, &format!("skills/{retired}")).exists());
    }
    assert!(path(&home, "skills/workflow/SKILL.md").is_file());
}

#[test]
fn a_copy_of_a_skill_under_another_name_or_a_folder_with_an_unnamed_marker_is_listed_and_kept() {
    let home = Scenario::new();
    skills(&home, "install", &[]);
    let shipped = text(&path(&home, "skills/workflow/.board-skill"));
    home.write("skills/my-workflow/.board-skill", Item::File(&shipped))
        .write("skills/my-workflow/SKILL.md", Item::File("edited\n"))
        .write("skills/older/.board-skill", Item::File("board 0.0.0\n"))
        .write("skills/older/SKILL.md", Item::File("older\n"));
    let (code, listed) = skills(&home, "list", &[]);
    assert_eq!(code, 0);
    assert_eq!(state_of(&listed, "my-workflow"), "copy");
    assert_eq!(state_of(&listed, "older"), "copy");

    let (code, installed) = skills(&home, "install", &[]);
    assert_eq!(code, 0);
    assert_eq!(state_of(&installed, "my-workflow"), "kept");
    assert_eq!(state_of(&installed, "older"), "kept");
    assert_eq!(
        text(&path(&home, "skills/my-workflow/SKILL.md")),
        "edited\n"
    );
    assert_eq!(text(&path(&home, "skills/older/SKILL.md")), "older\n");
}

#[test]
fn a_folder_with_an_unnamed_marker_at_a_skills_name_is_refused_and_one_naming_the_skill_is_updated()
{
    let home = Scenario::new();
    home.write("skills/workflow/.board-skill", Item::File("board 0.0.0\n"))
        .write("skills/workflow/SKILL.md", Item::File("mine\n"));
    let (_, listed) = skills(&home, "list", &[]);
    assert_eq!(state_of(&listed, "workflow"), "not_board");
    let (code, refused) = skills(&home, "install", &[]);
    assert_eq!(code, 1);
    assert_eq!(refused["code"], "board::skills::not_board");
    assert_eq!(text(&path(&home, "skills/workflow/SKILL.md")), "mine\n");

    home.write(
        "skills/workflow/.board-skill",
        Item::File("board 0.0.0 workflow\n"),
    );
    let (code, installed) = skills(&home, "install", &[]);
    assert_eq!(code, 0, "{installed}");
    assert_eq!(state_of(&installed, "workflow"), "updated");
    let marker = text(&path(&home, "skills/workflow/.board-skill"));
    assert!(marker.trim_end().ends_with(" workflow"), "{marker}");
}

#[test]
fn a_folder_whose_marker_names_another_skill_at_a_skills_name_is_not_boards() {
    let home = Scenario::new();
    home.write(
        "skills/workflow/.board-skill",
        Item::File("board 0.0.0 evals\n"),
    )
    .write("skills/workflow/SKILL.md", Item::File("mine\n"));
    let (_, listed) = skills(&home, "list", &[]);
    assert_eq!(state_of(&listed, "workflow"), "not_board");
    let (code, refused) = skills(&home, "install", &[]);
    assert_eq!(code, 1);
    assert_eq!(refused["code"], "board::skills::not_board");
    assert_eq!(text(&path(&home, "skills/workflow/SKILL.md")), "mine\n");
}

/// `skills list --dir skills` in `home`, which must exit within ten
/// seconds, and its state for `name`.
fn listed_in_time(home: &Scenario, name: &str) -> String {
    let mut child = Command::new(board_bin())
        .args(["--json", "skills", "list", "--dir", "skills"])
        .current_dir(home.workdir())
        .env_clear()
        .env("HOME", home.workdir())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() {
        if std::time::Instant::now() > deadline {
            child.kill().unwrap();
            panic!("skills list did not exit within ten seconds");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let output = child.wait_with_output().unwrap();
    let document: Value = serde_json::from_slice(&output.stdout).unwrap();
    state_of(&document, name)
}

#[cfg(unix)]
#[test]
fn a_marker_that_is_a_fifo_or_a_symlink_is_not_boards_and_a_regular_marker_is() {
    let home = Scenario::new();
    home.write("skills/workflow/SKILL.md", Item::File("mine\n"));
    let marker = path(&home, "skills/workflow/.board-skill");
    let made = Command::new("mkfifo").arg(&marker).status().unwrap();
    assert!(made.success());
    assert_eq!(listed_in_time(&home, "workflow"), "not_board");

    home.write("skills/workflow/.board-skill", Item::Deleted)
        .write("elsewhere", Item::File("board 0.0.0 workflow\n"))
        .write(
            "skills/workflow/.board-skill",
            Item::Symlink("../../elsewhere"),
        );
    assert_eq!(listed_in_time(&home, "workflow"), "not_board");

    home.write("skills/workflow/.board-skill", Item::Deleted)
        .write(
            "skills/workflow/.board-skill",
            Item::File("board 0.0.0 workflow\n"),
        );
    assert_eq!(listed_in_time(&home, "workflow"), "stale");
}

#[test]
fn a_directory_that_cannot_be_read_is_refused_and_one_that_can_is_admitted() {
    let home = Scenario::new();
    home.write("file", Item::File("not a directory\n"));
    let (code, refused) = board(&home, &["skills", "install", "--dir", "file"]);
    assert_eq!(code, 1);
    assert_eq!(refused["code"], "board::skills::write_failed");
    assert_eq!(refused["fields"]["dir"], "file");
    let (code, _) = board(&home, &["skills", "install", "--dir", "fresh"]);
    assert_eq!(code, 0);
    assert!(path(&home, "fresh/workflow/SKILL.md").is_file());
}

#[test]
fn without_dir_install_writes_into_the_claude_skills_directory_in_home() {
    let home = Scenario::new();
    let (code, _) = board(&home, &["skills", "install"]);
    assert_eq!(code, 0);
    assert!(path(&home, ".claude/skills/workflow/.board-skill").is_file());
}

#[test]
fn a_folder_named_as_a_skill_in_other_case_is_refused_and_keeps_its_files_and_force_installs() {
    let home = Scenario::new();
    home.write("skills/Workflow/notes.md", Item::File("mine\n"));
    let (code, refused) = skills(&home, "install", &[]);
    assert_eq!(code, 1);
    assert_eq!(refused["code"], "board::skills::not_board");
    assert_eq!(text(&path(&home, "skills/Workflow/notes.md")), "mine\n");
    assert!(!path(&home, "skills/evals").exists());

    // A case-insensitive file system finds the user's folder at the skill's
    // own name, so --force moves it to a backup; a case-sensitive one
    // leaves it beside Board's.
    let insensitive = path(&home, "skills/workflow").exists();
    let (code, admitted) = skills(&home, "install", &["--force"]);
    assert_eq!(code, 0);
    assert_eq!(state_of(&admitted, "workflow"), "written");
    assert!(path(&home, "skills/workflow/.board-skill").is_file());
    if insensitive {
        let (name, _) = backed_up(&admitted);
        assert_eq!(
            text(&path(&home, &format!("skills/{name}/notes.md"))),
            "mine\n"
        );
    } else {
        assert_eq!(text(&path(&home, "skills/Workflow/notes.md")), "mine\n");
    }
}

#[test]
fn a_leftover_scratch_folder_without_a_marker_is_cleared_and_never_listed() {
    for scratch in [".workflow.board-new", ".workflow.board-old"] {
        let home = Scenario::new();
        home.write(&format!("skills/{scratch}/notes.md"), Item::File("left\n"));
        let (_, listed) = skills(&home, "list", &[]);
        assert!(!states(&listed).iter().any(|(name, _)| name == scratch));
        let (code, installed) = skills(&home, "install", &[]);
        assert_eq!(code, 0, "{installed}");
        assert_eq!(state_of(&installed, "workflow"), "written");
        assert!(!path(&home, &format!("skills/{scratch}")).exists());
        assert!(path(&home, "skills/workflow/.board-skill").is_file());
    }
}

#[test]
fn skills_refuses_c_and_personal_and_admits_the_same_line_without_them() {
    let home = Scenario::new();
    for refused in [
        &["-C", ".", "skills", "list", "--dir", "skills"][..],
        &["--personal", "skills", "list", "--dir", "skills"],
    ] {
        let (code, document) = board(&home, refused);
        assert_eq!(code, 2, "{document}");
        assert_eq!(document["code"], "board::cli::usage");
        assert!(document["recovery"].to_string().contains("--dir"));
    }
    let (code, _) = board(&home, &["skills", "list", "--dir", "skills"]);
    assert_eq!(code, 0);
}

#[test]
fn a_failed_read_says_it_could_not_read() {
    let home = Scenario::new();
    home.write("file", Item::File("not a directory\n"));
    let (_, refused) = board(&home, &["skills", "list", "--dir", "file"]);
    assert_eq!(refused["code"], "board::skills::write_failed");
    let message = refused["message"].as_str().unwrap();
    assert!(message.starts_with("cannot read "), "{message}");
}

/// The names of the folders in the skills directory, but hidden ones.
fn folders(home: &Scenario) -> Vec<String> {
    let entries = std::fs::read_dir(path(home, "skills")).unwrap().flatten();
    let mut names: Vec<String> = entries
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort();
    names
}

#[test]
fn install_with_plugins_writes_only_their_skills_and_a_narrower_run_leaves_the_others() {
    let home = Scenario::new();
    let (code, installed) = skills(&home, "install", &["--plugins", "tasks,evals"]);
    assert_eq!(code, 0, "{installed}");
    assert_eq!(folders(&home), ["evals", "tasks"]);
    assert_eq!(
        states(&installed),
        [
            ("evals".to_owned(), "written".to_owned()),
            ("tasks".to_owned(), "written".to_owned()),
        ]
    );
    let (code, listed) = skills(&home, "list", &["--plugins", "tasks"]);
    assert_eq!(code, 0);
    assert_eq!(
        states(&listed),
        [("tasks".to_owned(), "current".to_owned())]
    );

    let evals = text(&path(&home, "skills/evals/SKILL.md"));
    let (code, again) = skills(&home, "install", &["--plugins", "tasks"]);
    assert_eq!(code, 0);
    assert_eq!(
        states(&again),
        [("tasks".to_owned(), "unchanged".to_owned())]
    );
    assert_eq!(folders(&home), ["evals", "tasks"]);
    assert_eq!(text(&path(&home, "skills/evals/SKILL.md")), evals);
}

#[test]
fn the_installers_list_installs_the_skills_of_the_plugins_it_names() {
    let home = Scenario::new();
    let five = "tasks,runs,evals,rules,plans";
    let (code, installed) = skills(&home, "install", &["--plugins", five]);
    assert_eq!(code, 0, "{installed}");
    assert_eq!(
        folders(&home),
        [
            "apply-standard",
            "evals",
            "plans",
            "rules",
            "suite-loop",
            "tasks"
        ]
    );
}

#[test]
fn an_unknown_plugin_or_an_empty_list_is_refused_before_the_directory_is_read() {
    let home = Scenario::new();
    home.write("file", Item::File("not a directory\n"));
    let at_file = |command: &str, plugins: &str| {
        let arguments = ["skills", command, "--dir", "file", plugins];
        board(&home, &arguments)
    };
    for command in ["install", "list"] {
        let (code, refused) = at_file(command, "--plugins=tasks,nosuch");
        assert_eq!(code, 2, "{refused}");
        assert_eq!(refused["code"], "board::cli::usage");
        let message = refused["message"].as_str().unwrap();
        assert!(message.contains("nosuch"), "{message}");
        let hint = refused["recovery"]["text"].as_str().unwrap();
        assert!(hint.contains("runs") && hint.contains("evals"), "{hint}");

        let (code, refused) = at_file(command, "--plugins=");
        assert_eq!(code, 2, "{refused}");
        assert_eq!(refused["code"], "board::cli::usage");

        let (code, refused) = at_file(command, "--plugins=tasks");
        assert_eq!(code, 1, "{refused}");
        assert_eq!(refused["code"], "board::skills::write_failed");
    }
}

/// The bytes of `relative` in Board's repository.
fn repository(relative: &str) -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read(root.join(relative)).unwrap()
}

/// Installs the evals skill with `arguments`, asserts that it writes
/// `shipped` with the bytes of `document`, and that `list` reports the skill
/// stale once `shipped` is removed.
fn evals_ships(arguments: &[&str], document: &str, shipped: &str) {
    let home = Scenario::new();
    skills(&home, "install", arguments);
    let file = path(&home, &format!("skills/evals/{shipped}"));
    assert_eq!(std::fs::read(&file).unwrap(), repository(document));
    let (_, listed) = skills(&home, "list", arguments);
    assert_eq!(state_of(&listed, "evals"), "current");

    std::fs::remove_file(&file).unwrap();
    let (_, listed) = skills(&home, "list", arguments);
    assert_eq!(state_of(&listed, "evals"), "stale");
}

#[test]
fn the_evals_skill_ships_the_runs_readme_as_runs_md_and_is_stale_without_it() {
    let only_evals = ["--plugins", "evals"];
    evals_ships(&only_evals, "plugins/runs/README.md", "runs.md");
}

#[test]
fn every_file_the_evals_skill_names_as_beside_it_is_installed_beside_it() {
    let home = Scenario::new();
    skills(&home, "install", &[]);
    for (document, marker) in [("SKILL.md", "` beside this file")] {
        let read = text(&path(&home, &format!("skills/evals/{document}")));
        let pieces: Vec<&str> = read.split(marker).collect();
        let before = &pieces[..pieces.len() - 1];
        let named: Vec<&str> = before
            .iter()
            .map(|piece| piece.rsplit(['(', '`', ' ', '\n']).next().unwrap())
            .collect();
        assert!(!named.is_empty(), "{document} names no file beside it");
        for name in named {
            assert!(
                path(&home, &format!("skills/evals/{name}")).is_file(),
                "{document} names {name}"
            );
        }
    }
}

/// The files below `relative`, by their path within it, in sorted order.
fn files_below(home: &Scenario, relative: &str) -> Vec<String> {
    let root = path(home, relative);
    let mut pending = vec![root.clone()];
    let mut found = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).unwrap() {
            let entry = entry.unwrap().path();
            if entry.is_dir() {
                pending.push(entry);
            } else {
                let within = entry.strip_prefix(&root).unwrap();
                found.push(within.to_string_lossy().into_owned());
            }
        }
    }
    found.sort();
    found
}

#[test]
fn a_plugin_with_no_guide_folder_installs_its_skill_and_readme_alone() {
    let home = Scenario::new();
    let (code, _) = skills(&home, "install", &[]);
    assert_eq!(code, 0);
    assert_eq!(
        files_below(&home, "skills/rules"),
        [".board-skill", "README.md", "SKILL.md"]
    );
}
