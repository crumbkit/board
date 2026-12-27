//! The build script's reading of shipped folders, which build.rs runs and
//! this test includes, so that the test runs the code the build runs: the
//! sample folder embeds, and each folder the build cannot ship fails it
//! beside its corrected twin.
#![cfg(test)]
#![expect(
    clippy::disallowed_methods,
    reason = "the test writes scratch plugin folders for the build script's reader"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[path = "../build/folders.rs"]
mod folders;

use folders::{Feature, generate};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/plugins");

/// `sample` as a folder feature, and `tasks` as a crate's, both enabled.
fn features() -> BTreeMap<String, Feature> {
    BTreeMap::from([
        ("sample".to_owned(), Feature::Folder),
        ("tasks".to_owned(), Feature::Crate),
    ])
}

fn every(_: &str) -> bool {
    true
}

#[test]
fn an_enabled_folder_embeds_its_manifest_each_schema_and_its_code() {
    let generated = generate(Path::new(FIXTURES), &features(), &every).unwrap();
    let source = &generated.source;
    let root = Path::new(FIXTURES).join("sample");
    for file in [
        "plugin.json",
        "types/sample/note/v1.schema.json",
        "types/sample/flag/v1.schema.json",
        "main.star",
        "words.star",
    ] {
        let included = format!("include_str!({:?})", root.join(file).display().to_string());
        assert!(source.contains(&included), "{file}: {source}");
        assert!(generated.watched.contains(&root.join(file)), "{file}");
    }
    for part in [
        "plugin: \"sample\"",
        "capabilities: &[\"note\"]",
        "types: &[\"sample/note/v1\", \"sample/flag/v1\"]",
        "programs: &[\"echo_word\"]",
        "modules: &[(\"words.star\", include_str!",
        "(\"sample/flag/v1\", include_str!",
    ] {
        assert!(source.contains(part), "{part}: {source}");
    }
    assert!(source.starts_with("built_in!("), "{source}");
}

#[test]
fn a_disabled_folder_embeds_nothing_and_an_enabled_one_embeds() {
    let none = generate(Path::new(FIXTURES), &features(), &|_| false).unwrap();
    assert_eq!(none.source, "built_in!()\n");
    let some = generate(Path::new(FIXTURES), &features(), &every).unwrap();
    assert!(some.source.contains("board_ops::Folder"));
}

#[test]
fn a_folder_whose_feature_builds_a_crate_fails_the_build_and_one_whose_feature_is_empty_passes() {
    let both = BTreeMap::from([("sample".to_owned(), Feature::Crate)]);
    let error = generate(Path::new(FIXTURES), &both, &every).unwrap_err();
    assert!(error.contains("plugins/sample"), "{error}");
    assert!(error.contains("board-plugin-sample"), "{error}");
    let folder = BTreeMap::from([("sample".to_owned(), Feature::Folder)]);
    assert!(generate(Path::new(FIXTURES), &folder, &every).is_ok());
}

/// A scratch copy of the sample folder, changed by `change`.
fn scratch(change: impl FnOnce(&Path)) -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("sample");
    copy(&Path::new(FIXTURES).join("sample"), &root);
    change(&root);
    let plugins = directory.path().to_path_buf();
    (directory, plugins)
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy(&path, &target);
        } else {
            std::fs::copy(&path, &target).unwrap();
        }
    }
}

fn folder_only() -> BTreeMap<String, Feature> {
    BTreeMap::from([("sample".to_owned(), Feature::Folder)])
}

#[test]
fn a_listed_type_without_its_schema_fails_the_build_and_the_folder_with_it_passes() {
    let (_kept, plugins) = scratch(|root| {
        std::fs::remove_file(root.join("types/sample/flag/v1.schema.json")).unwrap();
    });
    let error = generate(&plugins, &folder_only(), &every).unwrap_err();
    assert!(error.contains("sample/flag/v1"), "{error}");
    let (_kept, whole) = scratch(|_| {});
    assert!(generate(&whole, &folder_only(), &every).is_ok());
}

#[test]
fn a_schema_file_no_listed_type_names_fails_the_build_and_one_listed_passes() {
    let (_kept, plugins) = scratch(|root| {
        std::fs::create_dir_all(root.join("types/sample/extra")).unwrap();
        std::fs::write(root.join("types/sample/extra/v1.schema.json"), "{}").unwrap();
    });
    let error = generate(&plugins, &folder_only(), &every).unwrap_err();
    assert!(
        error.contains("types/sample/extra/v1.schema.json"),
        "{error}"
    );
}

#[test]
fn a_folder_with_capabilities_and_no_main_star_fails_the_build() {
    let (_kept, plugins) = scratch(|root| {
        std::fs::remove_file(root.join("main.star")).unwrap();
    });
    let error = generate(&plugins, &folder_only(), &every).unwrap_err();
    assert!(error.contains("main.star"), "{error}");
}

#[test]
fn a_star_file_beside_no_capability_fails_the_build_and_the_folder_without_it_ships_no_code() {
    let skills_only = |root: &Path| {
        std::fs::remove_file(root.join("main.star")).unwrap();
        let manifest = r#"{"$type": "board/plugin-manifest/v1", "name": "sample", "version": "0.1.0", "description": "Skills only."}"#;
        std::fs::write(root.join("plugin.json"), manifest).unwrap();
        std::fs::remove_dir_all(root.join("types")).unwrap();
    };
    let (_kept, plugins) = scratch(skills_only);
    let error = generate(&plugins, &folder_only(), &every).unwrap_err();
    assert!(error.contains("words.star"), "{error}");
    let (_kept, plugins) = scratch(|root| {
        skills_only(root);
        std::fs::remove_file(root.join("words.star")).unwrap();
    });
    let generated = generate(&plugins, &folder_only(), &every).unwrap();
    assert!(
        generated.source.contains("code: None"),
        "{}",
        generated.source
    );
}

#[test]
fn a_folder_of_skills_alone_ships_no_code() {
    let (_kept, plugins) = scratch(|root| {
        std::fs::remove_file(root.join("main.star")).unwrap();
        std::fs::remove_file(root.join("words.star")).unwrap();
        std::fs::remove_dir_all(root.join("types")).unwrap();
        let manifest = r#"{"$type": "board/plugin-manifest/v1", "name": "sample", "version": "0.1.0", "description": "Skills only."}"#;
        std::fs::write(root.join("plugin.json"), manifest).unwrap();
    });
    let generated = generate(&plugins, &folder_only(), &every).unwrap();
    assert!(
        generated.source.contains("code: None"),
        "{}",
        generated.source
    );
    assert!(
        generated.source.contains("schemas: &[]"),
        "{}",
        generated.source
    );
}

#[test]
fn a_manifest_naming_another_plugin_fails_the_build() {
    let (_kept, plugins) = scratch(|root| {
        let text = std::fs::read_to_string(root.join("plugin.json")).unwrap();
        let renamed = text.replacen("\"name\": \"sample\"", "\"name\": \"other\"", 1);
        std::fs::write(root.join("plugin.json"), renamed).unwrap();
    });
    let error = generate(&plugins, &folder_only(), &every).unwrap_err();
    let file = plugins.join("sample/plugin.json");
    assert_eq!(
        error,
        format!(
            "{} names \"other\", but its folder is plugins/sample",
            file.display()
        )
    );
    let (_twin, named) = scratch(|_| {});
    assert!(generate(&named, &folder_only(), &every).is_ok());
}

#[test]
fn a_folder_feature_without_a_plugin_json_fails_the_build() {
    let mut features = folder_only();
    features.insert("absent".to_owned(), Feature::Folder);
    let error = generate(Path::new(FIXTURES), &features, &every).unwrap_err();
    assert!(error.contains("plugins/absent/plugin.json"), "{error}");
}

#[test]
fn a_plugin_json_with_no_feature_fails_the_build_and_one_with_its_feature_passes() {
    let unfeatured = BTreeMap::from([("tasks".to_owned(), Feature::Crate)]);
    let error = generate(Path::new(FIXTURES), &unfeatured, &every).unwrap_err();
    assert!(error.contains("`sample = []`"), "{error}");
    assert!(generate(Path::new(FIXTURES), &folder_only(), &every).is_ok());
}
