//! A built-in plugin's own refusal.

use serde_json::{Map, Value};

/// A built-in plugin's own refusal, whose code is
/// `<plugin>::<area>::<reason>` with the plugin's own name, as in
/// `board/error/v1`.
#[derive(Clone, Debug)]
pub struct PluginError {
    pub code: String,
    pub message: String,
    pub fields: Map<String, Value>,
    /// The next thing to try, which Board prints after the message, as a
    /// process plugin's `hint`.
    pub hint: Option<String>,
}
