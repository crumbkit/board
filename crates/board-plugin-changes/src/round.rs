//! `changes.round`: ask the owner to sign, with one Touch ID, a round of
//! answers and decisions, each named by the board that holds it, its path
//! there and the digest of its content. Owner checks count an answer or a
//! decision only when an approved round names it with its current content
//! (`gates::owner_gave`), because `by.person` and `written_by` are claims
//! any writer can make.
//!
//! A round is one approval of the capability `changes.round` asked through
//! `Host::decide` in the personal board, so it adds no statement layout and
//! no signing namespace: Board signs it as it signs every approval.

// owed: /rules/board/signing-optional-replan-after-signed-rounds - revise the signing-optional plan so an unsigned answer counts only while signing is off

use board_model::{Code, Digest, Refusal, canonical_json};
use board_ops::{DecideReport, Elsewhere, Host, PluginError, Shown};
use board_plugin::shape::Ref;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::board::{logical, refused};
use crate::change::{Referenced, attached, referenced};
use crate::gates::DECISION_TYPE;
use crate::gates::kinds::ANSWER_TYPE;
use crate::gates::typed::ANSWER_V2;
use crate::records::OwnerQuestion;
use crate::{PLUGIN, refusal, to_value};

/// The capability the owner approves.
pub(crate) const ROUND: &str = "changes.round";
/// The most items a round names, so the owner reads the whole list in the
/// time the signer gives.
pub(crate) const MOST: usize = 20;
/// The most characters the lines of one round hold together, so the owner
/// reads them all before the signer times out after 20 seconds: about 200
/// words, which a reader skims at about 600 words a minute. The parts a
/// gate reads are shown whole and the question is cut first, so most of a
/// line is what the owner signs.
pub(crate) const READ: usize = 1_200;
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
/// path there, its type, the SHA-256 of its canonical JSON, for an answer
/// the SHA-256 of the question it answers, that question's path and the
/// text of the option it chose, the line the owner reads, and each record a
/// gate may read through it. The owner checks read an answer's meaning from
/// its question, and read the records a decision's refs or an answer's
/// option name, so the round binds those too, and an edit of any stops the
/// item counting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RoundItem")]
pub(crate) struct Item {
    pub(crate) board: String,
    pub(crate) path: String,
    #[serde(rename = "type")]
    pub(crate) kind: String,
    pub(crate) digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) question: Option<String>,
    /// For an answer, the path of the question it names, in the board that
    /// holds the answer, as its `question` field gives it. A round signed
    /// before Board wrote this field leaves it out, and still counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Ref<OwnerQuestion>>")]
    pub(crate) question_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) chosen: Option<String>,
    pub(crate) line: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) bound: Vec<Bound>,
}

/// A record a gate reads through an item's record, such as the
/// understanding check a decision's refs name: its path in the board that
/// holds the item's record, and the SHA-256 of its canonical JSON without
/// the fields later work adds, such as an understanding check's rechecks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RoundBound")]
pub(crate) struct Bound {
    pub(crate) path: String,
    pub(crate) digest: String,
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
    /// Each record given whose board's signed rounds are off, so its owner
    /// checks count it without a round and the round asks nothing for it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    not_required: Vec<String>,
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
    let (mut items, mut not_required) = (Vec::with_capacity(paths.len()), Vec::new());
    let own = crate::signed_rounds::own(host).on;
    for path in &paths {
        match item(host, own, path)? {
            Some(each) => items.push(each),
            None => not_required.push(path.clone()),
        }
    }
    if items.is_empty() {
        return Ok(to_value(Output {
            at: None,
            effect: None,
            state: None,
            items,
            unsigned: None,
            not_required,
        }));
    }
    readable(&items)?;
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
        not_required,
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

/// The characters the lines of `items` hold together.
pub(crate) fn read_chars(items: &[Item]) -> usize {
    items.iter().map(|each| each.line.chars().count()).sum()
}

/// `Ok` when the owner can read the lines of `items` in the signer's time,
/// and `changes::round::too_long` when they pass [`READ`] characters.
pub(crate) fn readable(items: &[Item]) -> Result<(), PluginError> {
    let chars = read_chars(items);
    if chars <= READ {
        return Ok(());
    }
    Err(refusal(
        "changes::round::too_long",
        format!(
            "the lines of this round hold {chars} characters, more than the {READ} the owner \
             reads before the signer times out; split it into smaller rounds"
        ),
        [("chars", json!(chars)), ("most", json!(READ))],
    ))
}

/// The item for the record at `path` as its board's own changes read it:
/// the board, its path there and its content; none when that board's signed
/// rounds are off (`own` says it for the run's own board), so nothing is asked.
fn item(host: &dyn Host, own: bool, path: &str) -> Result<Option<Item>, PluginError> {
    let unread = |why: String| {
        refusal(
            "changes::round::unread",
            format!("{path} cannot be read ({why}); name a record Board reads"),
            [("path", json!(path))],
        )
    };
    let own_root = host_root(host)?;
    let place = (located(host, &own_root, &[path.to_owned()])?.pop()).flatten();
    let place = place.ok_or_else(|| unread("nothing is there".into()))?;
    let other =
        if place.own {
            None
        } else {
            let directory = Elsewhere::Directory(place.root.clone().into());
            let opened = host.board(&directory);
            Some(opened.map_err(|refusal| {
                unread(format!("{} {}", refusal.code.as_str(), refusal.message))
            })?)
        };
    let holder: &dyn Host = other.as_deref().unwrap_or(host);
    if !crate::signed_rounds::on_at(host, own, &own_root, &place.root) {
        return Ok(None);
    }
    built(holder, &place.root, &place.inner)
        .map(Some)
        .map_err(|unbuilt| match unbuilt {
            Unbuilt::Unread(code) => unread(code),
            Unbuilt::NotOwner(kind) => refusal(
                "changes::round::not_owner_record",
                format!(
                    "{path} is a {kind}; a round names only a {ANSWER_TYPE} or {ANSWER_V2}, or a \
                 {DECISION_TYPE}"
                ),
                [("path", json!(path))],
            ),
            Unbuilt::RepeatedOption(id) => refusal(
                "changes::round::repeated_option",
                format!(
                    "the question {path} answers gives two options the id {id}, so the line cannot \
                 show the one it chose; ask the question again with one id per option"
                ),
                [("path", json!(path)), ("id", json!(id))],
            ),
            Unbuilt::Hidden { part, character } => refusal(
                "changes::round::hidden_character",
                format!(
                    "the {part} of {path} holds {character}, a character that shows nothing or \
                 reorders the text around it, so the owner could read other text than the \
                 gates read; write the record without it and ask again"
                ),
                [("path", json!(path)), ("character", json!(character))],
            ),
            Unbuilt::Unbound(named) => refusal(
                "changes::round::unbound",
                format!(
                    "a typed field of {path} names {named}, which the board that holds {path} does \
                 not hold, so the round cannot bind it and the gates could read a record the \
                 owner did not sign; name a record in that board and ask again"
                ),
                [("path", json!(path)), ("named", json!(named))],
            ),
            Unbuilt::TooLong { part, chars, most } => refusal(
                "changes::round::too_long",
                format!(
                    "the {part} of {path} holds {chars} characters, more than the {most} a round \
                 shows whole; write a shorter record and ask again"
                ),
                [
                    ("path", json!(path)),
                    ("chars", json!(chars)),
                    ("most", json!(most)),
                ],
            ),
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
pub(crate) fn outcome(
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

mod bound;
mod cover;
mod item;
mod unsigned;

pub(crate) use bound::{binds_type, bound_of, named_paths};
#[cfg(test)]
use cover::matching;
pub(crate) use cover::{Rounds, candidates, signed};
#[cfg(test)]
use item::Place;
use item::built;
pub(crate) use item::{Unbuilt, line_of, located};

#[cfg(test)]
mod tests;
