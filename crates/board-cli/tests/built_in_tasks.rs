//! Built-in `tasks` and `plans` plugin integration tests, run in-process.
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]

#[cfg(test)]
#[path = "built_in_common/support.rs"]
mod built_in_common;

#[cfg(test)]
#[path = "."]
mod tests {
    #[path = "built_in_tasks"]
    mod built_in {
        use crate::built_in_common::*;

        mod plans;
        mod tasks;
    }
}
