//! Sets `BOARD_BUILD`, the suffix `board --version` adds to Board's version:
//! `+<commit>`, with `.dirty.<hash>` when the source differs from it.
//! `BOARD_BUILD_COMMIT` names the commit in place of git's, and asserts that
//! the source is that commit: a copy whose own repository committed the
//! snapshot, or a build with no local git to check for edits, reads as clean
//! and shares decisions with every build that names the same commit. While
//! the variable is unset or empty, a build outside a git checkout, or one
//! without Cargo's release profile, has no suffix, so that it keeps no
//! decisions and runs no git. It also writes `skills.rs`
//! in `OUT_DIR`, which embeds the skills of the plugins this build enables
//! (docs/plugins.md, Skills).
#![expect(
    clippy::disallowed_methods,
    reason = "the build script asks git which commit it builds and how the source differs from it, reads the cargo features it builds with, and writes the skills it embeds into OUT_DIR; no other code runs at build time"
)]

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hasher};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

#[path = "build/commit.rs"]
mod commit;
#[path = "build/skills.rs"]
mod skills;

const SOURCE: [&str; 4] = ["crates", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml"];
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn git(arguments: &[&str]) -> Option<Vec<u8>> {
    let output = std::process::Command::new("git")
        .args(arguments)
        .current_dir(ROOT)
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    Some(output.stdout)
}

fn text(arguments: &[&str]) -> Option<String> {
    git(arguments).map(|bytes| String::from_utf8_lossy(&bytes).trim().to_owned())
}

/// A hash of how the source differs from `HEAD`: the diff of tracked files,
/// which no diff driver or text conversion changes, and the name and bytes
/// of each untracked file, so two edits never share a build.
fn changes() -> String {
    let mut hasher = DefaultHasher::new();
    let diff = [
        "diff-index",
        "-p",
        "--binary",
        "--no-ext-diff",
        "--no-textconv",
        "HEAD",
        "--",
    ];
    hasher.write(&git(&[&diff[..], &SOURCE[..]].concat()).unwrap_or_default());
    let untracked = ["ls-files", "-z", "--others", "--exclude-standard", "--"];
    let names = git(&[&untracked[..], &SOURCE[..]].concat()).unwrap_or_default();
    for name in names
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
    {
        hasher.write(name);
        hasher.write(
            &std::fs::read(Path::new(ROOT).join(OsStr::from_bytes(name))).unwrap_or_default(),
        );
    }
    format!("{:016x}", hasher.finish())
}

fn main() {
    let given = std::env::var_os("BOARD_BUILD_COMMIT");
    let release = std::env::var_os("PROFILE").is_some_and(|profile| profile == "release");
    let head = || release.then(|| text(&["rev-parse", "--short=12", "HEAD"]))?;
    let differs = || {
        let status = [
            &["--no-optional-locks", "status", "--porcelain", "--"],
            &SOURCE[..],
        ]
        .concat();
        text(&status)
            .is_some_and(|changes| !changes.is_empty())
            .then(changes)
    };
    match commit::suffix(given.as_deref(), head, differs) {
        Ok(build) => println!("cargo::rustc-env=BOARD_BUILD={build}"),
        Err(message) => fail(&message),
    }
    println!("cargo::rerun-if-env-changed=BOARD_BUILD_COMMIT");
    if release {
        let git_path = ["rev-parse", "--path-format=absolute", "--git-path"];
        let path = |name| text(&[&git_path[..], &[name]].concat());
        let head = path("logs/HEAD")
            .filter(|log| Path::new(log).exists())
            .or_else(|| path("HEAD"));
        if let Some(head) = head {
            println!("cargo::rerun-if-changed={head}");
        }
    }
    if release || given.as_deref().is_some_and(|v| !v.is_empty()) {
        for path in SOURCE {
            println!("cargo::rerun-if-changed=../../{path}");
        }
    }
    embed_skills();
}

/// Writes `skills.rs`: `SKILLS`, each skill's name, its plugin and each of
/// its files' path within the skill and bytes, in name order.
fn embed_skills() {
    let plugins = Path::new(ROOT).join("plugins");
    println!("cargo::rerun-if-changed={}", plugins.display());
    let enabled = |name: &str| {
        let feature = format!("CARGO_FEATURE_{}", name.to_uppercase().replace('-', "_"));
        std::env::var_os(feature).is_some()
    };
    let mut found = match skills::found(&plugins, Path::new(ROOT), &enabled) {
        Ok(found) => found,
        Err(message) => return fail(&message),
    };
    found.sort_by(|a, b| a.0.cmp(&b.0));
    let mut source = String::from("&[\n");
    for (name, plugin, directory, files) in found {
        let mut characters = name.chars();
        let lower = |character: char| character.is_ascii_lowercase() || character.is_ascii_digit();
        let named = characters.next().is_some_and(lower)
            && characters.all(|character| lower(character) || character == '-');
        if !named {
            return fail(&format!(
                "the skill in {} is named {name:?}; a skill's folder is named with [a-z0-9][a-z0-9-]*",
                directory.display()
            ));
        }
        let _ = writeln!(
            source,
            "    Skill {{ name: {name:?}, plugin: {plugin:?}, files: &["
        );
        for (relative, file) in files {
            println!("cargo::rerun-if-changed={}", file.display());
            let (Some(relative), Some(absolute)) = (relative.to_str(), file.to_str()) else {
                return fail(&format!(
                    "the skill file {} has a path that is not UTF-8, which the binary cannot embed",
                    file.display()
                ));
            };
            let _ = writeln!(
                source,
                "        ({relative:?}, include_bytes!({absolute:?})),"
            );
        }
        source.push_str("    ] },\n");
    }
    source.push_str("]\n");
    let out = std::env::var_os("OUT_DIR").map_or_default(PathBuf::from);
    let written = out.join("skills.rs");
    if std::fs::read_to_string(&written).ok().as_deref() != Some(source.as_str())
        && let Err(error) = std::fs::write(&written, source)
    {
        fail(&format!("cannot write {}: {error}", written.display()));
    }
}

/// Fails the build with `message`, which cargo prints as an error.
fn fail(message: &str) {
    println!("cargo::error={message}");
}
