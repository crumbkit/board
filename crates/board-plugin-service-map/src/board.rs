//! Reading and writing the board for every capability: a query's rows, the
//! records under a prefix, a batch of puts, and the plugin's own refusals
//! and warnings.

use board_model::{PluginCode, PluginName, Refusal};
use board_ops::{Host, Limit, PluginError, PutReport, literal};
use board_plugin::shape::TREE_CODES;
use serde_json::{Map, Value};

/// `service-map::board::refused`, for Board's refusal of `board <command>`.
pub(crate) fn refused(command: &str, refusal: &Refusal) -> PluginError {
    PluginError::board_refused("service-map", command, refusal)
}

/// A refusal of the plugin's own, with `fields`.
pub(crate) fn refusal(code: &str, message: String, fields: &[(&str, Value)]) -> PluginError {
    PluginError {
        code: code.to_owned(),
        message,
        fields: (fields.iter())
            .map(|(name, value)| ((*name).to_owned(), value.clone()))
            .collect::<Map<_, _>>(),
        hint: None,
    }
}

/// Warns with `error`, one of the plugin's own.
pub(crate) fn warn(host: &dyn Host, error: &PluginError) {
    let plugin: PluginName = "service-map".parse().expect("service-map is a plugin name");
    let code = PluginCode::parse(&plugin, error.code.clone()).expect(
        "every code the plugin gives is `service-map::<area>::<reason>`; its tests warn with each",
    );
    let mut refusal = Refusal::plugin(code, error.message.clone(), error.fields.clone());
    refusal.hint.clone_from(&error.hint);
    host.warn(&refusal);
}

/// Each row of `sql`, every one of them.
pub(crate) fn rows(host: &dyn Host, sql: &str) -> Result<Vec<Vec<Value>>, PluginError> {
    let report =
        (host.query(sql, Limit::ALL)).map_err(|error| refused("query", &error.refusal()))?;
    Ok(report.rows)
}

/// A record the board holds: its path, its blob, and its body when Board
/// reads it whole.
pub(crate) struct Held {
    pub(crate) path: String,
    pub(crate) blob: String,
    pub(crate) body: Option<Value>,
}

/// Every record of `types` whose path starts with `prefix`, in path order.
/// A record Board marks degraded for its own content has no body.
pub(crate) fn held(
    host: &dyn Host,
    types: &[&str],
    prefix: &str,
) -> Result<Vec<Held>, PluginError> {
    let types: Vec<String> = types.iter().map(|each| literal(each)).collect();
    let sql = format!(
        "SELECT logical, blob, code, body FROM records WHERE type IN ({}) AND \
         substr(logical, 1, {}) = {} ORDER BY logical",
        types.join(", "),
        prefix.chars().count(),
        literal(prefix),
    );
    Ok((rows(host, &sql)?.into_iter())
        .filter_map(|row| {
            let [Value::String(path), Value::String(blob), code, body] = &row[..] else {
                return None;
            };
            let whole = code.is_null() || TREE_CODES.iter().any(|tree| code == *tree);
            let body = match body {
                Value::String(text) => serde_json::from_str(text).ok(),
                Value::Null => None,
                other => Some(other.clone()),
            };
            Some(Held {
                path: path.clone(),
                blob: blob.clone(),
                body: body.filter(|_| whole),
            })
        })
        .collect())
}

/// Writes `lines` in one commit.
pub(crate) fn put(host: &dyn Host, lines: &[Value]) -> Result<PutReport, PluginError> {
    host.put(lines)
        .map_err(|error| refused("put --batch", &error.refusal()))
}
