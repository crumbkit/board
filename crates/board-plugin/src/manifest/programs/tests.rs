use serde_json::{Value, json};

use board_model::PluginName;

use super::*;
use crate::Manifest;

/// A shipped plugin's manifest declaring `programs`.
fn manifest(programs: &Value) -> Value {
    json!({
        "$type": "board/plugin-manifest/v1",
        "name": "sweep",
        "version": "0.1.0",
        "description": "Sweeps.",
        "programs": programs,
    })
}

fn read(programs: &Value) -> Result<Programs, String> {
    Manifest::built_in(manifest(programs), board_validate::Schema::compile)
        .map(|manifest| manifest.programs)
        .map_err(|error| error.to_string())
}

/// `git log <range>` in the repository `repo`, with at most 20 seconds.
fn git_log() -> Value {
    json!({
        "git-log": {
            "program": "git",
            "args": ["log", "--oneline", {"name": "range", "kind": "pattern", "pattern": "[0-9a-f]+\\.\\.[0-9a-f]+"}],
            "directory": "repo",
            "timeout": 20,
        }
    })
}

fn given(value: &Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

#[test]
fn a_declaration_reads_with_its_attribute_name_program_and_timeout() {
    let programs = read(&git_log()).unwrap();
    let (name, declared) = programs.attribute("git_log").unwrap();
    assert_eq!(name.as_str(), "git-log");
    assert_eq!(declared.runs, Runs::Program("git".parse().unwrap()));
    assert_eq!(declared.timeout, Some(Duration::from_secs(20)));
    assert_eq!(programs.attributes(), ["git_log"]);
    assert!(programs.attribute("git-log").is_none());
}

#[test]
fn a_manifest_without_programs_or_needs_reads_with_neither() {
    let mut value = manifest(&json!({}));
    value.as_object_mut().unwrap().remove("programs");
    let read = Manifest::built_in(value, board_validate::Schema::compile).unwrap();
    assert_eq!(read.programs.attributes(), [] as [&str; 0]);
    assert_eq!(read.needs, [] as [PluginName; 0]);
}

#[test]
fn needs_lists_plugin_names_and_refuses_text_that_is_not_one() {
    let mut value = manifest(&json!({}));
    value["needs"] = json!(["tasks", "plans"]);
    let read = Manifest::built_in(value.clone(), board_validate::Schema::compile).unwrap();
    let names: Vec<&str> = read.needs.iter().map(PluginName::as_str).collect();
    assert_eq!(names, ["tasks", "plans"]);
    value["needs"] = json!(["Tasks"]);
    assert!(Manifest::built_in(value, board_validate::Schema::compile).is_err());
}

#[test]
fn filling_a_declaration_gives_its_arguments_in_order_and_its_directory() {
    let programs = read(&git_log()).unwrap();
    let (_, declared) = programs.attribute("git_log").unwrap();
    let filled = declared
        .fill(&given(&json!({"repo": "/work/repo", "range": "a1..b2"})))
        .unwrap();
    assert_eq!(filled.arguments, ["log", "--oneline", "a1..b2"]);
    assert_eq!(filled.directory, Some(PathBuf::from("/work/repo")));
}

#[test]
fn a_declaration_without_a_directory_fills_none() {
    let programs = read(&json!({"echo": {"program": "echo", "args": ["hi"]}})).unwrap();
    let (_, declared) = programs.attribute("echo").unwrap();
    let filled = declared.fill(&Map::new()).unwrap();
    assert_eq!(filled.arguments, ["hi"]);
    assert_eq!(filled.directory, None);
}

#[test]
fn a_missing_or_unknown_placeholder_is_refused_naming_it_and_the_exact_set_is_admitted() {
    let programs = read(&git_log()).unwrap();
    let (_, declared) = programs.attribute("git_log").unwrap();
    let missing = declared.fill(&given(&json!({"repo": "/r"}))).unwrap_err();
    assert_eq!(missing.placeholder(), "range");
    let unknown = declared
        .fill(&given(
            &json!({"repo": "/r", "range": "a..b", "colour": "red"}),
        ))
        .unwrap_err();
    assert_eq!(unknown.placeholder(), "colour");
    assert!(
        declared
            .fill(&given(&json!({"repo": "/r", "range": "a..b"})))
            .is_ok()
    );
}

#[test]
fn a_path_that_is_relative_or_has_a_dot_segment_is_refused_and_an_absolute_one_is_admitted() {
    let programs =
        read(&json!({"ls": {"program": "ls", "args": [{"name": "at", "kind": "path"}]}})).unwrap();
    let (_, declared) = programs.attribute("ls").unwrap();
    for bad in [
        json!("relative/path"),
        json!("/a/../b"),
        json!("/a/./b"),
        json!("/a/.."),
        json!(""),
        json!(3),
        json!("/a\u{0}b"),
    ] {
        let refused = declared.fill(&given(&json!({"at": bad})));
        assert_eq!(
            refused.map_err(|error| error.placeholder().to_owned()),
            Err("at".to_owned()),
            "{bad}"
        );
    }
    let admitted = declared.fill(&given(&json!({"at": "/a/b..c/.d"}))).unwrap();
    assert_eq!(admitted.arguments, ["/a/b..c/.d"]);
}

#[test]
fn an_integer_placeholder_refuses_a_string_or_a_fraction_and_admits_a_whole_number() {
    let programs = read(
        &json!({"head": {"program": "head", "args": ["-n", {"name": "lines", "kind": "integer"}]}}),
    )
    .unwrap();
    let (_, declared) = programs.attribute("head").unwrap();
    for bad in [json!("5"), json!(1.5), json!(true), json!(null)] {
        assert!(
            declared.fill(&given(&json!({"lines": bad}))).is_err(),
            "{bad}"
        );
    }
    let admitted = declared.fill(&given(&json!({"lines": -3}))).unwrap();
    assert_eq!(admitted.arguments, ["-n", "-3"]);
}

#[test]
fn a_pattern_placeholder_refuses_a_partial_match_and_admits_a_whole_one() {
    let programs = read(&git_log()).unwrap();
    let (_, declared) = programs.attribute("git_log").unwrap();
    for bad in ["a..b; rm -rf /", "xa..b", "a..b\n", "--all"] {
        let refused = declared.fill(&given(&json!({"repo": "/r", "range": bad})));
        assert!(refused.is_err(), "{bad}");
    }
    assert!(
        declared
            .fill(&given(&json!({"repo": "/r", "range": "0f..ab"})))
            .is_ok()
    );
}

/// A pattern as broad as `.+` cannot pass the program an option, such as
/// git's `--upload-pack`, since no pattern value may start with `-`.
#[test]
fn a_pattern_value_starting_with_a_dash_is_refused_whatever_the_pattern_and_its_twin_is_admitted() {
    let programs = read(&json!({
        "fetch": {
            "program": "git",
            "args": ["fetch", {"name": "remote", "kind": "pattern", "pattern": ".+"}],
        }
    }))
    .unwrap();
    let (_, declared) = programs.attribute("fetch").unwrap();
    for (refused, admitted) in [
        ("--upload-pack=touch /tmp/x", "origin"),
        ("-c", "c"),
        ("-", "origin-2"),
    ] {
        let error = declared
            .fill(&given(&json!({"remote": refused})))
            .unwrap_err();
        assert!(error.to_string().contains("not start with -"), "{error}");
        let filled = declared.fill(&given(&json!({"remote": admitted}))).unwrap();
        assert_eq!(filled.arguments, ["fetch", admitted]);
    }
}

#[test]
fn an_agent_declaration_names_its_variable_and_takes_no_arguments_or_directory() {
    let programs =
        read(&json!({"review": {"agent": "BOARD_REVIEW_AGENT", "timeout": 1740}})).unwrap();
    let (_, declared) = programs.attribute("review").unwrap();
    assert_eq!(
        declared.runs,
        Runs::Agent("BOARD_REVIEW_AGENT".parse().unwrap())
    );
    for bad in [
        json!({"review": {"agent": "BOARD_REVIEW_AGENT", "args": ["-p"]}}),
        json!({"review": {"agent": "BOARD_REVIEW_AGENT", "directory": "at"}}),
        json!({"review": {"agent": "BOARD_REVIEW_AGENT", "program": "claude"}}),
        json!({"review": {}}),
    ] {
        assert!(read(&bad).is_err(), "{bad}");
    }
}

#[test]
fn each_malformed_declaration_is_refused_and_its_corrected_twin_is_admitted() {
    let cases = [
        // A name that cannot be an attribute.
        (
            json!({"1x": {"program": "git"}}),
            json!({"x1": {"program": "git"}}),
        ),
        // A program that is neither a bare name nor an absolute path.
        (
            json!({"x": {"program": "bin/git"}}),
            json!({"x": {"program": "/usr/bin/git"}}),
        ),
        (
            json!({"x": {"program": ".."}}),
            json!({"x": {"program": "git"}}),
        ),
        // A placeholder name that is no keyword argument, or `stdin`.
        (
            json!({"x": {"program": "git", "args": [{"name": "a-b", "kind": "path"}]}}),
            json!({"x": {"program": "git", "args": [{"name": "a_b", "kind": "path"}]}}),
        ),
        (
            json!({"x": {"program": "git", "args": [{"name": "stdin", "kind": "path"}]}}),
            json!({"x": {"program": "git", "args": [{"name": "input", "kind": "path"}]}}),
        ),
        // A placeholder named twice.
        (
            json!({"x": {"program": "git", "args": [{"name": "a", "kind": "path"}, {"name": "a", "kind": "path"}]}}),
            json!({"x": {"program": "git", "args": [{"name": "a", "kind": "path"}, {"name": "b", "kind": "path"}]}}),
        ),
        // A pattern kind without its pattern, a pattern that does not
        // compile, and a pattern on another kind.
        (
            json!({"x": {"program": "git", "args": [{"name": "a", "kind": "pattern"}]}}),
            json!({"x": {"program": "git", "args": [{"name": "a", "kind": "pattern", "pattern": "[a-z]+"}]}}),
        ),
        (
            json!({"x": {"program": "git", "args": [{"name": "a", "kind": "pattern", "pattern": "[a-z"}]}}),
            json!({"x": {"program": "git", "args": [{"name": "a", "kind": "pattern", "pattern": "[a-z]"}]}}),
        ),
        (
            json!({"x": {"program": "git", "args": [{"name": "a", "kind": "path", "pattern": "x"}]}}),
            json!({"x": {"program": "git", "args": [{"name": "a", "kind": "path"}]}}),
        ),
        // A directory naming a placeholder of another kind.
        (
            json!({"x": {"program": "git", "args": [{"name": "a", "kind": "integer"}], "directory": "a"}}),
            json!({"x": {"program": "git", "args": [{"name": "a", "kind": "path"}], "directory": "a"}}),
        ),
        // A timeout outside 1 to 3,600 seconds.
        (
            json!({"x": {"program": "git", "timeout": 0}}),
            json!({"x": {"program": "git", "timeout": 3600}}),
        ),
        // An unknown field.
        (
            json!({"x": {"program": "git", "shell": true}}),
            json!({"x": {"program": "git"}}),
        ),
    ];
    for (refused, admitted) in cases {
        assert!(read(&refused).is_err(), "{refused}");
        assert!(
            read(&admitted).is_ok(),
            "{admitted}: {:?}",
            read(&admitted).err()
        );
    }
}
