//! Runtime validators for shared record shapes
//! (`crates/board-plugin/shapes.json`, docs/architecture/records/shapes.md).

mod program;
pub use program::ProgramName;

/// Whether `text` is a `SessionId`: `local_`, then one or more lowercase
/// hex digits and `-`, matching `SessionId` in `shapes.json`.
#[must_use]
pub fn session_id(text: &str) -> bool {
    text.strip_prefix("local_").is_some_and(|id| {
        !id.is_empty()
            && id
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f' | b'-'))
    })
}

#[cfg(test)]
mod tests;
