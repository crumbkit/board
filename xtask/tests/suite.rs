//! Consolidated integration tests for `xtask`.
#![cfg(test)]
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]

mod suite {
    mod baseline_times;
    mod ci;
    mod commands;
    mod manifests;
    mod missed_mutants;
    mod mutants_limits;
    mod mutants_workspace;
    mod owner_answer;
    mod release;
    mod shapes;
}
