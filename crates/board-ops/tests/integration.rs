//! Consolidated integration tests for `board-ops`.
#![cfg(test)]
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]

mod integration {
    mod built_in;
    mod calls;
    mod common;
    mod first_class_plugins;
    mod first_class_plugins_security;
    mod folders;
    mod mounted_plugin_packs;
    mod search_cases;
    mod search_pin;
    mod search_round_trip;
}
