//! `changes.round`: ask the owner to sign, with one Touch ID, a round of
//! answers and decisions, each named by the board that holds it, its path
//! there and the digest of its content. Owner checks count an answer or a
//! decision only when an approved round names it with its current content,
//! or a signed `changes.approve` followed it (`gates::owner_gave`), because
//! `by.person` and `written_by` are claims any writer can make.
//!
//! A round is one approval of the capability `changes.round` asked through
//! `Host::decide` in the personal board, so it adds no statement layout and
//! no signing namespace: Board signs it as it signs every approval.

use board_model::{Code, Digest, Refusal, canonical_json};
use board_ops::{DecideReport, Elsewhere, Host, PluginError, Shown};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::board::{self, logical, refused};
use crate::change::{Referenced, attached, referenced};
use crate::gates::DECISION_TYPE;
use crate::gates::kinds::ANSWER_TYPE;
use crate::{PLUGIN, refusal, to_value};

/// The capability the owner approves.
pub(crate) const ROUND: &str = "changes.round";
/// The most items a round names, so the owner reads the whole list in the
/// time the signer gives.
pub(crate) const MOST: usize = 20;
/// The most characters of an item's line.
const LINE: usize = 240;
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RoundInput")]
pub(crate) struct Input {
    /// The answers and decisions the round names, each a logical path in
    /// this board or through one of its mounts.
    #[serde(default)]
    #[schemars(extend("items" = {"type": "string", "pattern": "^/", "format": "board-path"}))]
    records: Vec<String>,
    /// List the attached answers and decisions of this board's open changes
    /// that no signature covers, and write nothing.
    #[serde(default)]
    unsigned: bool,
}

/// One item of a round: the root of the board that holds the record, its
/// path there, its type, the SHA-256 of its canonical JSON, and the line the
/// owner reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RoundItem")]
pub(crate) struct Item {
    pub(crate) board: String,
    pub(crate) path: String,
    #[serde(rename = "type")]
    pub(crate) kind: String,
    pub(crate) digest: String,
    pub(crate) line: String,
}

/// Whether the owner has approved, refused or not yet answered.
#[derive(Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum State {
    Asked,
    Approved,
    Refused,
}

/// What `changes round` wrote or listed.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RoundOutput")]
pub(crate) struct Output {
    /// Where the round is asked in the personal board; none for a listing.
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<String>,
    /// The effect's id, which `board answer <effect> approve` answers.
    #[serde(skip_serializing_if = "Option::is_none")]
    effect: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<State>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    items: Vec<Item>,
    /// With `unsigned`, each open change's attached answers and decisions
    /// that no signature covers, by board.
    #[serde(skip_serializing_if = "Option::is_none")]
    unsigned: Option<Vec<Unsigned>>,
}

/// The records of one board's open changes that no signature covers.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RoundUnsigned")]
pub(crate) struct Unsigned {
    board: String,
    changes: Vec<UnsignedChange>,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RoundUnsignedChange")]
pub(crate) struct UnsignedChange {
    change: String,
    records: Vec<String>,
}

pub(crate) fn round(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input { records, unsigned } = PluginError::read_input(PLUGIN, "round", input)?;
    if unsigned {
        return Ok(to_value(crate::round::unsigned::list(host)?));
    }
    let paths = checked(records)?;
    let mut items = Vec::with_capacity(paths.len());
    for path in &paths {
        items.push(item(host, path)?);
    }
    let (at, shown) = asked(&items);
    let personal = host
        .board(&Elsewhere::Personal)
        .map_err(|refusal| refused("decide", &refusal))?;
    let decided = personal.decide(ROUND, &logical(&at, "decide")?, Some(&shown));
    let (state, effect) = outcome(decided)?;
    Ok(to_value(Output {
        at: Some(at),
        effect,
        state: Some(state),
        items,
        unsigned: None,
    }))
}

/// `records`, each once in order, refused when there are none or more than
/// [`MOST`].
pub(crate) fn checked(records: Vec<String>) -> Result<Vec<String>, PluginError> {
    let mut paths: Vec<String> = Vec::new();
    for each in records {
        let each = each.trim_end_matches('/').to_owned();
        if !paths.contains(&each) {
            paths.push(each);
        }
    }
    if paths.is_empty() {
        return Err(refusal(
            "changes::round::empty",
            "a round names at least one answer or decision; give each with --records <path>, or \
             list those no signature covers with --unsigned true"
                .to_owned(),
            [("count", json!(0))],
        ));
    }
    if paths.len() > MOST {
        return Err(refusal(
            "changes::round::too_many",
            format!(
                "a round names at most {MOST} records, so the owner can read the list before the \
                 signer times out, and {} were given; split them into rounds of {MOST}",
                paths.len()
            ),
            [("count", json!(paths.len()))],
        ));
    }
    Ok(paths)
}

/// The item for the record at `path`: the board that holds it, its path
/// there and its content, read in that board as its own changes read it.
fn item(host: &dyn Host, path: &str) -> Result<Item, PluginError> {
    let unread = |why: String| {
        refusal(
            "changes::round::unread",
            format!("{path} cannot be read ({why}); name a record Board reads"),
            [("path", json!(path))],
        )
    };
    let located = board::resolve(host, path)?.ok_or_else(|| unread("nothing is there".into()))?;
    let location = &located.location;
    // A path that crosses no mount names a record of this board itself.
    let own = location.pointers.is_empty();
    let (root, inner) = if own {
        (host_root(host)?, path.to_owned())
    } else {
        let file = &location.path;
        let logical = file.strip_suffix(".json").unwrap_or(file);
        (root_of(&location.board.repository), format!("/{logical}"))
    };
    let other =
        if own {
            None
        } else {
            let directory = Elsewhere::Directory(located.location.board.repository.clone());
            let opened = host.board(&directory);
            Some(opened.map_err(|refusal| {
                unread(format!("{} {}", refusal.code.as_str(), refusal.message))
            })?)
        };
    let holder: &dyn Host = other.as_deref().unwrap_or(host);
    let found = referenced(holder, std::slice::from_ref(&inner))?;
    let Some((kind, body)) = found.get(&inner).cloned() else {
        let code = found
            .unreadable
            .first()
            .map_or("not found", |(_, code)| code);
        return Err(unread(code.to_owned()));
    };
    if kind != ANSWER_TYPE && kind != DECISION_TYPE {
        return Err(refusal(
            "changes::round::not_owner_record",
            format!("{path} is a {kind}; a round names only a {ANSWER_TYPE} or a {DECISION_TYPE}"),
            [("path", json!(path))],
        ));
    }
    let question = match body.get("question").and_then(Value::as_str) {
        Some(question) if kind == ANSWER_TYPE => {
            let read = referenced(holder, &[question.to_owned()])?;
            read.get(question).map(|(_, body)| body.clone())
        }
        _ => None,
    };
    let line = line_of(&kind, &body, question.as_ref());
    Ok(Item {
        board: root,
        path: inner,
        digest: digest(&body),
        kind,
        line,
    })
}

/// The root of the board at `repository` as a round names it: the
/// repository's path with its links resolved, so one board has one name
/// however a caller reaches it.
pub(crate) fn root_of(repository: &std::path::Path) -> String {
    (std::fs::canonicalize(repository).unwrap_or_else(|_| repository.to_path_buf()))
        .display()
        .to_string()
}

/// The root of the board `host` acts on, as [`root_of`] names it.
pub(crate) fn host_root(host: &dyn Host) -> Result<String, PluginError> {
    if let Some(root) = host.board_root() {
        return Ok(root_of(root));
    }
    let named = crate::phases::board_root(host)?.unwrap_or_default();
    Ok(root_of(std::path::Path::new(&named)))
}

/// The SHA-256 of `body`'s canonical JSON, as a round names it.
pub(crate) fn digest(body: &Map<String, Value>) -> String {
    let canonical = canonical_json(&Value::Object(body.clone()));
    Digest::of(canonical.as_bytes()).to_string()
}

/// The one line the owner reads for a record: a decision's text, or an
/// answer's question, the text of the option it chose and its words.
pub(crate) fn line_of(
    kind: &str,
    body: &Map<String, Value>,
    question: Option<&Map<String, Value>>,
) -> String {
    let field = |key: &str| body.get(key).and_then(Value::as_str).unwrap_or_default();
    let line = if kind == DECISION_TYPE {
        field("decision").to_owned()
    } else {
        let asked = question.and_then(|question| question.get("question")?.as_str());
        let chosen = (question.into_iter())
            .flat_map(|question| crate::gates::objects(question, "options"))
            .find(|option| option.get("id").and_then(Value::as_str) == Some(field("choice")))
            .and_then(|option| option.get("text")?.as_str());
        let choice = chosen.map_or_else(
            || match field("choice") {
                "" => String::new(),
                choice => format!("chose {choice}"),
            },
            |text| format!("chose: {text}"),
        );
        [asked.unwrap_or(field("question")), &choice, field("words")]
            .into_iter()
            .filter(|each| !each.is_empty())
            .collect::<Vec<_>>()
            .join(" / ")
    };
    let mut shown: String = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if shown.chars().count() > LINE {
        shown = shown.chars().take(LINE - 1).collect::<String>() + "…";
    }
    shown
}

/// Where the round is asked, which its items decide, so the same list asks
/// at the same path with the same effect id, and what the owner is shown.
pub(crate) fn asked(items: &[Item]) -> (String, Shown) {
    let record = json!({"round": items});
    let key = Digest::of(canonical_json(&record).as_bytes()).hex();
    let at = format!("/rounds/{}", &key[..16]);
    let bytes = serde_json::to_vec(&record).expect("a round of strings serializes");
    (at, Shown::Record(bytes))
}

/// What the decide answered: approved, or asked or refused with the
/// effect's id. Any other refusal of Board's is passed on.
fn outcome(
    decided: Result<DecideReport, Box<Refusal>>,
) -> Result<(State, Option<String>), PluginError> {
    match decided {
        Ok(report) => Ok((State::Approved, report.effect)),
        Err(refusal) => {
            let state = match refusal.code.as_str() {
                code if code == Code::SettingsAsked.as_str() => State::Asked,
                code if code == Code::SettingsRefused.as_str() => State::Refused,
                _ => return Err(refused("decide", &refusal)),
            };
            let effect = refusal.fields.get("effect").and_then(Value::as_str);
            Ok((state, effect.map(str::to_owned)))
        }
    }
}

/// The attached records of `path`, read, for a listing.
pub(crate) fn attached_records(host: &dyn Host, path: &str) -> Result<Referenced, PluginError> {
    referenced(host, &attached(host, path)?)
}

mod cover;
mod unsigned;

#[cfg(test)]
use cover::matching;
pub(crate) use cover::{Rounds, approved, candidates};

#[cfg(test)]
mod tests;
