//! The vendored starlark is the release the patches were written for, with
//! exactly the patches docs/plugins/starlark/upkeep.md describes. A change
//! to any patch must change the digest here in the same commit.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

const TRIM_SHA256: &str = "cec979678a3712570dfb91c75994a46aeed89abe3de50470e0b05d09817c0cc8";
const CAP_SHA256: &str = "0dd8908301e50167f8031c7f65fac92a401b6a245e8f8375e28e6b228160be35";
const DEPTH_SHA256: &str = "d66467383b365add42f6f7993dadcbf9f63965bc07d4d91c3dd78eeefc7a3ed5";
const BUFFERS_SHA256: &str = "385b87131d5f514e33b322f920969d4b5d42f7cb8bf9514f4369126a11db53fa";
const SYNTAX_SHA256: &str = "6c048b637002e96b35643d6eca3a84942c1269ee0eb3450764a67dc7a737d61c";

/// Each vendored file a patch changes or adds, with its SHA-256, so a file
/// cannot drift from the patches that record it. Regenerate a patch from
/// the files after changing one, then update both digests.
const PATCHED: [(&str, &str); 31] = [
    (
        "starlark-0.14.3/Cargo.toml",
        "2b938411973689aff4453f9c00fdf63aaae364fbaaed458a5c055378ebebc075",
    ),
    (
        "starlark-0.14.3/src/any.rs",
        "48b89d245400d6c75c193174a6499f738058090c1efaf722ccc77b569d53d22f",
    ),
    (
        "starlark-0.14.3/src/debug.rs",
        "212a773cb0158a15b5138b36a56190b147d2c4f59d5fb549ef7b4647b741f7c2",
    ),
    (
        "starlark-0.14.3/src/eval.rs",
        "d2bfa4a67d8aac1d0061c6fc76a897c14f0159a1fc0b3bcf8fb67710016c55e7",
    ),
    (
        "starlark-0.14.3/src/eval/bc/instr_impl.rs",
        "9727e2f221ba4c9eef1300f1971af582b60d82dba999868c9e7bca9a8d5638a1",
    ),
    (
        "starlark-0.14.3/src/eval/compiler/expr.rs",
        "d081964553ab7f7ca19e91695f35937d44a696ac6eb8436e76d5cc3cd8964a87",
    ),
    (
        "starlark-0.14.3/src/lib.rs",
        "b3e8c6a667ae332bd8d38aff20170d836e2a40caad09c346797ce560cedd7871",
    ),
    (
        "starlark-0.14.3/src/stdlib/breakpoint.rs",
        "5b7b36331ad11d6198adc330f0b6ed9527ad324a76322a0943ab5f109d5195c0",
    ),
    (
        "starlark-0.14.3/src/stdlib/funcs/other.rs",
        "aa9845c948b584aea96c241a5069b4cb668ede5a13b69b8bce7130bfe6fadcbc",
    ),
    (
        "starlark-0.14.3/src/tests/fstring/golden/not_enabled.err.golden.md",
        "15311ecef0efd3f454936f9e1a8e329a845ef417130a0ed3d5e05471b311b4bc",
    ),
    (
        "starlark-0.14.3/src/values.rs",
        "c8fc9ee7adf1db4480e8cd463eb185aced9e6f870ccad3a411a43ac51bd46559",
    ),
    (
        "starlark-0.14.3/src/values/layout/avalues/tuple.rs",
        "ae1a2b00a11ac69316a3edb87848ce8aa9f9a60140d721c5a98d0e93b59ffd39",
    ),
    (
        "starlark-0.14.3/src/values/layout/heap/arena.rs",
        "250ad52adf9e742bd285c4fda510d141b4ab34d9b65dfb6f919ed133c98f214d",
    ),
    (
        "starlark-0.14.3/src/values/layout/value.rs",
        "77952d657d1dc835facec400d33c343fe1ef6bb97af4523d7c6aa138bfaac135",
    ),
    (
        "starlark-0.14.3/src/values/memory_limit.rs",
        "9c440ac9886379be9cc776772143bc456121ba08043eb7d14bb3496a54469d37",
    ),
    (
        "starlark-0.14.3/src/values/repeat_limit.rs",
        "20bed692635f9294e3f879f5e74b33dfd672c28bd663c86bfa7ab37f11606e7b",
    ),
    (
        "starlark-0.14.3/src/values/types/bytes/value.rs",
        "28f21497230164d69b4017102b2a49db712ee96d1b487bf46eb55b7650ad515e",
    ),
    (
        "starlark-0.14.3/src/values/types/dict/globals.rs",
        "27b024f326fa75b54600631fe8f1c6ca17210e44ce0448eac115a60a58722f5d",
    ),
    (
        "starlark-0.14.3/src/values/types/dict/methods.rs",
        "27f778dda68e252a1da2f3dce02add83378aef0172d361181398ef226bcf584a",
    ),
    (
        "starlark-0.14.3/src/values/types/dict/value.rs",
        "785ac7f3a458433abf647ede5c30a99eb912fc1bb7c9b488030de161f3159e95",
    ),
    (
        "starlark-0.14.3/src/values/types/list/value.rs",
        "65f2f161ad7228ae3458431dbbb1c8d0979b2c8224b7285a51ee52798db67f9c",
    ),
    (
        "starlark-0.14.3/src/values/types/set/methods.rs",
        "bf8e00caadb4c2124d578684feecfbbeac7c1bbf00d3732131b844e82eec9142",
    ),
    (
        "starlark-0.14.3/src/values/types/set/set.rs",
        "b697da31d6e39a5fc76f3ad8cdc5389b8678461e9d2bf92b0cf476d96341a925",
    ),
    (
        "starlark-0.14.3/src/values/types/set/value.rs",
        "7a3bd3184672b23dfb4e4296dc8c39ce3067e28552595591e166db29f97880f3",
    ),
    (
        "starlark-0.14.3/src/values/types/string/interpolation.rs",
        "ebf4a828a6794a019d3e50a19c6a623c20b5ffe20010a028b1ee291908482065",
    ),
    (
        "starlark-0.14.3/src/values/types/string/methods.rs",
        "bd342bfbcba79eb8658af695870322a67eca98ec8cac8ab07a478110f77a8393",
    ),
    (
        "starlark-0.14.3/src/values/types/string/str_type.rs",
        "15254dc6541042308ff59a24da8ff35bad6ff3ae933b18f29972df56784edd82",
    ),
    (
        "starlark-0.14.3/src/values/types/tuple/value.rs",
        "e0fb8d90c7b76ad54207623675ee97f845ea87b9a501ab0ad0ea8e50e128a426",
    ),
    (
        "starlark_syntax-0.14.2/Cargo.toml",
        "733fc99b3de90be3da91fd8da1164a99efad4065aa133c3538793a469bb3a3be",
    ),
    (
        "starlark_syntax-0.14.2/src/codemap.rs",
        "340e58f42990739b0347da943a94ffd8d0915971cb863fef26d03afeb2698fb5",
    ),
    (
        "starlark_syntax-0.14.2/src/lexer.rs",
        "74c27834d544325581e27b30c5ed73b4b676f4d2715d44b052b6caf292f29b9d",
    ),
];

const PATCHES: [&str; 5] = [
    "patches/trim.diff",
    "patches/cap.diff",
    "patches/depth.diff",
    "patches/buffers.diff",
    "patches/syntax.diff",
];

fn vendor() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/starlark")
}

fn digest(relative: &str) -> String {
    let bytes = std::fs::read(vendor().join(relative)).expect("the file is vendored");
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
fn each_patch_has_its_pinned_digest() {
    assert_eq!(digest("patches/trim.diff"), TRIM_SHA256);
    assert_eq!(digest("patches/cap.diff"), CAP_SHA256);
    assert_eq!(digest("patches/depth.diff"), DEPTH_SHA256);
    assert_eq!(digest("patches/buffers.diff"), BUFFERS_SHA256);
    assert_eq!(digest("patches/syntax.diff"), SYNTAX_SHA256);
}

/// The files the patches name after `+++ `, and those they delete.
fn named_by_patches() -> (Vec<String>, Vec<String>) {
    let (mut changed, mut deleted) = (Vec::new(), Vec::new());
    for patch in PATCHES {
        let text = std::fs::read_to_string(vendor().join(patch)).expect("the patch is vendored");
        let mut from = None;
        for line in text.lines() {
            if let Some(path) = line.strip_prefix("--- ") {
                from = path.split_once('/').map(|(_, path)| path.to_owned());
            } else if let Some(path) = line.strip_prefix("+++ ") {
                match (path, from.take()) {
                    ("/dev/null", Some(gone)) => deleted.push(gone),
                    (path, _) => changed.extend(path.split_once('/').map(|(_, p)| p.to_owned())),
                }
            }
        }
    }
    changed.sort();
    changed.dedup();
    (changed, deleted)
}

#[test]
fn each_file_the_patches_change_has_its_pinned_digest_and_each_they_delete_is_gone() {
    let (changed, deleted) = named_by_patches();
    let pinned: Vec<String> = PATCHED.iter().map(|(path, _)| (*path).to_owned()).collect();
    assert_eq!(changed, pinned);
    for (path, sha256) in PATCHED {
        assert_eq!(digest(path), sha256, "{path}");
    }
    assert_eq!(deleted.len(), 4, "trim.diff deletes four files");
    for path in deleted {
        assert!(!vendor().join(&path).exists(), "{path}");
    }
}
