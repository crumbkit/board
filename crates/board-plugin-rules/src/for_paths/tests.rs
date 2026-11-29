//! `for-paths` answers as the per-path reading it replaced answers, and
//! reads the controls and the files once, however many paths it is asked.

use std::fs;
use std::path::Path;

use board_scenario::Scenario;
use serde_json::json;

use super::*;
use crate::check::tests::{Call, Recording, enabling, enabling_in};

/// The reading `for-paths` made before it read the files once: each
/// pattern in its own queries and each file in its own refs call. It is
/// kept here so the tests can show the two give the same answer.
mod per_path {
    use std::collections::{BTreeMap, BTreeSet};

    use board_model::LogicalPath;
    use board_ops::{Host, PluginError, literal};
    use serde_json::Value;

    use super::super::{Applying, Input, Output};
    use crate::check::read;
    use crate::for_path;
    use crate::glob;
    use crate::index::{self, Control, FILES};
    use crate::overlap::overlap;
    use crate::records::{Checker, RULE_TYPES};
    use crate::summary::summary;
    use crate::version;

    pub(super) fn for_paths(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
        let Input { paths } = PluginError::read_input("rules", "for-paths", input)?;
        let mut controls = index::controls(host)?;
        let (mut holding, mut beneath) = (Vec::new(), Vec::new());
        for path in &paths {
            if path.contains(['*', '?', '[']) {
                let prefix = glob::prefix(path);
                holding.push(prefix.to_owned());
                beneath.push(prefix.to_owned());
            } else {
                holding.push(path.clone());
            }
        }
        let read = index::Mounts {
            holding: &holding,
            beneath: &beneath,
            held: false,
        };
        let mut own = index::own(host, &read, &controls)?;
        let mut reached: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for path in paths.iter().filter(|path| seen.insert(*path)) {
            let applying = if path.contains(['*', '?', '[']) {
                let pattern = path.strip_prefix('/').unwrap_or(path);
                let mut applying = globbed(host, pattern)?;
                applying.extend(
                    (controls.iter().chain(&own.controls))
                        .filter(|(_, control)| {
                            (control.paths.iter().flatten()).any(|glob| overlap(pattern, glob))
                        })
                        .map(|(logical, _)| logical.clone()),
                );
                applying.extend(
                    (own.controls.iter())
                        .filter(|(_, control)| !named(control, pattern).is_empty())
                        .map(|(logical, _)| logical.clone()),
                );
                applying
            } else {
                for_path::applying(host, path, &own.controls)?
            };
            for control in applying {
                reached.entry(control).or_default().push(path.clone());
            }
        }
        let owned: BTreeSet<String> = own.controls.keys().cloned().collect();
        own.merge_into(&mut controls);
        let mut found = versions_found(host, &reached, &controls, &owned)?;
        let controls = (reached.into_iter())
            .filter_map(|(logical, matched)| {
                let control = controls.remove(&logical)?;
                Some(Applying {
                    close: control.kind().close(&logical),
                    owed_by: control.owed(),
                    versions_found: found.remove(&logical),
                    shadows: own.shadowed(&logical),
                    rule: logical,
                    summary: (control.summary).unwrap_or_else(|| summary(&control.requirement)),
                    matched,
                })
            })
            .collect();
        let output = Output {
            rules: controls,
            warnings: own.warnings(),
        };
        Ok(serde_json::to_value(output).unwrap())
    }

    fn named(control: &Control, pattern: &str) -> Vec<String> {
        (control.applies_to.iter().flatten())
            .filter(|target| glob::glob(pattern, target.trim_start_matches('/')))
            .cloned()
            .collect()
    }

    fn globbed(host: &dyn Host, pattern: &str) -> Result<BTreeSet<String>, PluginError> {
        let pattern = literal(pattern);
        let sql = format!(
            "WITH planned AS MATERIALIZED (SELECT full FROM {FILES} WHERE full GLOB {pattern}) \
             SELECT r.logical FROM records r, json_each(r.body, '$.paths') p \
             WHERE r.type IN {RULE_TYPES} AND r.source = 'worktree' \
             AND EXISTS (SELECT 1 FROM planned WHERE full GLOB p.value) \
             UNION SELECT r.logical FROM records r, json_each(r.body, '$.applies_to') a \
             WHERE r.type IN {RULE_TYPES} AND r.source = 'worktree' \
             AND substr(a.value, 2) GLOB {pattern}"
        );
        index::first_strings(host, &sql)
    }

    fn versions_found(
        host: &dyn Host,
        reached: &BTreeMap<String, Vec<String>>,
        controls: &BTreeMap<String, Control>,
        own: &BTreeSet<String>,
    ) -> Result<BTreeMap<String, usize>, PluginError> {
        let mut files: BTreeMap<&str, BTreeSet<LogicalPath>> = BTreeMap::new();
        let mut unknown: BTreeSet<&str> = BTreeSet::new();
        let mut empty: BTreeMap<&str, bool> = BTreeMap::new();
        for (logical, matched) in reached {
            let Some(Checker::Version(_)) =
                controls.get(logical).and_then(|each| each.checker.as_ref())
            else {
                continue;
            };
            let reaching = files.entry(logical.as_str()).or_default();
            for path in matched {
                if path.contains(['*', '?', '[']) {
                    let pattern = path.strip_prefix('/').unwrap_or(path);
                    if !empty.contains_key(pattern) {
                        empty.insert(pattern, matches_nothing(host, pattern)?);
                    }
                    if empty[pattern] {
                        unknown.insert(logical);
                    }
                    if own.contains(logical) {
                        reaching.extend(own_files(host, &controls[logical], pattern)?);
                    } else {
                        reaching.extend(matched_files(host, logical, pattern)?);
                    }
                } else if let Ok(file) = path.parse() {
                    reaching.insert(file);
                } else {
                    unknown.insert(logical);
                }
            }
        }
        let reads = read(host, files.values().flatten().collect())?;
        let mut found = BTreeMap::new();
        for (logical, reaching) in &files {
            let Some(Checker::Version(rule)) = &controls[*logical].checker else {
                continue;
            };
            let texts: Option<Vec<&Vec<u8>>> = (reaching.iter())
                .map(|file| reads.get(file)?.as_ref().ok())
                .collect();
            let (Some(texts), false) = (texts, unknown.contains(logical)) else {
                continue;
            };
            let expression = version::compile(logical, rule)?;
            let count = (texts.into_iter())
                .map(|data| version::found(&expression, &String::from_utf8_lossy(data)))
                .sum();
            found.insert((*logical).to_owned(), count);
        }
        Ok(found)
    }

    fn matches_nothing(host: &dyn Host, pattern: &str) -> Result<bool, PluginError> {
        let sql = format!(
            "SELECT full FROM {FILES} WHERE full GLOB {} LIMIT 1",
            literal(pattern)
        );
        let first: Vec<String> = index::first_strings(host, &sql)?;
        Ok(first.is_empty())
    }

    fn own_files(
        host: &dyn Host,
        control: &Control,
        pattern: &str,
    ) -> Result<Vec<LogicalPath>, PluginError> {
        let sql = format!(
            "SELECT logical, full FROM {FILES} WHERE full GLOB {} AND logical IS NOT NULL",
            literal(pattern)
        );
        let planned: Vec<(String, String)> = index::string_pairs(host, &sql)?;
        let mut found: BTreeSet<LogicalPath> = (planned.into_iter())
            .filter(|(_, full)| (control.paths.iter().flatten()).any(|glob| glob::glob(glob, full)))
            .filter_map(|(file, _)| file.parse().ok())
            .collect();
        found.extend(
            named(control, pattern)
                .iter()
                .filter_map(|file| file.parse().ok()),
        );
        Ok(found.into_iter().collect())
    }

    fn matched_files(
        host: &dyn Host,
        control: &str,
        pattern: &str,
    ) -> Result<Vec<LogicalPath>, PluginError> {
        let (control, pattern) = (literal(control), literal(pattern));
        let sql = format!(
            "WITH planned AS MATERIALIZED (SELECT logical, full FROM {FILES} \
             WHERE full GLOB {pattern} AND logical IS NOT NULL) \
             SELECT f.logical FROM records r, json_each(r.body, '$.paths') p, planned f \
             WHERE r.logical = {control} AND r.type IN {RULE_TYPES} \
             AND r.source = 'worktree' AND f.full GLOB p.value \
             UNION SELECT a.value FROM records r, json_each(r.body, '$.applies_to') a \
             WHERE r.logical = {control} AND r.type IN {RULE_TYPES} \
             AND r.source = 'worktree' AND substr(a.value, 2) GLOB {pattern}"
        );
        let found: Vec<String> = index::first_strings(host, &sql)?;
        Ok(found.iter().filter_map(|file| file.parse().ok()).collect())
    }
}

/// A `rules/rule/v1` record with `fields` added to its requirement and
/// purpose.
fn rule(fields: &Value) -> String {
    let mut record = json!({"$type": "rules/rule/v1", "requirement": "R.", "purpose": "P."});
    for (name, value) in fields.as_object().unwrap() {
        record[name] = value.clone();
    }
    record.to_string()
}

/// A version checker that wants at least 1.2, captured from `v<version>`.
fn pinned() -> Value {
    json!({"check": "version", "at_least": "1.2", "capture": "v([0-9.]+)"})
}

/// Every file under `root` but `.git`, by its path from `root`.
fn tree(root: &Path, at: &Path, found: &mut Vec<(String, String)>) {
    for entry in fs::read_dir(at).unwrap() {
        let path = entry.unwrap().path();
        if path.file_name().is_some_and(|name| name == ".git") {
            continue;
        }
        if path.is_dir() {
            tree(root, &path, found);
        } else {
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned();
            found.push((name, fs::read_to_string(&path).unwrap()));
        }
    }
}

/// A repository that enables rules and holds `files`, committed, and the
/// mount record that pins its commit.
fn library(files: &[(&str, &str)]) -> (Scenario, String) {
    let library = Scenario::new();
    enabling_in(&library, &["rules"], files);
    let mut found = Vec::new();
    tree(library.workdir(), library.workdir(), &mut found);
    let committed: Vec<(&str, &str)> = (found.iter())
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let commit = library.commit(&committed);
    let pointer = board_scenario::seed::mount_of(&library.path(), commit);
    (library, pointer)
}

/// A board with rules on files and on patterns, by `applies_to`, two
/// version rules, an obligation, a link to `docs`, and a mounted repository
/// at /repos/app with rules of its own, one of which the board's
/// /rules/app/one hides and which mounts /repos/app/repos/inner in turn.
/// It also holds a file whose name differs from another only by case, a
/// file whose path is malformed, and rules whose paths name a folder or
/// use a character set or `?`.
fn board() -> (Scenario, Scenario, Scenario, Recording) {
    let (inner, inner_pointer) = library(&[
        ("lib/x.rs", "// v1.4"),
        ("rules/inner.json", &rule(&json!({"paths": ["lib/*"]}))),
    ]);
    let (library, pointer) = library(&[
        ("repos/inner.json", &inner_pointer),
        ("src/main.rs", "fn main() {} // v1.1"),
        ("docs/a.md", "Docs."),
        ("rules/small.json", &rule(&json!({"paths": ["src/*"]}))),
        (
            "rules/pinned.json",
            &rule(&json!({"paths": ["src/*.rs"], "checker": pinned()})),
        ),
        ("rules/one.json", &rule(&json!({"paths": ["src/*"]}))),
        (
            "rules/named.json",
            &rule(&json!({"applies_to": ["/docs/a.md"]})),
        ),
    ]);
    let files = [
        ("docs/a.md", "One v1.0 here.".to_owned()),
        ("docs/b.md", "Two v1.3 here.".to_owned()),
        ("crates/store/src/lib.rs", "//! Store.".to_owned()),
        ("crates/store/Cargo.toml", "version = \"v2.0\"".to_owned()),
        (
            "alias.json",
            r#"{"$type": "board/mount/v1", "path": "/docs"}"#.to_owned(),
        ),
        ("repos/app.json", pointer),
        ("rules/docs.json", rule(&json!({"paths": ["docs/*.md"]}))),
        ("rules/rust.json", rule(&json!({"paths": ["crates/*.rs"]}))),
        (
            "rules/manifests.json",
            rule(&json!({"paths": ["crates/*/Cargo.toml"], "checker": pinned()})),
        ),
        (
            "rules/versions.json",
            rule(&json!({"paths": ["docs/*"], "checker": pinned()})),
        ),
        (
            "rules/named.json",
            rule(&json!({"applies_to": ["/docs/b.md", "/crates/store/Cargo.toml"]})),
        ),
        (
            "rules/owed.json",
            rule(&json!({"paths": ["repos/app/src/*"], "kind": "obligation"})),
        ),
        (
            "rules/app/one.json",
            rule(&json!({"paths": ["repos/app/src/*"]})),
        ),
        (
            "rules/new.json",
            rule(&json!({"paths": ["crates/new/*.rs"]})),
        ),
        ("docs/Upper.md", "Upper v1.5.".to_owned()),
        ("docs/hidden\u{200b}name.md", "Hidden.".to_owned()),
        (
            "rules/folder.json",
            rule(&json!({"paths": ["crates/store"]})),
        ),
        ("rules/slash.json", rule(&json!({"paths": ["docs/"]}))),
        ("rules/set.json", rule(&json!({"paths": ["docs/[ab].md"]}))),
        (
            "rules/one-char.json",
            rule(&json!({"paths": ["docs/?.md"], "checker": pinned()})),
        ),
        ("rules/case.json", rule(&json!({"paths": ["docs/U*"]}))),
    ];
    let files: Vec<(&str, &str)> = (files.iter())
        .map(|(path, text)| (*path, text.as_str()))
        .collect();
    let (scenario, host) = enabling(&["rules"], &files);
    (scenario, library, inner, host)
}

/// The asked sets the tests compare the two readings over.
const ASKED: [&[&str]; 15] = [
    &["/docs/a.md"],
    &["/alias/a.md", "/docs/new.md", "/docs/new.txt"],
    &["/crates/store/**", "/crates/store/src/lib.rs"],
    &["/docs/**", "/docs/a.md", "/docs/**"],
    &["/crates/new/**", "/crates/new/src/*.rs"],
    &[
        "/repos/app/**",
        "/repos/app/src/main.rs",
        "/repos/app/docs/a.md",
    ],
    &["/**"],
    &[
        "/docs/*.md",
        "/crates/*/Cargo.toml",
        "/repos/app/src/*.rs",
        "/alias/b.md",
        "/docs/a.md/beneath",
    ],
    &[
        "/docs/[ab].md",
        "/docs/[^a].md",
        "/crates/[s]tore/**",
        "/docs/[A-Z]*",
    ],
    &[
        "/docs/?.md",
        "/docs/??.md",
        "/crates/stor?/**",
        "/rules/?ase*",
    ],
    &[
        "/DOCS/a.md",
        "/docs/A.md",
        "/Docs/**",
        "/docs/upper.md",
        "/docs/Upper.md",
    ],
    &["/docs/hidden*", "/docs/*name.md", "/**/*.md"],
    &[
        "/repos/app/repos/inner/**",
        "/repos/app/repos/inner/lib/x.rs",
        "/repos/app/repos/*/lib/*",
    ],
    &["/crates/store", "/crates/store/**", "/docs", "/docs/"],
    &[
        "/rules/do*",
        "/repos/ap*",
        "/alias.j*",
        "/rules/app.js*",
        "/repos/app/rules/sm*",
    ],
];

#[test]
fn for_paths_gives_the_answer_the_per_path_reading_gave_for_every_kind_of_rule_and_path() {
    let (_scenario, _library, _inner, host) = board();
    for paths in ASKED {
        let input = json!({ "paths": paths });
        let outcome = |given: Result<Value, PluginError>| {
            given.map_err(|refused| format!("{}: {}", refused.code, refused.message))
        };
        let before = outcome(per_path::for_paths(&host, &input));
        let after = outcome(for_paths(&host, &input));
        assert_eq!(after, before, "{paths:?}");
    }
    let whole = for_paths(&host, &json!({"paths": ASKED[6]})).unwrap();
    let rules: Vec<&str> = (whole["rules"].as_array().unwrap().iter())
        .map(|item| item["rule"].as_str().unwrap())
        .collect();
    assert_eq!(
        rules,
        [
            "/repos/app/repos/inner/rules/inner",
            "/repos/app/rules/named",
            "/repos/app/rules/pinned",
            "/repos/app/rules/small",
            "/rules/app/one",
            "/rules/case",
            "/rules/docs",
            "/rules/folder",
            "/rules/manifests",
            "/rules/named",
            "/rules/new",
            "/rules/one-char",
            "/rules/owed",
            "/rules/rust",
            "/rules/set",
            "/rules/slash",
            "/rules/versions",
        ],
        "{whole}"
    );
}

#[test]
fn a_version_rule_counts_the_versions_its_files_pin_and_a_shadowing_rule_names_what_it_hides() {
    let (_scenario, _library, _inner, host) = board();
    let output = for_paths(
        &host,
        &json!({"paths": ["/docs/**", "/crates/*/Cargo.toml", "/repos/app/**"]}),
    )
    .unwrap();
    let item = |rule: &str| {
        (output["rules"].as_array().unwrap().iter())
            .find(|item| item["rule"] == rule)
            .cloned()
            .unwrap_or_else(|| panic!("{rule} in {output}"))
    };
    assert_eq!(item("/rules/versions")["versions_found"], 2, "{output}");
    assert_eq!(item("/rules/manifests")["versions_found"], 1, "{output}");
    assert_eq!(
        item("/repos/app/rules/pinned")["versions_found"],
        1,
        "{output}"
    );
    assert_eq!(item("/rules/app/one")["shadows"], "/repos/app/rules/one");
}

/// The queries and the refs calls `for-paths` makes for `paths`.
fn reads(host: &Recording, paths: &[String]) -> (usize, usize) {
    host.resolved();
    for_paths(host, &json!({ "paths": paths })).unwrap();
    let queries = host.queries();
    let refs = (host.resolved().iter())
        .filter(|call| matches!(call, Call::Refs(_)))
        .count();
    (queries, refs)
}

#[test]
fn two_paths_and_fifty_paths_make_the_same_number_of_queries_and_refs_calls() {
    let (_scenario, _library, _inner, host) = board();
    let two = ["/docs/a.md".to_owned(), "/crates/store/**".to_owned()];
    let fifty: Vec<String> = (0..25)
        .flat_map(|at| [format!("/docs/new-{at}.md"), format!("/crates/c{at}/**")])
        .collect();
    let (queries, refs) = reads(&host, &two);
    assert_eq!(refs, 1, "one refs call answers every file");
    assert_eq!(reads(&host, &fifty), (queries, refs));
}

#[test]
fn only_patterns_make_no_refs_call_and_only_files_make_one() {
    let (_scenario, _library, _inner, host) = board();
    assert_eq!(reads(&host, &["/crates/**".to_owned()]).1, 0);
    assert_eq!(reads(&host, &["/docs/a.md".to_owned()]).1, 1);
}

#[test]
fn a_pattern_whose_prefix_holds_no_file_reaches_a_rule_its_paths_could_match_and_so_does_one_with_a_file()
 {
    let (_scenario, _library, _inner, host) = board();
    let input = json!({"paths": ["/crates/new/src/**"]});
    let output = for_paths(&host, &input).unwrap();
    assert!(
        (output["rules"].as_array().unwrap().iter()).any(|item| item["rule"] == "/rules/new"),
        "{output}"
    );
    let (_scenario, host) = enabling(
        &["rules"],
        &[
            ("crates/new/src/lib.rs", "//! New."),
            (
                "rules/new.json",
                &rule(&json!({"paths": ["crates/new/*.rs"]})),
            ),
        ],
    );
    let output = for_paths(&host, &input).unwrap();
    assert_eq!(
        output["rules"][0]["matched"],
        json!(["/crates/new/src/**"]),
        "{output}"
    );
}

/// `count` patterns, each in a folder of its own under /crates.
fn folders(count: usize) -> Vec<String> {
    (0..count).map(|at| format!("/crates/c{at}/**")).collect()
}

#[test]
fn seven_hundred_patterns_in_distinct_folders_give_the_answer_the_per_path_reading_gave() {
    let (_scenario, _library, _inner, host) = board();
    let mut paths = folders(700);
    paths.push("/crates/store/**".to_owned());
    let input = json!({ "paths": paths });
    let before = per_path::for_paths(&host, &input).unwrap();
    let (queries, _) = reads(&host, &paths);
    let after = for_paths(&host, &input).unwrap();
    assert_eq!(after, before);
    let (few, _) = reads(&host, &folders(3));
    assert_eq!(queries, few + 1, "700 folders take one more listing than 3");
}

#[test]
fn three_patterns_in_distinct_folders_give_the_answer_the_per_path_reading_gave() {
    let (_scenario, _library, _inner, host) = board();
    let mut paths = folders(3);
    paths.push("/crates/store/**".to_owned());
    let input = json!({ "paths": paths });
    let before = per_path::for_paths(&host, &input).unwrap();
    let after = for_paths(&host, &input).unwrap();
    assert_eq!(after, before);
}
