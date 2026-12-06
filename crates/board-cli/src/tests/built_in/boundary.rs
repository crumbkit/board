//! The boundary plugin through the binary: `boundary.check` runs ripgrep
//! with the pattern file of each boundary under /boundaries/ that covers
//! the destination, refuses on a match or on any failure to run, and writes
//! nothing. `examples.rs` runs the example pre-push hook and gh wrapper.

use std::path::PathBuf;

use super::*;

mod examples;

/// The first `name` on the PATH the tests run with that answers
/// `--version` with no environment, so a version manager's shim, which
/// needs its own variables, is passed over.
#[expect(
    clippy::disallowed_methods,
    reason = "the test finds the programs the check and the scripts run, as a person's shell would"
)]
fn program(name: &str) -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    (std::env::split_paths(&path))
        .map(|directory| directory.join(name))
        .find(|program| {
            program.is_file()
                && std::process::Command::new(program)
                    .arg("--version")
                    .env_clear()
                    .current_dir(std::env::temp_dir())
                    .output()
                    .is_ok_and(|ran| ran.status.success())
        })
        .unwrap_or_else(|| panic!("these tests run the real {name}; install it on the PATH"))
}

/// The ripgrep the check runs.
fn rg() -> PathBuf {
    program("rg")
}

/// A `PATH` that finds rg first, then `/usr/bin` and `/bin`.
fn with_rg() -> String {
    format!("{}:{PATH}", rg().parent().unwrap().display())
}

/// A `PATH` that finds every program in `/usr/bin` and `/bin` but rg,
/// through a folder of links the returned scenario holds, so a machine
/// whose package manager put ripgrep in `/usr/bin` still runs a check
/// that finds no rg.
fn without_rg() -> (Scenario, String) {
    let bin = Scenario::new();
    let mut folders = Vec::new();
    for folder in PATH.split(':') {
        let linked = folder.trim_start_matches('/').replace('/', "-");
        for entry in std::fs::read_dir(folder).unwrap() {
            let name = entry.unwrap().file_name();
            let Some(name) = name.to_str() else { continue };
            if name != "rg" {
                let target = format!("{folder}/{name}");
                bin.write(&format!("{linked}/{name}"), Item::Symlink(&target));
            }
        }
        folders.push(bin.workdir().join(linked).display().to_string());
    }
    let path = folders.join(":");
    assert!(
        (path.split(':')).all(|folder| !Path::new(folder).join("rg").exists()),
        "{path}"
    );
    (bin, path)
}

/// A board that enables boundary, whose plugins find rg, and a folder
/// outside it for pattern files.
struct Checked {
    board: Fixture,
    files: tempfile::TempDir,
}

impl Checked {
    fn new() -> Self {
        let mut board = Fixture::enabling(&["boundary"]);
        board.path = with_rg();
        Self {
            board,
            files: tempfile::tempdir().unwrap(),
        }
    }

    /// Writes `lines` as the pattern file `name` outside the board, and
    /// returns its absolute path.
    #[expect(
        clippy::disallowed_methods,
        reason = "the test writes the owner's pattern file, which lives outside the board"
    )]
    fn patterns(&self, name: &str, lines: &[&str]) -> String {
        let file = self.files.path().join(name);
        std::fs::write(&file, lines.join("\n") + "\n").unwrap();
        file.display().to_string()
    }

    /// A boundary at `/boundaries/<name>` covering `to`, with `fields` added.
    fn boundary(&self, name: &str, to: &[&str], patterns: &str, fields: &Value) -> &Self {
        let mut record = json!({
            "$type": "boundary/boundary/v2",
            "to": to,
            "says": "No private names.",
            "patterns": patterns,
        });
        for (key, value) in fields.as_object().unwrap() {
            record[key] = value.clone();
        }
        self.board
            .write(&format!("boundaries/{name}.json"), &record.to_string());
        self
    }

    /// `board --json call boundary.check` with `text` going `to`: its exit
    /// code and its one document.
    fn check(&self, to: &str, text: &str) -> (u8, Value) {
        let input = json!({"to": to, "text": text}).to_string();
        let ran = self
            .board
            .run_with(&["--json", "call", "boundary.check", "--stdin"], &input);
        let document: Value = serde_json::from_slice(&ran.stdout)
            .unwrap_or_else(|_| panic!("{}{}", super::text(&ran.stdout), super::text(&ran.stderr)));
        (ran.code, document)
    }
}

/// The capability's output in a `--json` report.
fn output(document: &Value) -> &Value {
    assert!(document.get("data").is_some(), "{document}");
    &document["data"]["output"]
}

/// A board with one boundary, `/boundaries/octo`, covering `github:octo/*`
/// with a pattern file that holds `acme-\d{3}`.
fn octo() -> Checked {
    let checked = Checked::new();
    let patterns = checked.patterns("octo.txt", &[r"acme-\d{3}"]);
    checked.boundary("octo", &["github:octo/*"], &patterns, &json!({}));
    checked
}

#[test]
fn matching_text_refuses_naming_boundary_line_and_match_and_clean_text_passes() {
    let checked = octo();
    let (code, refused) = checked.check("github:octo/board", "Fine.\nSee acme-123 here.\n");
    assert_eq!(code, 1, "{refused}");
    assert_eq!(refused["code"], "boundary::check::failed");
    assert_eq!(
        refused["fields"]["findings"],
        json!([{"boundary": "/boundaries/octo", "line": 2, "text": "acme-123"}])
    );
    let message = refused["message"].as_str().unwrap();
    assert!(
        message.contains(r#"/boundaries/octo line 2: "acme-123""#),
        "{message}"
    );
    assert!(
        !message.contains(r"\d"),
        "the pattern never shows: {message}"
    );
    let (code, passed) = checked.check("github:octo/board", "Fine.\nSee acme here.\n");
    assert_eq!(code, 0, "{passed}");
    assert_eq!(
        output(&passed),
        &json!({"boundaries": ["/boundaries/octo"], "note": null})
    );
}

#[test]
fn a_refusal_names_the_first_twenty_matches_and_its_fields_hold_every_one() {
    let checked = octo();
    let lines: Vec<String> = (100..125).map(|n| format!("acme-{n}")).collect();
    let (code, refused) = checked.check("github:octo/board", &lines.join("\n"));
    assert_eq!(code, 1, "{refused}");
    assert_eq!(refused["fields"]["findings"].as_array().unwrap().len(), 25);
    let message = refused["message"].as_str().unwrap();
    assert!(
        message.starts_with("25 match(es) stop this text"),
        "{message}"
    );
    assert!(
        message.contains("line 20: \"acme-119\"; and 5 more"),
        "{message}"
    );
    assert!(!message.contains("acme-120"), "{message}");
    let clean: Vec<String> = (100..125).map(|n| format!("acme {n}")).collect();
    let (code, passed) = checked.check("github:octo/board", &clean.join("\n"));
    assert_eq!(code, 0, "{passed}");
}

#[test]
fn a_destination_no_boundary_covers_passes_unchecked_with_a_note_and_a_covered_one_is_checked() {
    let checked = octo();
    let (code, passed) = checked.check("github:other/board", "acme-123");
    assert_eq!(code, 0, "{passed}");
    assert_eq!(
        output(&passed),
        &json!({
            "boundaries": [],
            "note": "no boundary under /boundaries/ covers github:other/board; nothing was checked",
        })
    );
    let (code, refused) = checked.check("github:octo/other", "acme-123");
    assert_eq!(code, 1, "{refused}");
    assert_eq!(refused["code"], "boundary::check::failed");
}

#[test]
fn a_destination_matches_without_case_and_only_a_trailing_star_matches_any_rest() {
    let checked = Checked::new();
    let patterns = checked.patterns("p.txt", &["secret"]);
    checked
        .boundary("star", &["GitHub:Octo/*"], &patterns, &json!({}))
        .boundary("exact", &["slack:Team"], &patterns, &json!({}));
    for to in [
        "github:octo/board",
        "GITHUB:OCTO/Board",
        "slack:team",
        "SLACK:TEAM",
    ] {
        let (code, refused) = checked.check(to, "a secret");
        assert_eq!(code, 1, "{to}: {refused}");
        assert_eq!(refused["code"], "boundary::check::failed", "{to}");
    }
    for to in ["github:octopus/board", "slack:team2", "slack:tea"] {
        let (code, passed) = checked.check(to, "a secret");
        assert_eq!(code, 0, "{to}: {passed}");
        assert_eq!(output(&passed)["boundaries"], json!([]), "{to}");
    }
}

#[test]
fn except_leaves_a_destination_under_to_unchecked_and_its_neighbour_is_checked() {
    let checked = Checked::new();
    let patterns = checked.patterns("p.txt", &["secret"]);
    checked.boundary(
        "octo",
        &["github:octo/*"],
        &patterns,
        &json!({"except": ["github:Octo/HQ"]}),
    );
    let (code, passed) = checked.check("github:octo/hq", "a secret");
    assert_eq!(code, 0, "{passed}");
    assert_eq!(output(&passed)["boundaries"], json!([]));
    let (code, refused) = checked.check("github:octo/board", "a secret");
    assert_eq!(code, 1, "{refused}");
    assert_eq!(refused["code"], "boundary::check::failed");
}

#[test]
fn a_missing_pattern_file_refuses_as_cannot_run_and_a_present_one_passes() {
    let checked = Checked::new();
    let missing = checked.files.path().join("gone.txt").display().to_string();
    checked.boundary("octo", &["github:octo/*"], &missing, &json!({}));
    let (code, refused) = checked.check("github:octo/board", "clean text");
    assert_eq!(code, 1, "{refused}");
    assert_eq!(refused["code"], "boundary::check::cannot_run");
    assert_eq!(refused["fields"]["boundary"], "/boundaries/octo");
    assert!(
        (refused["fields"]["error"].as_str().unwrap()).contains("gone.txt"),
        "{refused}"
    );
    checked.patterns("gone.txt", &["secret"]);
    let (code, passed) = checked.check("github:octo/board", "clean text");
    assert_eq!(code, 0, "{passed}");
}

#[test]
fn a_pattern_that_does_not_compile_refuses_as_cannot_run_and_one_that_does_passes() {
    let checked = Checked::new();
    let bad = checked.patterns("p.txt", &["secret", "acme-("]);
    checked.boundary("octo", &["github:octo/*"], &bad, &json!({}));
    let (code, refused) = checked.check("github:octo/board", "clean text");
    assert_eq!(code, 1, "{refused}");
    assert_eq!(refused["code"], "boundary::check::cannot_run");
    checked.patterns("p.txt", &["secret", r"acme-\("]);
    let (code, passed) = checked.check("github:octo/board", "clean text");
    assert_eq!(code, 0, "{passed}");
}

#[test]
fn a_path_without_rg_refuses_as_cannot_run_and_one_with_rg_passes() {
    let mut checked = octo();
    let (_bin, path) = without_rg();
    checked.board.path = path;
    let (code, refused) = checked.check("github:octo/board", "clean text");
    assert_eq!(code, 1, "{refused}");
    assert_eq!(refused["code"], "boundary::check::cannot_run");
    assert_eq!(refused["fields"]["boundary"], "/boundaries/octo");
    checked.board.path = with_rg();
    let (code, passed) = checked.check("github:octo/board", "clean text");
    assert_eq!(code, 0, "{passed}");
}

#[test]
fn a_program_named_rg_that_exits_1_without_ripgreps_answer_refuses_and_ripgrep_passes() {
    let mut checked = octo();
    let bin = Scenario::new();
    bin.write(
        "rg",
        Item::Executable("#!/bin/sh\necho 'no version is set' >&2\nexit 1\n"),
    );
    checked.board.path = format!("{}:{PATH}", bin.workdir().display());
    let (code, refused) = checked.check("github:octo/board", "acme-123");
    assert_eq!(code, 1, "{refused}");
    assert_eq!(refused["code"], "boundary::check::cannot_run");
    assert_eq!(refused["fields"]["error"], "no version is set\n");
    checked.board.path = with_rg();
    let (code, passed) = checked.check("github:octo/board", "clean text");
    assert_eq!(code, 0, "{passed}");
}

#[test]
fn an_invalid_entry_under_boundaries_refuses_before_any_program_runs_and_a_valid_one_passes() {
    let mut checked = octo();
    // No rg: a refusal that came after a program ran would be cannot_run.
    let (_bin, path) = without_rg();
    checked.board.path = path;
    let v1 = json!({"$type": "boundary/boundary/v1", "to": "github:octo/*"});
    checked.board.write("boundaries/old.json", &v1.to_string());
    let broken = json!({"$type": "boundary/boundary/v2", "to": [], "says": "x", "patterns": "/p"});
    checked
        .board
        .write("boundaries/broken.json", &broken.to_string());
    let (code, refused) = checked.check("github:other/board", "clean text");
    assert_eq!(code, 1, "{refused}");
    assert_eq!(refused["code"], "boundary::boundary::invalid");
    let named = refused["fields"]["boundaries"].as_object().unwrap();
    let paths: Vec<&String> = named.keys().collect();
    assert_eq!(
        paths,
        ["/boundaries/broken", "/boundaries/old"],
        "{refused}"
    );
    checked.board.delete("boundaries/old.json");
    checked.board.delete("boundaries/broken.json");
    checked.board.path = with_rg();
    let (code, passed) = checked.check("github:octo/board", "clean text");
    assert_eq!(code, 0, "{passed}");
}

#[test]
fn a_check_writes_no_commit_and_leaves_the_tree_as_it_was() {
    let checked = octo();
    checked.board.committing();
    let head = checked.board.head();
    let index = checked.board.board.index();
    let (code, _) = checked.check("github:octo/board", "acme-123");
    assert_eq!(code, 1);
    let (code, _) = checked.check("github:octo/board", "clean text");
    assert_eq!(code, 0);
    assert_eq!(checked.board.head(), head);
    assert_eq!(checked.board.board.index(), index);
}
