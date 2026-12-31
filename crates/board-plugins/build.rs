//! Writes `folders.rs` in `OUT_DIR`: the shipped folders under `plugins/`
//! whose features this build enables, each a `board_ops::Folder` that
//! `BUILT_IN` registers beside the plugins written in Rust
//! (docs/plugins/starlark.md, Shipped folders). A folder the build cannot
//! ship fails it.
#![expect(
    clippy::disallowed_methods,
    reason = "the build script reads the cargo features it builds with and writes the folders it embeds into OUT_DIR; no other code runs at build time"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[path = "build/folders.rs"]
mod folders;

use folders::Feature;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// Each feature in board-plugins' Cargo.toml: one that names a dependency
/// builds a crate, and an empty one a folder.
fn features() -> Result<BTreeMap<String, Feature>, String> {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let text =
        std::fs::read_to_string(file).map_err(|error| format!("cannot read {file}: {error}"))?;
    let manifest: toml::Table =
        toml::from_str(&text).map_err(|error| format!("{file} is not TOML: {error}"))?;
    let Some(toml::Value::Table(features)) = manifest.get("features") else {
        return Ok(BTreeMap::new());
    };
    Ok((features.iter())
        .map(|(name, listed)| {
            let empty = listed.as_array().is_some_and(Vec::is_empty);
            (
                name.clone(),
                if empty {
                    Feature::Folder
                } else {
                    Feature::Crate
                },
            )
        })
        .collect())
}

fn main() {
    let plugins = Path::new(ROOT).join("plugins");
    println!("cargo::rerun-if-changed={}", plugins.display());
    println!("cargo::rerun-if-changed=Cargo.toml");
    let enabled = |name: &str| {
        let feature = format!("CARGO_FEATURE_{}", name.to_uppercase().replace('-', "_"));
        std::env::var_os(feature).is_some()
    };
    let generated =
        features().and_then(|features| folders::generate(&plugins, &features, &enabled));
    let generated = match generated {
        Ok(generated) => generated,
        Err(message) => return println!("cargo::error={message}"),
    };
    for file in &generated.watched {
        println!("cargo::rerun-if-changed={}", file.display());
    }
    let out = std::env::var_os("OUT_DIR").map_or_default(PathBuf::from);
    let written = out.join("folders.rs");
    if std::fs::read_to_string(&written).ok().as_deref() != Some(generated.source.as_str())
        && let Err(error) = std::fs::write(&written, generated.source)
    {
        println!("cargo::error=cannot write {}: {error}", written.display());
    }
}
