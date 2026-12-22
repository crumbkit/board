//! Which limit stops a program, and what a program stopped by each limit
//! gives the plugin's code (docs/plugins/starlark.md, Programs).

use std::time::Duration;

use serde_json::json;

use super::*;

const SECOND: Duration = Duration::from_secs(1);

#[test]
fn a_program_with_no_declared_timeout_is_limited_by_the_calls_remaining_time() {
    assert_eq!(limit(None, Some(2 * SECOND)), (2 * SECOND, Limit::Call));
}

#[test]
fn a_declared_timeout_longer_than_the_calls_remaining_time_is_limited_by_the_call() {
    assert_eq!(
        limit(Some(10 * SECOND), Some(2 * SECOND)),
        (2 * SECOND, Limit::Call)
    );
}

#[test]
fn a_declared_timeout_equal_to_the_calls_remaining_time_is_limited_by_the_call() {
    assert_eq!(
        limit(Some(2 * SECOND), Some(2 * SECOND)),
        (2 * SECOND, Limit::Call)
    );
}

#[test]
fn a_declared_timeout_shorter_than_the_calls_remaining_time_is_its_own_limit() {
    assert_eq!(
        limit(Some(SECOND), Some(30 * SECOND)),
        (SECOND, Limit::Declared)
    );
}

#[test]
fn a_declared_timeout_with_no_ceiling_installed_is_its_own_limit() {
    assert_eq!(limit(Some(5 * SECOND), None), (5 * SECOND, Limit::Declared));
}

#[test]
fn a_program_with_no_declared_timeout_and_no_ceiling_installed_gets_the_default_ceiling() {
    assert_eq!(limit(None, None), (MAX_DEADLINE, Limit::Call));
}

/// The program's timer fires first in both cases, as it can when the two
/// limits expire at the same instant.
#[test]
fn a_program_the_call_stopped_ends_the_run_with_run_deadline_and_one_its_own_timeout_stopped_returns_program_timeout()
 {
    let ended = timed_out("sleep", "stall", (2 * SECOND, Limit::Call)).unwrap_err();
    assert_eq!(ended.code, "board::plugin::run_deadline");
    assert!(ended.message.contains("ceiling"), "{}", ended.message);
    assert!(ended.message.contains("stall"), "{}", ended.message);
    let returned = timed_out("sleep", "nap", (SECOND, Limit::Declared)).unwrap();
    assert_eq!(returned[0], json!(null));
    assert_eq!(returned[1]["code"], "board::plugin::program_timeout");
}
