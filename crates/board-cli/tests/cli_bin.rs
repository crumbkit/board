//! Subprocess integration tests that execute the built `board` binary.
#![cfg(test)]
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]

mod cli_bin {
    mod ask_skill;
    mod building;
    mod call;
    mod check_in_ci;
    mod common;
    mod getting_started;
    mod identity;
    mod min_board;
    mod skills;
    mod sync;
    mod terminal;
    mod usage_log;
}
