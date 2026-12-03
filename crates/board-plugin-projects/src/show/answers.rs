//! The `answers` section of `show`: each answer in the project's folder,
//! newest first, with the text of the question it answers.

use std::collections::BTreeMap;

use board_ops::{Host, Limit, PluginError, literal};
use board_plugin::shape::{Prose, Ref, Timestamp};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::members::Member;
use crate::read::Held;
use crate::refused;

/// The question types whose text an answer's `question` gives.
const QUESTIONS: [&str; 2] = ["plans/question/v1", "plans/question/v2"];

/// An answer in the project's folder: the question's text, null when it
/// cannot be read; the option the owner chose; the owner's words; and when
/// they gave them, in UTC.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AnswerRow {
    #[schemars(with = "Ref")]
    path: String,
    #[schemars(with = "Option<Prose>")]
    question: Option<String>,
    option: Option<String>,
    #[schemars(with = "Prose")]
    text: String,
    #[schemars(with = "Timestamp")]
    answered: String,
}

/// The rows of each of `members` that is an answer whose words and time
/// read, newest first, and the members left over, which `records` lists.
pub(crate) fn answers(
    host: &dyn Host,
    held: &Held,
    members: Vec<Member>,
) -> Result<(Vec<AnswerRow>, Vec<Member>), PluginError> {
    let (mut answered, others): (Vec<Member>, Vec<Member>) = (members.into_iter())
        .partition(|member| member.is_answer() && member.words.is_some() && member.utc.is_some());
    answered.sort_by(|a, b| (&b.utc, &a.path).cmp(&(&a.utc, &b.path)));
    let asked: Vec<String> = (answered.iter())
        .filter_map(|member| member.question.as_deref())
        .map(|question| held.logical(question))
        .collect();
    let texts = texts(host, &asked)?;
    let rows = (answered.into_iter())
        .map(|member| AnswerRow {
            question: (member.question.as_deref())
                .and_then(|question| texts.get(&held.logical(question)).cloned()),
            option: member.choice,
            text: member.words.unwrap_or_default(),
            answered: member.utc.unwrap_or_default(),
            path: member.path,
        })
        .collect();
    Ok((rows, others))
}

/// The text of each question at `paths` that is a question record, by
/// path, read in one query.
fn texts(host: &dyn Host, paths: &[String]) -> Result<BTreeMap<String, String>, PluginError> {
    if paths.is_empty() {
        return Ok(BTreeMap::new());
    }
    let listed: Vec<String> = paths.iter().map(|path| literal(path)).collect();
    let types: Vec<String> = QUESTIONS.iter().map(|kind| literal(kind)).collect();
    let sql = format!(
        "SELECT logical, json_extract(body, '$.question') FROM records \
         WHERE logical IN ({}) AND type IN ({})",
        listed.join(", "),
        types.join(", ")
    );
    let rows = (host.query(&sql, Limit::ALL))
        .map_err(|error| refused("query", &error.refusal()))?
        .rows;
    Ok((rows.iter())
        .filter_map(|row| match row.as_slice() {
            [Value::String(path), Value::String(text)] => Some((path.clone(), text.clone())),
            _ => None,
        })
        .collect())
}
