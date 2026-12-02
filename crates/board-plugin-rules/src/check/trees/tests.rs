//! What `check` reports for a tree rule over a repository's docs and for an
//! exists rule over the repositories its paths name.

use board_scenario::Scenario;
use serde_json::{Value, json};

use crate::check::check;
use crate::check::tests::recording;

/// A `rules/rule/v2` tree rule on `paths` with `fields` added to its
/// checker.
fn tree(paths: &[&str], levels: &[u64], fields: &Value) -> String {
    let mut checker = json!({"check": "tree", "unit": "words", "levels": levels});
    for (name, value) in fields.as_object().unwrap() {
        checker[name] = value.clone();
    }
    json!({
        "$type": "rules/rule/v2",
        "requirement": "Each doc keeps within its level's budget.",
        "purpose": "P.",
        "paths": paths,
        "checker": checker,
    })
    .to_string()
}

/// A `rules/rule/v2` exists rule on `paths`.
fn exists(paths: &[&str]) -> String {
    json!({
        "$type": "rules/rule/v2",
        "requirement": "Each repository has docs/architecture.md.",
        "purpose": "P.",
        "paths": paths,
        "checker": {"check": "exists"},
    })
    .to_string()
}

/// `n` words.
fn words(n: usize) -> String {
    vec!["word"; n].join(" ")
}

/// The one row of `trees` in `output`.
fn row(output: &Value) -> &Value {
    let rows = output["trees"].as_array().expect("check lists trees");
    assert_eq!(rows.len(), 1, "{output}");
    &rows[0]
}

/// The doc at `level` of the tree: DOCS.md, then docs/a.md, docs/a/b.md
/// and docs/a/b/c.md.
fn at_level(level: usize) -> &'static str {
    ["DOCS.md", "docs/a.md", "docs/a/b.md", "docs/a/b/c.md"][level - 1]
}

#[test]
fn a_doc_over_its_levels_budget_fails_at_each_level_and_its_twin_at_the_budget_passes() {
    let levels = [4, 8, 16, 32];
    for level in 1..=4 {
        let budget = usize::try_from(levels[level - 1]).unwrap();
        let rule = tree(&["DOCS.md", "docs/*"], &levels, &json!({}));
        let over = words(budget + 1);
        let (_scenario, host) = recording(&[("rules/tree.json", &rule), (at_level(level), &over)]);
        let output = check(&host, &json!({})).unwrap();
        assert_eq!(output["passed"], false, "level {level}: {output}");
        assert_eq!(
            row(&output)["over_level"],
            json!([{"file": format!("/{}", at_level(level)), "level": level, "used": budget + 1, "max": budget}]),
            "level {level}"
        );
        let within = words(budget);
        let (_scenario, host) =
            recording(&[("rules/tree.json", &rule), (at_level(level), &within)]);
        let output = check(&host, &json!({})).unwrap();
        assert_eq!(output["passed"], true, "level {level}: {output}");
        let row = row(&output);
        assert_eq!(row["over_level"], json!([]));
        assert_eq!(
            (&row["files"], &row["repositories"]),
            (&json!(1), &json!(1))
        );
    }
}

#[test]
fn a_doc_at_level_5_fails_as_too_deep_and_a_readme_that_counts_at_level_4_passes() {
    let rule = tree(&["DOCS.md", "docs/*"], &[400, 800, 1600, 3200], &json!({}));
    let (_scenario, host) = recording(&[("rules/tree.json", &rule), ("docs/a/b/c/d.md", "deep")]);
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], false, "{output}");
    assert_eq!(
        row(&output)["too_deep"],
        json!([{"file": "/docs/a/b/c/d.md", "level": 5}])
    );
    let (_scenario, host) = recording(&[
        ("rules/tree.json", &rule),
        ("docs/a/b/c/README.md", &words(3200)),
    ]);
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], true, "{output}");
    assert_eq!(row(&output)["too_deep"], json!([]));
}

#[test]
fn a_readme_counts_at_its_folders_level_so_its_budget_is_that_levels() {
    let rule = tree(&["docs/*"], &[4, 8, 16, 32], &json!({}));
    let (_scenario, host) =
        recording(&[("rules/tree.json", &rule), ("docs/a/README.md", &words(9))]);
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(
        row(&output)["over_level"],
        json!([{"file": "/docs/a/README.md", "level": 2, "used": 9, "max": 8}])
    );
}

#[test]
fn an_excluded_file_is_not_counted_and_its_twin_without_the_exclusion_is_too_deep() {
    let files = |fields: &Value| {
        let rule = tree(&["DOCS.md", "docs/*"], &[400, 800, 1600, 3200], fields);
        recording(&[
            ("rules/tree.json", &rule),
            ("docs/decisions/a/b/c/0001.md", "an old decision"),
            ("docs/a.md", "fine"),
        ])
    };
    let (_scenario, host) = files(&json!({"exclude": ["docs/decisions/*"]}));
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], true, "{output}");
    assert_eq!(row(&output)["files"], 1);
    let (_scenario, host) = files(&json!({}));
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], false, "{output}");
    assert_eq!(
        row(&output)["too_deep"],
        json!([{"file": "/docs/decisions/a/b/c/0001.md", "level": 6}])
    );
}

#[test]
fn an_unreached_doc_and_a_broken_link_are_reported_and_a_link_inside_a_fence_is_not_followed() {
    let rule = tree(
        &["DOCS.md", "docs/*"],
        &[400, 800, 1600, 3200],
        &json!({"links": true}),
    );
    let docs = "# Docs\n\n- [A](docs/a.md)\n- [Gone](docs/gone.md#part)\n- [Site](https://example.com/x.md)\n- [Here](#docs)\n\n```text\n[C](docs/c.md)\n[Fenced](docs/fenced-gone.md)\n```\n";
    let (_scenario, host) = recording(&[
        ("rules/tree.json", &rule),
        ("DOCS.md", docs),
        (
            "docs/a.md",
            "See [B](a/b.md) and [the code](../src/main.rs).",
        ),
        ("docs/a/b.md", "Back to [the map](../../DOCS.md)."),
        ("docs/c.md", "Only a fence names me."),
        ("docs/orphan.md", "No one links here."),
        ("src/main.rs", "fn main() {}"),
    ]);
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], false, "{output}");
    let row = row(&output);
    assert_eq!(row["unreached"], json!(["/docs/c.md", "/docs/orphan.md"]));
    assert_eq!(
        row["broken_links"],
        json!([{"file": "/DOCS.md", "line": 4, "target": "docs/gone.md#part"}])
    );
}

#[test]
fn a_tree_whose_docs_all_link_from_the_map_passes_with_links_on() {
    let rule = tree(&["DOCS.md", "docs/*"], &[400, 800], &json!({"links": true}));
    let (_scenario, host) = recording(&[
        ("rules/tree.json", &rule),
        ("DOCS.md", "[A](docs/a.md) and [the folder](docs/b/)"),
        ("docs/a.md", "A."),
        ("docs/b/README.md", "B."),
    ]);
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], true, "{output}");
    let row = row(&output);
    assert_eq!(
        (&row["unreached"], &row["broken_links"]),
        (&json!([]), &json!([]))
    );
}

#[test]
fn a_row_lists_at_most_20_findings_and_counts_the_rest_in_omitted() {
    let rule = tree(&["docs/*"], &[400, 800, 1600, 3200], &json!({}));
    let deep: Vec<(String, &str)> = (0..25)
        .map(|n| (format!("docs/a/b/c/d/{n:02}.md"), "deep"))
        .collect();
    let mut files: Vec<(&str, &str)> = vec![("rules/tree.json", &rule)];
    files.extend(deep.iter().map(|(path, text)| (path.as_str(), *text)));
    let (_scenario, host) = recording(&files);
    let output = check(&host, &json!({})).unwrap();
    let row = row(&output);
    assert_eq!(row["too_deep"].as_array().unwrap().len(), 20, "{row}");
    assert_eq!(row["omitted"]["too_deep"], 5, "{row}");
    assert_eq!(row["omitted"]["over_level"], 0, "{row}");
    let (_scenario, host) = recording(&files[..2]);
    assert_eq!(
        row_of(&check(&host, &json!({})).unwrap())["omitted"],
        Value::Null
    );
}

/// [`row`], owning its value.
fn row_of(output: &Value) -> Value {
    row(output).clone()
}

#[test]
fn a_tree_in_a_mounted_repository_counts_levels_from_the_repositorys_root() {
    let library = Scenario::new();
    let commit = library.commit(&[("DOCS.md", "map"), ("docs/a/b/c/d.md", "deep")]);
    let pointer = board_scenario::seed::mount_of(&library.path(), commit);
    let rule = tree(
        &["repos/lib/DOCS.md", "repos/lib/docs/*"],
        &[400, 800, 1600, 3200],
        &json!({"exclude": ["docs/decisions/*"]}),
    );
    let (_scenario, host) = recording(&[("repos/lib.json", &pointer), ("rules/tree.json", &rule)]);
    let output = check(&host, &json!({"path": "/repos/lib"})).unwrap();
    assert_eq!(
        row(&output)["too_deep"],
        json!([{"file": "/repos/lib/docs/a/b/c/d.md", "level": 5}])
    );
}

/// A board mounting `lib`, which holds `docs/architecture.md`, and `bare`,
/// which holds only a README, with an exists rule over both.
fn two_repositories() -> (Scenario, Scenario, Scenario, crate::check::tests::Recording) {
    let lib = Scenario::new();
    let lib_commit = lib.commit(&[("docs/architecture.md", "The parts.")]);
    let bare = Scenario::new();
    let bare_commit = bare.commit(&[("README.md", "Hello.")]);
    let rule = exists(&[
        "repos/lib/docs/architecture.md",
        "repos/lib/docs/architecture/*",
        "repos/bare/docs/architecture.md",
        "repos/bare/docs/architecture/*",
    ]);
    let (scenario, host) = recording(&[
        (
            "repos/lib.json",
            &board_scenario::seed::mount_of(&lib.path(), lib_commit),
        ),
        (
            "repos/bare.json",
            &board_scenario::seed::mount_of(&bare.path(), bare_commit),
        ),
        ("rules/exists.json", &rule),
    ]);
    (lib, bare, scenario, host)
}

#[test]
fn an_exists_rule_fails_for_a_repository_with_no_matching_file_and_its_row_is_present() {
    let (_lib, _bare, _scenario, host) = two_repositories();
    for path in ["/", "/repos", "/repos/bare"] {
        let output = check(&host, &json!({"path": path})).unwrap();
        assert_eq!(output["passed"], false, "{path}: {output}");
        let row = row(&output);
        assert_eq!(row["check"], "exists");
        assert_eq!(row["missing"], json!(["/repos/bare"]), "{path}");
        let stated: Vec<&Value> = (output["stated"].as_array().unwrap().iter())
            .map(|item| &item["rule"])
            .collect();
        assert!(stated.is_empty(), "{path}: {output}");
    }
}

#[test]
fn an_exists_rule_passes_for_a_repository_that_holds_a_matching_file() {
    let (_lib, _bare, _scenario, host) = two_repositories();
    let output = check(&host, &json!({"path": "/repos/lib"})).unwrap();
    assert_eq!(output["passed"], true, "{output}");
    let row = row(&output);
    assert_eq!(
        (&row["missing"], &row["repositories"]),
        (&json!([]), &json!(1))
    );
}

#[test]
fn a_v1_budget_rule_beside_a_tree_rule_reads_as_before() {
    let budget = json!({
        "$type": "rules/rule/v1",
        "requirement": "R.",
        "purpose": "P.",
        "paths": ["docs/*"],
        "checker": {"check": "budget", "unit": "words", "max": 1, "per": "file"},
    })
    .to_string();
    let rule = tree(&["docs/*"], &[400, 800], &json!({}));
    let (_scenario, host) = recording(&[
        ("rules/budget.json", &budget),
        ("rules/tree.json", &rule),
        ("docs/a.md", "two words"),
    ]);
    let output = check(&host, &json!({})).unwrap();
    let measured = &output["measured"][0];
    assert_eq!(
        (&measured["rule"], &measured["used"]),
        (&json!("/rules/budget"), &json!(2))
    );
    assert_eq!(row(&output)["rule"], "/rules/tree");
}

#[test]
fn a_doc_board_cannot_read_is_unreadable_and_fails_the_rule_and_its_readable_twin_passes() {
    let rule = tree(&["docs/*"], &[400, 800], &json!({}));
    for (text, readable) in [("{\"$type\": ", false), ("{\"a\": 1}", true)] {
        let (_scenario, host) = recording(&[("rules/tree.json", &rule), ("docs/a.json", text)]);
        let output = check(&host, &json!({})).unwrap();
        let row = row(&output);
        assert_eq!(output["passed"], readable, "{output}");
        let files: Vec<&Value> = (row["unreadable"].as_array().unwrap().iter())
            .map(|item| &item["file"])
            .collect();
        if readable {
            assert!(files.is_empty(), "{row}");
        } else {
            assert_eq!(files, [&json!("/docs/a")], "{row}");
        }
    }
}

#[test]
fn a_doc_that_is_not_utf8_counts_against_its_budget_and_no_link_in_it_is_followed() {
    let rule = tree(&["DOCS.md", "docs/*"], &[400, 3], &json!({"links": true}));
    let scenario = Scenario::new();
    scenario.write(
        "docs/bin.md",
        board_scenario::Item::Bytes(b"\xff\xfe [B](b.md) one two"),
    );
    let host = crate::check::tests::enabling_in(
        &scenario,
        &["controls"],
        &[
            ("rules/tree.json", &rule),
            ("DOCS.md", "[Bin](docs/bin.md)"),
            ("docs/b.md", "Linked from bin."),
        ],
    );
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], false, "{output}");
    let row = row(&output);
    assert_eq!(
        row["over_level"],
        json!([{"file": "/docs/bin.md", "level": 2, "used": 4, "max": 3}]),
        "{row}"
    );
    assert_eq!(row["unreached"], json!(["/docs/b.md"]), "{row}");
    assert_eq!(row["unreadable"], json!([]), "{row}");
}

#[test]
fn an_image_or_svg_under_docs_is_not_measured_or_unreached_and_its_markdown_twin_is() {
    let rule = tree(&["DOCS.md", "docs/*"], &[400, 3], &json!({"links": true}));
    let (_scenario, host) = recording(&[
        ("rules/tree.json", &rule),
        (
            "DOCS.md",
            "[A](docs/a.md) shows ![the logo](docs/logo.svg).",
        ),
        ("docs/a.md", "A."),
        ("docs/logo.svg", "<svg> one two three four five </svg>"),
        ("docs/wide.svg", "<svg> one two three four five </svg>"),
        ("docs/deep/plot.png", "not really a png"),
        ("docs/wide.md", "one two three four five"),
        ("docs/deep/plot.md", "A plot."),
    ]);
    let output = check(&host, &json!({})).unwrap();
    assert_eq!(output["passed"], false, "{output}");
    let row = row(&output);
    assert_eq!(
        row["over_level"],
        json!([{"file": "/docs/wide.md", "level": 2, "used": 5, "max": 3}]),
        "{row}"
    );
    assert_eq!(
        row["too_deep"],
        json!([{"file": "/docs/deep/plot.md", "level": 3}]),
        "{row}"
    );
    assert_eq!(
        row["unreached"],
        json!(["/docs/deep/plot.md", "/docs/wide.md"]),
        "{row}"
    );
    assert_eq!(row["broken_links"], json!([]), "{row}");
    assert_eq!(row["files"], 4, "{row}");
}

#[test]
fn a_tree_rule_counting_lines_fails_a_doc_over_its_level_and_its_twin_at_the_budget_passes() {
    for (text, passed) in [
        ("one\ntwo\nthree\n", false),
        ("one two\nthree four\n", true),
    ] {
        let (_scenario, host) = recording(&[
            ("DOCS.md", text),
            (
                "rules/tree.json",
                &tree(&["DOCS.md"], &[2], &json!({"unit": "lines"})),
            ),
        ]);
        let output = check(&host, &json!({})).unwrap();
        assert_eq!(output["passed"], passed, "{output}");
    }
}
