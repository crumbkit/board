//! The variables that turn a tool's usage log off, which every process
//! plugin inherits (docs/architecture/usage-log.md).

/// The end of the variable that turns one tool's usage log off.
const SUFFIX: &str = "_USAGE_LOG";

/// Whether `name` has the shape of the variable that turns a tool's usage
/// log off, such as `TREW_USAGE_LOG`: ASCII capital letters, digits and
/// underscores, ending in `_USAGE_LOG` after at least one of them, as
/// crumbkit-usage spells it for a tool. A plugin inherits every such
/// variable, so a Board the plugin runs reads `BOARD_USAGE_LOG` and a
/// plugin that is a tool of its own reads its own switch without its
/// manifest naming it.
pub(super) fn is_usage_log_switch(name: &str) -> bool {
    name.strip_suffix(SUFFIX).is_some_and(|prefix| {
        !prefix.is_empty()
            && (prefix.bytes())
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
    })
}
