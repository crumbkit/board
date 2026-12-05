//! The options pasted into the patch id script.

use super::{CONFIG, PATCH};

#[test]
fn the_options_pasted_into_the_patch_id_script_are_shell_safe() {
    for option in CONFIG.iter().chain(&PATCH) {
        assert!(
            (option.chars()).all(|c| c.is_ascii_alphanumeric() || "-=./_".contains(c)),
            "{option}"
        );
    }
}
