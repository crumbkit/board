//! The shipped folders the build embeds, which build.rs runs and
//! `tests/folders.rs` includes, so that the test runs the code the build
//! runs (docs/plugins/starlark.md, Shipped folders).
//!
//! A folder `plugins/<name>/` holding `plugin.json` is a shipped plugin when
//! board-plugins' feature `<name>` builds no crate. It ships the schema of
//! each type its manifest lists at `types/<ns>/<kind>/v<n>.schema.json`,
//! and `main.star` when it offers capabilities, with every other `.star`
//! file beside it as a module `main.star` may load. Board reads the manifest
//! itself when it runs; the build reads only what it embeds and checks
//! that the files and the manifest agree.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// What one of board-plugins' features builds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Feature {
    /// The crate `board-plugin-<name>`, a plugin written in Rust.
    Crate,
    /// Nothing: the plugin is the folder `plugins/<name>/`.
    Folder,
}

/// The generated source, a call of `built_in!` with each enabled folder,
/// and every file it read, which a change to reruns the build.
#[derive(Debug)]
pub(crate) struct Generated {
    pub(crate) source: String,
    pub(crate) watched: Vec<PathBuf>,
}

/// The source that registers each folder under `plugins` whose feature is
/// enabled, in name order, or why the build cannot ship one.
pub(crate) fn generate(
    plugins: &Path,
    features: &BTreeMap<String, Feature>,
    enabled: &dyn Fn(&str) -> bool,
) -> Result<Generated, String> {
    let mut generated = Generated {
        source: String::from("built_in!("),
        watched: Vec::new(),
    };
    for directory in sorted(plugins) {
        let name = directory
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let Some(name) = name else { continue };
        if directory.join("plugin.json").is_file() && !features.contains_key(&name) {
            return Err(format!(
                "plugins/{name} holds plugin.json, and board-plugins has no feature {name}; add `{name} = []` to its features"
            ));
        }
    }
    for (name, feature) in features {
        if !enabled(name) {
            continue;
        }
        let directory = plugins.join(name);
        let manifest = directory.join("plugin.json");
        match (feature, manifest.is_file()) {
            (Feature::Crate, false) => continue,
            (Feature::Crate, true) => {
                return Err(format!(
                    "plugins/{name} holds plugin.json, and board-plugins' feature {name} builds the crate board-plugin-{name}; a plugin is a folder or a crate: turn the feature into `{name} = []` and delete the crate, or remove plugin.json"
                ));
            }
            (Feature::Folder, false) => {
                return Err(format!(
                    "board-plugins' feature {name} builds no crate, so plugins/{name}/plugin.json must exist"
                ));
            }
            (Feature::Folder, true) => {}
        }
        let folder = folder(name, &directory, &mut generated.watched)?;
        generated.source.push_str("\n    ");
        generated.source.push_str(&folder);
        generated.source.push(',');
    }
    if generated.source.ends_with(',') {
        generated.source.push('\n');
    }
    generated.source.push_str(")\n");
    Ok(generated)
}

/// `path` as a Rust string literal for `include_str!`, or why it cannot be one.
fn included(path: &Path) -> Result<String, String> {
    let text = path.to_str().ok_or_else(|| {
        format!(
            "{} is not UTF-8, which the binary cannot embed",
            path.display()
        )
    })?;
    Ok(format!("include_str!({text:?})"))
}

/// `value`'s strings at `key`, an array of strings or nothing.
fn strings(value: &Value, key: &str, file: &Path) -> Result<Vec<String>, String> {
    match value.get(key) {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => (items.iter())
            .map(|item| {
                (item.as_str()).map(str::to_owned).ok_or_else(|| {
                    format!("{} has a {key} entry that is not a string", file.display())
                })
            })
            .collect(),
        Some(_) => Err(format!("{} has a {key} that is not a list", file.display())),
    }
}

/// `text` as JSON, or why the build refuses `file`.
fn json(file: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(file)
        .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("{} is not JSON: {error}", file.display()))
}

/// The `board_ops::Folder` for the folder `name` at `directory`, adding each
/// file it embeds to `watched`.
fn folder(name: &str, directory: &Path, watched: &mut Vec<PathBuf>) -> Result<String, String> {
    let file = directory.join("plugin.json");
    watched.push(file.clone());
    let manifest = json(&file)?;
    if manifest.get("name").and_then(Value::as_str) != Some(name) {
        return Err(format!(
            "{} names {}, but its folder is plugins/{name}",
            file.display(),
            manifest.get("name").unwrap_or(&Value::Null)
        ));
    }
    let types = strings(&manifest, "types", &file)?;
    let mut schemas = Vec::new();
    for record_type in &types {
        let schema = directory
            .join("types")
            .join(format!("{record_type}.schema.json"));
        if !schema.is_file() {
            return Err(format!(
                "{} lists the type {record_type}, and plugins/{name}/types/{record_type}.schema.json is missing",
                file.display()
            ));
        }
        json(&schema)?;
        watched.push(schema.clone());
        schemas.push(format!("({record_type:?}, {})", included(&schema)?));
    }
    let mut found = Vec::new();
    every_file(&directory.join("types"), &mut found);
    for schema in found {
        let within = schema.strip_prefix(directory).unwrap_or(&schema);
        let listed =
            (types.iter()).any(|t| within == Path::new("types").join(format!("{t}.schema.json")));
        if !listed {
            return Err(format!(
                "plugins/{name}/{} is no schema of a type plugin.json lists; list its type or remove it",
                within.display()
            ));
        }
    }
    let code = code(name, (directory, &file), (&manifest, &types), watched)?;
    Ok(format!(
        "&board_ops::Folder {{ manifest: {}, schemas: &[{}], code: {code} }}",
        included(&file)?,
        schemas.join(", "),
    ))
}

/// The `Option<&board_ops::Shipped>` the folder `name` at `directory` ships,
/// from its manifest `file`: `None` when it lists no capabilities, else
/// `main.star` with every other `.star` file beside it as a module, each
/// added to `watched`.
fn code(
    name: &str,
    (directory, file): (&Path, &Path),
    (manifest, types): (&Value, &[String]),
    watched: &mut Vec<PathBuf>,
) -> Result<String, String> {
    let capabilities: Vec<String> = match manifest.get("capabilities") {
        Some(Value::Array(capabilities)) => (capabilities.iter())
            .filter_map(|capability| capability.get("name")?.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    };
    let source = directory.join("main.star");
    let modules: Vec<PathBuf> = (sorted(directory).into_iter())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "star"))
        .filter(|path| *path != source)
        .collect();
    match (capabilities.is_empty(), source.is_file()) {
        (true, false) if !modules.is_empty() => {
            let names: Vec<String> = (modules.iter())
                .map(|path| {
                    let file = path.strip_prefix(directory).unwrap_or(path);
                    format!("plugins/{name}/{}", file.display())
                })
                .collect();
            Err(format!(
                "{} runs no capability, since plugin.json lists none; list them or remove it",
                names.join(", ")
            ))
        }
        (true, false) => Ok("None".to_owned()),
        (true, true) => Err(format!(
            "plugins/{name}/main.star runs no capability, since plugin.json lists none; list them or remove main.star"
        )),
        (false, false) => Err(format!(
            "{} lists capabilities, and plugins/{name}/main.star, which runs them, is missing",
            file.display()
        )),
        (false, true) => {
            watched.push(source.clone());
            let programs: Vec<String> = match manifest.get("programs") {
                Some(Value::Object(programs)) => {
                    programs.keys().map(|key| key.replace('-', "_")).collect()
                }
                _ => Vec::new(),
            };
            let summary = manifest
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or(name);
            let mut embedded = Vec::new();
            for module in &modules {
                let file = module
                    .file_name()
                    .map(|file| file.to_string_lossy().into_owned());
                watched.push(module.clone());
                embedded.push(format!(
                    "({:?}, {})",
                    file.unwrap_or_default(),
                    included(module)?
                ));
            }
            let mut code = String::from("Some(&board_ops::Shipped {");
            let _ = write!(
                code,
                " plugin: {name:?}, source: {}, modules: &[{}], summary: {summary:?}, capabilities: &{}, types: &{}, programs: &{} }})",
                included(&source)?,
                embedded.join(", "),
                list(&capabilities),
                list(types),
                list(&programs),
            );
            Ok(code)
        }
    }
}

/// `items` as a Rust array of string literals.
fn list(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|item| format!("{item:?}")).collect();
    format!("[{}]", quoted.join(", "))
}

/// The entries of `directory`, sorted, or none when it cannot be read.
fn sorted(directory: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(directory).into_iter().flatten();
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    paths
}

/// Every file beneath `directory`, in sorted order.
fn every_file(directory: &Path, files: &mut Vec<PathBuf>) {
    for path in sorted(directory) {
        if path.is_dir() {
            every_file(&path, files);
        } else if path.is_file() {
            files.push(path);
        }
    }
}
