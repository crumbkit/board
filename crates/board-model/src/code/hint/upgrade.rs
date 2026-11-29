//! The hints for `board upgrade check` and `board upgrade apply`
//! (docs/architecture/released/upgrading.md).

use crate::Code;

/// The hint for an upgrade code, with no values filled in.
pub(super) fn generic(code: Code) -> &'static str {
    match code {
        Code::UpgradeReleaseUnreachable => {
            "run `board upgrade check` again once this machine is online; it asks `git ls-remote --tags --refs https://github.com/crumbkit/board` for the newest release"
        }
        _ => {
            "name this machine with `BOARD_MACHINE`, or with its name on the first line of `~/.config/board/machine`"
        }
    }
}
