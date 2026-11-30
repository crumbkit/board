//! `list`: each foreign reference in this board's own tree, with what it
//! names, its resolved row and how many local records name it.

use board_model::{LogicalPath, Source};
use board_ops::{Absent, Host, Limit, PluginError, literal};
use board_plugin::shape::{Record, RecordId, Ref, Summary, Url};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::records::ForeignRef;
use crate::refused;
use crate::resolve::{self, Row};

/// No input.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ListInput")]
pub(crate) struct Input {}

/// Each foreign reference, by path.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ListOutput")]
pub(crate) struct Output {
    references: Vec<Listed>,
}

/// One reference: its title and target as stored, its resolved row, and
/// how many records in this board's own tree name it.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Listed {
    #[schemars(with = "Ref<ForeignRef>")]
    path: String,
    #[schemars(with = "Summary")]
    title: String,
    #[schemars(with = "Option<Ref>")]
    board: Option<String>,
    #[schemars(with = "Option<RecordId>")]
    id: Option<String>,
    #[schemars(with = "Option<Url>")]
    url: Option<String>,
    resolved: Row,
    referenced_by: usize,
}

pub(crate) fn list(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input {} = PluginError::read_input("foreign", "list", input)?;
    let sql = format!(
        "SELECT logical, body FROM records WHERE source = 'worktree' AND type = {} \
         AND status = 'ok' AND logical IS NOT NULL ORDER BY logical",
        literal(ForeignRef::TYPE)
    );
    let rows = (host.query(&sql, Limit::ALL))
        .map_err(|error| refused("query", &error.refusal()))?
        .rows;
    let references: Vec<(String, ForeignRef)> = (rows.iter())
        .filter_map(|row| match row.as_slice() {
            [Value::String(logical), Value::String(body)] => {
                Some((logical.clone(), ForeignRef::from_body(body)?))
            }
            _ => None,
        })
        .collect();
    let resolved = resolve::rows(host, &references)?;
    let counts = referenced_by(host, &references)?;
    let references = (references.into_iter().zip(resolved).zip(counts))
        .map(|(((path, reference), resolved), referenced_by)| Listed {
            path,
            title: reference.title,
            board: reference.board,
            id: reference.id,
            url: reference.url,
            resolved,
            referenced_by,
        })
        .collect();
    Ok(serde_json::to_value(Output { references }).expect("a listed reference is strings"))
}

/// How many records in this board's own tree name each of `references`.
fn referenced_by(
    host: &dyn Host,
    references: &[(String, ForeignRef)],
) -> Result<Vec<usize>, PluginError> {
    let paths: Vec<LogicalPath> = (references.iter())
        .filter_map(|(path, _)| path.parse().ok())
        .collect();
    if paths.is_empty() {
        return Ok(vec![0; references.len()]);
    }
    let answers = (host.refs(&paths, Absent::Refuse, &[]))
        .map_err(|error| refused("refs", &error.refusal()))?;
    Ok((answers.into_iter())
        .map(|answer| {
            answer.map_or(0, |report| {
                (report.to.iter())
                    .filter(|incoming| incoming.source == Source::WorkingTree)
                    .map(|incoming| &incoming.path)
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
            })
        })
        .collect())
}
