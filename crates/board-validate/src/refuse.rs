//! A `$ref` outside the schema, which Board never fetches.

use board_model::DISPLAY_NAME;
use jsonschema::{Retrieve, Uri};
use serde_json::Value;

/// Refuses every `$ref` that is not inside the schema itself.
pub(crate) struct Refuse;

impl Retrieve for Refuse {
    fn retrieve(
        &self,
        uri: &Uri<String>,
    ) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        Err(format!("{uri} is outside the schema, and {DISPLAY_NAME} fetches nothing").into())
    }
}
