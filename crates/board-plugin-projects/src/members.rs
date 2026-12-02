//! The members of each project's folder: every record and Markdown file
//! under `/projects/<name>/`, with the fields of the plans records among
//! them that the counts, the decisions, the answers and the last activity
//! read.

use std::collections::BTreeMap;

use board_ops::{Host, Limit, PluginError, literal};
use board_plugin::shape::Actor;
use serde_json::Value;

use crate::refused;

/// The types of the decisions `show` lists, and of the answers.
const DECISION: &str = "plans/decision/v1";
const ANSWERS: [&str; 2] = ["plans/answer/v1", "plans/answer/v2"];

/// The types of the plans records whose times say when a project was last
/// active.
const STAMPED: [&str; 5] = [
    "plans/question/v1",
    "plans/question/v2",
    ANSWERS[0],
    ANSWERS[1],
    DECISION,
];

/// One entry in a project's folder: its path, its type, and the fields
/// `show` and the counts read of it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Member {
    pub(crate) path: String,
    pub(crate) kind: Option<String>,
    pub(crate) decision: Option<String>,
    /// Its `decided`, `answered` or `asked` time, as written.
    pub(crate) stamp: Option<String>,
    /// That time in UTC, to the second.
    pub(crate) utc: Option<String>,
    /// Who wrote it, when its `by` is an actor.
    pub(crate) by: Option<Actor>,
    /// An answer's `question`, as the record stores it, its `choice` and
    /// its `words`.
    pub(crate) question: Option<String>,
    pub(crate) choice: Option<String>,
    pub(crate) words: Option<String>,
}

impl Member {
    pub(crate) fn is_decision(&self) -> bool {
        self.kind.as_deref() == Some(DECISION)
    }

    pub(crate) fn is_answer(&self) -> bool {
        (self.kind.as_deref()).is_some_and(|kind| ANSWERS.contains(&kind))
    }
}

/// The records and Markdown files in each of `folders`, by folder, read in
/// two queries whatever the number of folders.
pub(crate) fn members(
    host: &dyn Host,
    folders: &[&str],
) -> Result<BTreeMap<String, Vec<Member>>, PluginError> {
    let mut by_folder: BTreeMap<String, Vec<Member>> = (folders.iter())
        .map(|folder| ((*folder).to_owned(), Vec::new()))
        .collect();
    if folders.is_empty() {
        return Ok(by_folder);
    }
    let ranges: Vec<String> = (folders.iter())
        .map(|folder| {
            format!(
                "(logical >= {} AND logical < {})",
                literal(&format!("{folder}/")),
                literal(&format!("{folder}0"))
            )
        })
        .collect();
    let within = ranges.join(" OR ");
    let stamped: Vec<String> = STAMPED.iter().map(|each| literal(each)).collect();
    let entries = format!(
        "SELECT logical, type FROM entries WHERE ({within}) AND logical IS NOT NULL \
         AND (kind = 'record' OR logical GLOB '*.md') ORDER BY logical"
    );
    // SQLite's strftime reads the time with its offset and writes it in
    // UTC to the second, or gives null for text that is no time, so the
    // latest time is the greatest text.
    let fields = format!(
        "SELECT logical, json_extract(body, '$.decision'), stamp, \
         strftime('%Y-%m-%dT%H:%M:%SZ', stamp), json_extract(body, '$.by'), \
         json_extract(body, '$.question'), json_extract(body, '$.choice'), \
         json_extract(body, '$.words') FROM (SELECT logical, body, \
         COALESCE(json_extract(body, '$.decided'), json_extract(body, '$.answered'), \
         json_extract(body, '$.asked')) AS stamp FROM records WHERE ({within}) \
         AND type IN ({}) AND logical IS NOT NULL)",
        stamped.join(", ")
    );
    let read = |sql: &str| {
        (host.query(sql, Limit::ALL))
            .map(|report| report.rows)
            .map_err(|error| refused("query", &error.refusal()))
    };
    let mut extra: BTreeMap<String, Member> = BTreeMap::new();
    for row in read(&fields)? {
        if let [
            Value::String(logical),
            decision,
            stamp,
            utc,
            by,
            question,
            choice,
            words,
        ] = row.as_slice()
        {
            let text = |value: &Value| value.as_str().map(str::to_owned);
            let member = Member {
                decision: text(decision),
                stamp: text(stamp),
                utc: text(utc),
                by: actor(by),
                question: text(question),
                choice: text(choice),
                words: text(words),
                ..Member::default()
            };
            extra.insert(logical.clone(), member);
        }
    }
    for row in read(&entries)? {
        let [Value::String(logical), kind] = row.as_slice() else {
            continue;
        };
        let Some(folder) = (folders.iter()).find(|folder| {
            (logical.strip_prefix(**folder)).is_some_and(|rest| rest.starts_with('/'))
        }) else {
            continue;
        };
        let member = Member {
            path: logical.clone(),
            kind: kind.as_str().map(str::to_owned),
            ..extra.remove(logical).unwrap_or_default()
        };
        (by_folder.entry((*folder).to_owned()).or_default()).push(member);
    }
    Ok(by_folder)
}

/// The actor a record's `by` names: SQLite's `json_extract` gives an
/// object as its JSON text. Any other value names nobody.
fn actor(by: &Value) -> Option<Actor> {
    let text = by.as_str()?;
    serde_json::from_str(text).ok()
}

/// The latest of the times the plans records among `members` state, in
/// UTC, or none when none states one that reads as a time.
pub(crate) fn last_activity(members: &[Member]) -> Option<String> {
    members.iter().filter_map(|member| member.utc.clone()).max()
}
