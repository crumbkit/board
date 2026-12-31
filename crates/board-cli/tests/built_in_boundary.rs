//! Built-in `boundary`, `journeys`, and `workflow` plugin integration tests,
//! run in-process.
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]

#[cfg(test)]
#[path = "built_in_common/support.rs"]
mod built_in_common;

#[cfg(test)]
#[path = "."]
mod tests {
    #[path = "built_in_boundary"]
    mod built_in {
        use crate::built_in_common::*;

        mod boundary;
        mod journeys;
        mod workflow;
    }
}
