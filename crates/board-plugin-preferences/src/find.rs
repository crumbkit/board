//! `find`: the preferences of the session's board and the personal board
//! ranked by how many words of their name and rule they share with the
//! words asked for, as `write` ranks a new preference against the old.

use std::collections::BTreeSet;

use board_ops::{Host, PluginError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::session::{PERSONAL, facets, personal};
use crate::store::{Held, read};

/// The most preferences `find` lists.
const LISTED: usize = 10;

/// Words too common to tell two subjects apart.
const STOPWORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "for", "from", "has", "have", "in", "is",
    "it", "its", "of", "on", "or", "that", "the", "this", "to", "with", "when", "before", "after",
    "than", "then", "them", "they", "will", "you", "your", "what", "does", "do",
];

/// The words of `name` and `description` that tell a subject apart:
/// lowercase runs of letters and digits, no stopword or single
/// character, and a plural `s` dropped from a word over three letters.
pub(crate) fn tokens(name: &str, description: &str) -> BTreeSet<String> {
    let text = format!("{} {description}", name.replace('-', " ")).to_lowercase();
    (text.split(|c: char| !c.is_ascii_alphanumeric()))
        .filter(|word| word.len() > 1 && !STOPWORDS.contains(word))
        .map(|word| match word.strip_suffix('s') {
            Some(stem) if word.len() > 3 => stem.to_owned(),
            _ => word.to_owned(),
        })
        .collect()
}

/// The share of the words of both that both hold.
pub(crate) fn similarity(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    let count = |words: usize| f64::from(u32::try_from(words).unwrap_or(u32::MAX));
    let union = a.union(b).count();
    if union == 0 {
        return 0.0;
    }
    count(a.intersection(b).count()) / count(union)
}

/// `candidates` that share a word with `name` and `description`, most
/// alike first, then by name.
pub(crate) fn rank<'a>(
    name: &str,
    description: &str,
    candidates: &[&'a Held],
) -> Vec<(f64, &'a Held)> {
    let mine = tokens(name, description);
    let mut scored: Vec<(f64, &Held)> = (candidates.iter())
        .map(|held| {
            (
                similarity(&mine, &tokens(&held.record.name, &held.record.description)),
                *held,
            )
        })
        .filter(|(score, _)| *score > 0.0)
        .collect();
    scored.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.record.name.cmp(&b.1.record.name))
    });
    scored
}

/// The words to rank by.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "FindInput")]
pub(crate) struct Input {
    /// The subject, such as `draft pull requests`.
    #[schemars(length(min = 1))]
    words: String,
}

/// One preference found: its board and path, its name and rule, and its
/// score, the share of words it shares with the words asked for.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Row {
    board: String,
    path: String,
    name: String,
    description: String,
    score: f64,
}

/// At most 10 preferences, most alike first.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "FindOutput")]
pub(crate) struct Output {
    found: Vec<Row>,
}

pub(crate) fn find(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let asked: Input = PluginError::read_input("preferences", "find", input)?;
    let elsewhere = personal(host).ok();
    let board = facets(host, matches!(elsewhere, Some(None))).board;
    let own = read(host, &board)?;
    let other = match &elsewhere {
        Some(Some(personal)) => Some(read(personal.as_ref(), PERSONAL)?),
        _ => None,
    };
    let mut candidates: Vec<(&str, &Held)> =
        own.held.iter().map(|held| (board.as_str(), held)).collect();
    if let Some(other) = &other {
        candidates.extend(other.held.iter().map(|held| (PERSONAL, held)));
    }
    let held: Vec<&Held> = candidates.iter().map(|(_, held)| *held).collect();
    let found = (rank("", &asked.words, &held).into_iter().take(LISTED))
        .map(|(score, held)| {
            let at = candidates.iter().find(|(_, one)| std::ptr::eq(*one, held));
            Row {
                board: at.map_or(PERSONAL, |(board, _)| board).to_owned(),
                path: held.path.clone(),
                name: held.record.name.clone(),
                description: held.record.description.clone(),
                score: (score * 100.0).round() / 100.0,
            }
        })
        .collect();
    Ok(serde_json::to_value(Output { found }).expect("the output is plain data"))
}
