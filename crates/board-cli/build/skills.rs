//! The skills the plugins a build enables ship, which build.rs embeds and
//! `tests/skills.rs` includes, so that the test runs the code the build
//! runs (docs/plugins.md, Skills). A shipped folder's skills ship as a
//! Rust plugin's do.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Documents outside a plugin's directory that its own skill ships: the
/// plugin, the document's path in the repository and its name in the skill.
const SHIPPED_DOCS: &[(&str, &str, &str)] = &[("evals", "plugins/runs/README.md", "runs.md")];

/// The directory in a plugin whose files its own skill ships, the leaves the
/// skill sends its reader to.
const GUIDE: &str = "guide";

/// A skill's default workflow, beside its SKILL.md. The workflow plugin
/// compiles it in and an agent reaches it only through `board workflow
/// for-skill`, so no installed skill folder holds it.
const WORKFLOW: &str = "workflow.json";

/// A file a skill ships: its path within the skill and its path on disk.
pub(crate) type Shipped = (PathBuf, PathBuf);

/// A skill as [`found`] gives it: its name, its plugin's directory name,
/// its directory, and each file's path within the skill and path on disk.
pub(crate) type Found = (String, String, PathBuf, Vec<Shipped>);

/// Each skill the plugins this build enables ship, as its name, its
/// plugin's directory name, its directory and each file's path within the
/// skill and path on disk. A plugin's own skill, `plugins/<plugin>/SKILL.md`,
/// is named after the plugin and ships its `SKILL.md`, its `README.md`,
/// each leaf `guide::leaves` finds under its `guide/` directory as
/// `guide/<path>`, and the
/// plugin's rows of `SHIPPED_DOCS`; a skill in
/// `plugins/<plugin>/skills/<skill>/` ships every file in its directory but
/// its `workflow.json`.
/// A row of `SHIPPED_DOCS` whose document is missing fails the build.
pub(crate) fn found(
    plugins: &Path,
    root: &Path,
    enabled: &dyn Fn(&str) -> bool,
) -> Result<Vec<Found>, String> {
    let mut found = Vec::new();
    for plugin in sorted(plugins) {
        let Some(name) = plugin.file_name().and_then(OsStr::to_str) else {
            continue;
        };
        if !enabled(name) {
            continue;
        }
        if plugin.join("SKILL.md").is_file() {
            let own = ["SKILL.md", "README.md"].map(|file| (file.into(), plugin.join(file)));
            let mut files: Vec<Shipped> =
                own.into_iter().filter(|(_, file)| file.is_file()).collect();
            for (_, document, shipped) in SHIPPED_DOCS.iter().filter(|row| row.0 == name) {
                let file = root.join(document);
                if !file.is_file() {
                    return Err(format!(
                        "SHIPPED_DOCS ships {document} in the {name} skill as {shipped}, and {document} is not a file"
                    ));
                }
                files.push((shipped.into(), file));
            }
            for file in super::guide::leaves(&plugin.join(GUIDE)) {
                let within = file.strip_prefix(&plugin).unwrap_or(&file).to_owned();
                files.push((within, file));
            }
            found.push((name.to_owned(), name.to_owned(), plugin.clone(), files));
        }
        for skill in sorted(&plugin.join("skills")) {
            if !skill.join("SKILL.md").is_file() {
                continue;
            }
            let skill_name = skill.file_name().unwrap_or_default().to_string_lossy();
            let mut files = Vec::new();
            every_file(&skill, &mut files);
            let files = files
                .into_iter()
                .map(|file| (file.strip_prefix(&skill).unwrap_or(&file).to_owned(), file))
                .filter(|(within, _)| within != Path::new(WORKFLOW))
                .collect();
            found.push((
                skill_name.into_owned(),
                name.to_owned(),
                skill.clone(),
                files,
            ));
        }
    }
    Ok(found)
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
