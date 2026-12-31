//! Writes `folders.rs` in `OUT_DIR`: the shipped folders under `plugins/`
//! whose features this build enables, each a `board_ops::Folder` that
//! `BUILT_IN` registers (docs/plugins/starlark.md, Shipped folders). A
//! folder the build cannot ship fails it.
#![expect(
    clippy::disallowed_methods,
    reason = "the build script reads the cargo features it builds with and writes the folders it embeds into OUT_DIR; no other code runs at build time"
)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[path = "build/folders.rs"]
mod folders;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// Each feature in board-plugins' Cargo.toml, each naming a shipped folder.
fn features() -> Result<BTreeSet<String>, String> {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let text =
        std::fs::read_to_string(file).map_err(|error| format!("cannot read {file}: {error}"))?;
    let manifest: toml::Table =
        toml::from_str(&text).map_err(|error| format!("{file} is not TOML: {error}"))?;
    let Some(toml::Value::Table(features)) = manifest.get("features") else {
        return Ok(BTreeSet::new());
    };
    Ok(features.keys().cloned().collect())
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
