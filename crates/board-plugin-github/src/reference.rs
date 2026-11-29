//! `ref`: record one pull request or issue, asking GitHub only when it is
//! not yet recorded.

use board_ops::{Host, PluginError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::gh;
use crate::objects::{Held, Kind, Object, held, write};

/// Record one pull request or issue.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RefInput")]
pub(crate) struct Input {
    /// The pull request or issue as owner/repo#number, such as octo/widgets#12.
    #[schemars(regex(pattern = crate::objects::REF_PATTERN))]
    #[serde(rename = "ref")]
    reference: String,
}

/// The record for the reference, and whether this call wrote it.
///
/// `written` is false when the record was already there; nothing was asked of
/// GitHub and nothing was written. `url` is the page the record's
/// repository and number give. `title` is null when the record holds none.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RefOutput")]
pub(crate) struct Output {
    path: String,
    #[serde(rename = "type")]
    #[schemars(schema_with = "reported")]
    kind: Kind,
    written: bool,
    url: String,
    title: Option<String>,
}

/// Writes the record for `owner/repo#number` with an expect-none put, or
/// reports the one already there.
pub(crate) fn reference(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input { reference } = PluginError::read_input("github", "ref", input)?;
    let Some(object) = Object::parse(&reference) else {
        return Err(PluginError {
            code: "github::call::bad_input".to_owned(),
            message: format!("{reference} is not owner/repo#number"),
            fields: Map::new(),
            hint: None,
        });
    };
    if let Some(Held { path, kind, record }) = held(host, &object)? {
        return Ok(answer(path, &object, kind, &record, false));
    }
    let endpoint = object.endpoint();
    let Some(issue) = gh::api(host, &endpoint)? else {
        let Object {
            owner,
            repo,
            number,
        } = &object;
        let mut fields = Map::new();
        fields.insert("ref".to_owned(), Value::from(reference.as_str()));
        return Err(PluginError {
            code: "github::ref::not_found".to_owned(),
            message: format!(
                "GitHub has no pull request or issue {reference}, or gh's account cannot see it; \
                 check the number with `gh issue view {number} --repo {owner}/{repo}`"
            ),
            fields,
            hint: None,
        });
    };
    let kind = if issue.contains_key("pull_request") {
        Kind::Pull
    } else {
        Kind::Issue
    };
    let title = (issue.get("title").and_then(Value::as_str)).filter(|title| !title.is_empty());
    let (path, record) = write(host, &object, kind, title)?;
    Ok(answer(path, &object, kind, &record, true))
}

/// What `ref` reports about the record of `object` at `path`, with the
/// page its record derives.
fn answer(
    path: String,
    object: &Object,
    kind: Kind,
    record: &Map<String, Value>,
    written: bool,
) -> Value {
    let title = (record.get("title").and_then(Value::as_str)).map(str::to_owned);
    let output = Output {
        path,
        kind,
        written,
        url: object.named(kind).url(),
        title,
    };
    serde_json::to_value(output).expect("the output is plain strings and booleans")
}

/// The schema of the type `ref` reports: a v2 type. It keeps the v1 types
/// `ref` reported before v2, since a released enum never loses a value
/// (docs/architecture/released.md).
fn reported(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    let types: Vec<&str> = (Kind::ALL.into_iter())
        .map(Kind::record_type)
        .chain(Kind::ALL.into_iter().map(Kind::old_type))
        .collect();
    schemars::json_schema!({"type": "string", "enum": types})
}
