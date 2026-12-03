//! `write`: adds a preference to the board the call opened, or replaces the
//! one on the same subject, in one put that expects the blob it read.
//! Every check runs before the put, so a refusal writes nothing.

use std::fmt::Write as _;
use std::sync::LazyLock;

use board_ops::{Host, PluginError};
use board_plugin::shape::{BoardPath, Slug, Tag};
use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::find::rank;
use crate::records::{MOST_DESCRIPTION, PreferenceRecord, Priority, When};
use crate::store::{Held, Store, read};
use crate::{refusal, refused, today};

/// A match at or above this share of words is the same subject, which a
/// write replaces.
const REPLACE_AT: f64 = 0.5;
/// A match at or above this share, and below [`REPLACE_AT`], may be the
/// same subject, which a write refuses without `replaces` or `new`.
const ASK_AT: f64 = 0.2;

/// What a credential looks like: a GitHub, OpenAI-style, AWS or Slack
/// token, a private key, or a password or key assigned a value.
static SECRETS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"gh[pousr]_[A-Za-z0-9]{30,}",
        r"sk-[A-Za-z0-9_-]{20,}",
        r"AKIA[0-9A-Z]{16}",
        r"xox[abprs]-[A-Za-z0-9-]{10,}",
        r"-----BEGIN [A-Z ]*PRIVATE KEY-----",
        r"(?i)\b(password|passwd|secret|token|api[_-]?key)\s*[:=]\s*\S{8,}",
    ]
    .iter()
    .map(|pattern| Regex::new(pattern).expect("each pattern is a constant regex"))
    .collect()
});

/// Whether `text` looks like it holds a credential.
pub(crate) fn holds_secret(text: &str) -> bool {
    SECRETS.iter().any(|pattern| pattern.is_match(text))
}

/// The preference to write. It sets `when` or `everywhere`, so the writer
/// chooses where it applies. Left out, `refines`, `priority` and `roles`
/// keep a replaced preference's own.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "WriteInput")]
pub(crate) struct Input {
    /// The preference's name, which names its file.
    #[schemars(with = "Slug")]
    name: String,
    /// The rule in one line, at most 500 characters.
    #[schemars(length(min = 1, max = MOST_DESCRIPTION))]
    description: String,
    /// The full text: the rule, why the owner wants it and how to apply it.
    #[schemars(length(min = 1))]
    text: String,
    /// Where it applies. Set it or `everywhere`, not both.
    when: Option<When>,
    /// true when it applies wherever its board is read, which from the
    /// personal board is every session. Set it or `when`, not both.
    #[serde(default)]
    everywhere: bool,
    /// The preference it narrows, such as /preferences/no-drafts.md.
    #[schemars(with = "Option<BoardPath>")]
    refines: Option<String>,
    /// high sorts it before the others.
    priority: Option<Priority>,
    /// The roles it binds, such as lead.
    #[schemars(with = "Option<Vec<Slug>>")]
    roles: Option<Vec<String>>,
    /// The name of the preference this one replaces.
    #[schemars(with = "Option<Slug>")]
    replaces: Option<String>,
    /// true to add it beside preferences on a near subject.
    #[serde(default)]
    new: bool,
}

/// Where the preference was written, its name, and the preference it
/// replaced, if any.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "WriteOutput")]
pub(crate) struct Output {
    path: String,
    name: String,
    replaced: Option<String>,
}

/// The refusal of an input that sets neither `when` nor `everywhere`,
/// whose hint names the board's id for `when.board` when it holds one.
fn where_unset(host: &dyn Host) -> PluginError {
    let mut refused = refusal(
        "preferences::write::where_unset",
        "the input sets neither when nor everywhere, so it does not say where the preference \
         applies"
            .to_owned(),
        &[],
    );
    let example = host.board_id().map_or_else(
        || {
            "set when, such as {\"repo\": [\"owner/name\"]}; this board holds no id for \
             when.board to name until `board id show --apply` gives it one"
                .to_owned()
        },
        |id| {
            format!(
                "set when, such as {{\"board\": [\"{}\"]}} for this board",
                id.as_str()
            )
        },
    );
    refused.hint = Some(format!(
        "{example}, or set everywhere to true for a preference that applies wherever its \
         board is read"
    ));
    refused
}

pub(crate) fn write(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let asked: Input = PluginError::read_input("preferences", "write", input)?;
    if asked.replaces.is_some() && asked.new {
        return Err(refusal(
            "preferences::write::replaces_and_new",
            "write takes replaces or new, not both".to_owned(),
            &[],
        ));
    }
    let when = asked.when.clone().filter(|when| *when != When::default());
    if when.is_some() && asked.everywhere {
        return Err(refusal(
            "preferences::write::when_and_everywhere",
            "write takes when or everywhere, not both".to_owned(),
            &[],
        ));
    }
    if when.is_none() && !asked.everywhere {
        return Err(where_unset(host));
    }
    if asked.description.contains(['\n', '\r']) {
        return Err(refusal(
            "preferences::write::multiline",
            "the description must be one line; put the rest in text".to_owned(),
            &[],
        ));
    }
    if holds_secret(&asked.description) || holds_secret(&asked.text) {
        let mut refused = refusal(
            "preferences::write::secret",
            "the text looks like it holds a credential, and a preference never holds one"
                .to_owned(),
            &[],
        );
        refused.hint = Some("remove the credential and name where it is kept instead".to_owned());
        return Err(refused);
    }
    let store = read(host, "")?;
    let parent = match &asked.refines {
        Some(path) => Some(store.at(path).ok_or_else(|| {
            refusal(
                "preferences::refines::not_found",
                format!("no typed preference of this board is at {path}"),
                &[("refines", path)],
            )
        })?),
        None => None,
    };
    let target = target(&store, &asked, parent)?;
    let old = target.map(|held| &held.record);
    let record = PreferenceRecord {
        tag: Tag::default(),
        name: old.map_or_else(|| asked.name.clone(), |old| old.name.clone()),
        description: asked.description.trim().to_owned(),
        date: today(host),
        when,
        refines: asked
            .refines
            .clone()
            .or_else(|| old.and_then(|old| old.refines.clone())),
        priority: asked.priority.or_else(|| old.and_then(|old| old.priority)),
        roles: (asked.roles.clone()).unwrap_or_else(|| old.map_or_default(|old| old.roles.clone())),
    };
    let refined = match (&asked.refines, parent) {
        (Some(_), Some(parent)) => Some(parent),
        _ => record.refines.as_deref().and_then(|path| store.at(path)),
    };
    if let Some(parent) = refined {
        narrows(&record, parent)?;
    }
    let path = target.map_or_else(
        || format!("{}/{}.md", crate::PATH, record.name),
        |held| held.path.clone(),
    );
    let text = render(&record, &asked.text);
    let line = json!({
        "path": path,
        "expect": target.map_or("none", |held| held.blob.as_str()),
        "text": text,
    });
    (host.put(&[line])).map_err(|error| refused("put", &error.refusal()))?;
    let output = Output {
        path,
        name: record.name,
        replaced: target.map(|held| held.record.name.clone()),
    };
    Ok(serde_json::to_value(output).expect("the output is plain data"))
}

/// The preference the write replaces: the one `replaces` names, the one of
/// the same name, or the one on the same subject. A preference on a near
/// subject is refused without `new`. The preference refined, and its own
/// ancestors, never count as a near subject.
fn target<'a>(
    store: &'a Store,
    asked: &Input,
    parent: Option<&Held>,
) -> Result<Option<&'a Held>, PluginError> {
    if let Some(name) = &asked.replaces {
        return store.named(name).map(Some).ok_or_else(|| {
            refusal(
                "preferences::replaces::not_found",
                format!("no typed preference of this board is named {name}"),
                &[("replaces", name)],
            )
        });
    }
    if let Some(held) = store.named(&asked.name) {
        return Ok(Some(held));
    }
    if asked.new {
        return Ok(None);
    }
    let mut chain = Vec::new();
    let mut at = parent.map(|parent| parent.path.clone());
    while let Some(path) = at.take() {
        if chain.contains(&path) {
            break;
        }
        at = store.at(&path).and_then(|held| held.record.refines.clone());
        chain.push(path);
    }
    let candidates: Vec<&Held> = (store.held.iter())
        .filter(|held| !chain.contains(&held.path))
        .collect();
    let ranked = rank(&asked.name, &asked.description, &candidates);
    match ranked.first() {
        Some((share, held)) if *share >= REPLACE_AT => Ok(Some(held)),
        Some((share, _)) if *share >= ASK_AT => {
            let near: Vec<String> = (ranked.iter().take(3))
                .map(|(score, held)| {
                    format!(
                        "{} ({score:.2}): {}",
                        held.record.name, held.record.description
                    )
                })
                .collect();
            let mut refused = refusal(
                "preferences::write::near_duplicate",
                format!(
                    "these preferences may cover the same subject: {}",
                    near.join("; ")
                ),
                &[],
            );
            refused.fields.insert(
                "near".to_owned(),
                (ranked.iter().take(3))
                    .map(|(_, held)| Value::from(held.record.name.clone()))
                    .collect(),
            );
            refused.hint = Some(
                "pass replaces with one's name to replace it, or new to add a separate preference"
                    .to_owned(),
            );
            Err(refused)
        }
        _ => Ok(None),
    }
}

/// Refuses `record` unless its `when` narrows `parent`'s.
fn narrows(record: &PreferenceRecord, parent: &Held) -> Result<(), PluginError> {
    let empty = When::default();
    let mine = record.when.as_ref().unwrap_or(&empty);
    let theirs = parent.record.when.as_ref().unwrap_or(&empty);
    match mine.not_narrowing(theirs) {
        None => Ok(()),
        Some(why) => {
            let mut refused = refusal(
                "preferences::write::not_narrower",
                format!("{} does not narrow {}: {why}", record.name, parent.path),
                &[("refines", &parent.path)],
            );
            refused.hint = Some(
                "a refinement sets every facet of when its parent sets, each to a subset, and at least one more narrowly"
                    .to_owned(),
            );
            Err(refused)
        }
    }
}

/// A list of `values` in YAML's flow style, each quoted as JSON quotes it.
fn flow(values: &[String]) -> String {
    let quoted: Vec<String> = values
        .iter()
        .map(|value| Value::from(value.as_str()).to_string())
        .collect();
    format!("[{}]", quoted.join(", "))
}

/// The Markdown file of `record` with `text` after its frontmatter.
pub(crate) fn render(record: &PreferenceRecord, text: &str) -> String {
    let mut out = format!(
        "---\n$type: {}\nname: {}\ndescription: {}\ndate: {}\n",
        <PreferenceRecord as board_plugin::shape::Record>::TYPE,
        record.name,
        Value::from(record.description.as_str()),
        record.date
    );
    if let Some(when) = &record.when {
        out.push_str("when:\n");
        for (facet, values) in [
            ("board", &when.board.0),
            ("repo", &when.repo.0),
            ("org", &when.org.0),
            ("path", &when.path.0),
        ] {
            if !values.is_empty() {
                let _ = writeln!(out, "  {facet}: {}", flow(values));
            }
        }
    }
    if let Some(refines) = &record.refines {
        let _ = writeln!(out, "refines: {}", Value::from(refines.as_str()));
    }
    if record.priority == Some(Priority::High) {
        out.push_str("priority: high\n");
    }
    if !record.roles.is_empty() {
        let _ = writeln!(out, "roles: {}", flow(&record.roles));
    }
    out.push_str("---\n\n");
    out.push_str(text.trim());
    out.push('\n');
    out
}
