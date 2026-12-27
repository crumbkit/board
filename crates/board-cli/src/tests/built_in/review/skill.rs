//! The brief and the report that the review skill tells an agent to write,
//! taken from the SKILL.md that Board ships and put on a board with
//! `--strict`, as the skill says, so an edit that breaks either example, or
//! drops `--strict` from it, fails here.

use super::*;
use crate::skills::SKILLS;

/// The path and the record of each `echo '<record>' | board -C <board> put
/// --strict <path>` line in the shipped SKILL.md, with the placeholders an
/// agent must replace filled in.
fn examples() -> Vec<(String, Value)> {
    let skill = (SKILLS.iter())
        .find(|skill| skill.name == "review")
        .expect("review is embedded");
    let (_, bytes) = (skill.files.iter())
        .find(|(path, _)| *path == "SKILL.md")
        .expect("review embeds its SKILL.md");
    (text(bytes).lines())
        .filter_map(|line| {
            line.trim()
                .strip_prefix("echo '")?
                .split_once("' | board -C <board> put --strict ")
        })
        .map(|(record, path)| (filled(path), serde_json::from_str(&filled(record)).unwrap()))
        .collect()
}

/// `example` with a review's name, full commit ids and a patch id in place
/// of their placeholders.
fn filled(example: &str) -> String {
    example
        .replace("<id>", "sync")
        .replace("<base>", &"a".repeat(40))
        .replace("<head>", &"b".repeat(40))
        .replace("<patch id>", &"c".repeat(40))
}

#[test]
fn the_skills_example_brief_and_report_are_accepted_and_the_report_without_patch_ids_is_refused_strictly()
 {
    let repo = Repo::new();
    let put = |path: &str, record: &Value| {
        repo.run_reading(
            &["put", "--strict", path],
            &[],
            record.to_string().as_bytes(),
        )
    };
    let examples = examples();
    let [(brief_path, brief), (report_path, report)] = examples.as_slice() else {
        panic!("SKILL.md holds one example brief and one example report: {examples:?}");
    };
    assert_eq!(
        (brief_path.as_str(), report_path.as_str()),
        ("/reviews/sync/brief", "/reviews/sync/report")
    );
    assert_eq!(brief["$type"], "review/brief/v1");
    assert_eq!(report["$type"], "review/report/v1");

    for (path, record) in &examples {
        let accepted = put(path, record);
        assert_eq!(accepted.code, 0, "{}", text(&accepted.stderr));
    }
    assert_eq!(
        repo.checked(),
        codes(&[
            ("/reviews/sync/brief", None),
            ("/reviews/sync/report", None)
        ])
    );

    let mut without = report.clone();
    let removed = without.as_object_mut().unwrap().remove("patch_ids");
    assert!(removed.is_some(), "the example report holds patch_ids");
    let refused = repo.run_reading(
        &["put", "--strict", "/reviews/without/report"],
        &[],
        without.to_string().as_bytes(),
    );
    let stderr = text(&refused.stderr);
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (1, Some("board::record::invalid")),
        "{stderr}"
    );
    assert!(stderr.contains(r#"add "patch_ids""#), "{stderr}");
}

#[test]
fn a_report_with_a_wrong_verdict_severity_or_field_is_refused_strictly_with_the_values_it_allows() {
    let repo = Repo::new();
    let examples = examples();
    let Some((_, report)) = examples.get(1) else {
        panic!("SKILL.md holds an example report: {examples:?}");
    };
    let mut wrong = report.clone();
    wrong["verdict"] = "pass".into();
    wrong["findings"][0]["severity"] = "nit".into();
    wrong["notes"] = "a summary the schema has no field for".into();
    let refused = repo.run_reading(
        &["put", "--strict", "/reviews/wrong/report"],
        &[],
        wrong.to_string().as_bytes(),
    );
    let stderr = text(&refused.stderr);
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (1, Some("board::record::invalid")),
        "{stderr}"
    );
    for allowed in [
        r#""pass" is not allowed; use one of "approve", "changes", "comment""#,
        r#""nit" is not allowed; use one of "high", "medium", "low""#,
        r#"drop "notes""#,
    ] {
        assert!(stderr.contains(allowed), "{allowed} in {stderr}");
    }
    assert_eq!(repo.checked(), codes(&[]));
}
