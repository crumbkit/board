//! The vendored starlark is the release the patches were written for, with
//! exactly the patches docs/plugins/starlark/upkeep.md describes. A change
//! to any patch must change the digest here in the same commit.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

const TRIM_SHA256: &str = "cec979678a3712570dfb91c75994a46aeed89abe3de50470e0b05d09817c0cc8";
const CAP_SHA256: &str = "0dd8908301e50167f8031c7f65fac92a401b6a245e8f8375e28e6b228160be35";
const DEPTH_SHA256: &str = "f6ec9ad7e3203fd5dfdd6782c3e174fb7696f9dcf6cb0883a85d4ae93c469e16";

fn vendor() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/starlark")
}

fn digest(relative: &str) -> String {
    let bytes = std::fs::read(vendor().join(relative)).expect("the patch is vendored");
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |hex, byte| hex + &format!("{byte:02x}"))
}

fn package_version(relative: &str) -> String {
    let manifest = std::fs::read_to_string(vendor().join(relative)).expect("vendored manifest");
    let package = manifest
        .split("[package]")
        .nth(1)
        .expect("the manifest has a [package] table");
    package
        .lines()
        .find_map(|line| line.strip_prefix("version = "))
        .expect("the package has a version")
        .trim_matches('"')
        .to_owned()
}

#[test]
fn the_vendored_crates_are_starlark_0_14_3_and_starlark_syntax_0_14_2() {
    assert_eq!(package_version("starlark-0.14.3/Cargo.toml"), "0.14.3");
    assert_eq!(
        package_version("starlark_syntax-0.14.2/Cargo.toml"),
        "0.14.2"
    );
}

#[test]
fn the_trim_cap_and_depth_patches_have_their_pinned_digests() {
    assert_eq!(digest("patches/trim.diff"), TRIM_SHA256);
    assert_eq!(digest("patches/cap.diff"), CAP_SHA256);
    assert_eq!(digest("patches/depth.diff"), DEPTH_SHA256);
}
