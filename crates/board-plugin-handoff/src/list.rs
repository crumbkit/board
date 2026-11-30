//! `show` and `list`: the records the board holds, read from its index.

use std::collections::BTreeSet;

use board_ops::{Host, PluginError};
use board_plugin::shape::{Actor, BoardPath};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::doc::{Held, held, order, read, split, subject_of};
use crate::records::{Kind, Role};
use crate::{hinted, warn};

/// The record to show.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ShowInput")]
pub(crate) struct ShowInput {
    /// The project, change or task, such as /projects/lead.
    #[schemars(with = "BoardPath")]
    subject: String,
    /// The role, such as lead; the record with no role when left out.
    role: Option<Role>,
    /// The kind; handoff when left out.
    kind: Option<Kind>,
}

/// The current record, with its body.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ShowOutput")]
pub(crate) struct ShowOutput {
    path: String,
    title: String,
    kind: String,
    subject: String,
    role: Option<String>,
    by: Option<Actor>,
    written: String,
    /// The Markdown after the frontmatter, byte for byte.
    body: String,
    /// Other records also marked current for the same subject, kind and
    /// role, older than this one, such as one a mounted board holds.
    also_current: Vec<String>,
}

/// Which records to list.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ListInput")]
pub(crate) struct Input {
    /// Only records about this subject, such as /projects/lead.
    #[schemars(with = "Option<BoardPath>")]
    subject: Option<String>,
    /// Only records of this kind.
    kind: Option<Kind>,
    /// Only records of this role.
    role: Option<Role>,
    /// Add the superseded records.
    all: Option<bool>,
}

/// The records, by subject, kind and role, newest first within each.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ListOutput")]
pub(crate) struct Output {
    records: Vec<Row>,
}

/// One record.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Row {
    path: String,
    kind: Option<String>,
    subject: String,
    role: Option<String>,
    title: String,
    written: String,
    status: Option<String>,
    superseded_by: Option<String>,
}

pub(crate) fn show(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let ShowInput {
        subject,
        role,
        kind,
    } = PluginError::read_input("handoff", "show", input)?;
    let kind = kind.unwrap_or(Kind::Handoff);
    let subject = subject_of(&subject);
    // The flag a suggested command needs to read this kind again; handoff
    // is the default, so it needs none.
    let kind_flag = if kind == Kind::Handoff {
        String::new()
    } else {
        format!(" --kind {}", kind.name())
    };
    let about: Vec<Held> = (held(host)?.records.into_iter())
        .filter(|held| held.current() && held.kind == Some(kind) && held.group == subject)
        .collect();
    let mut found: Vec<Held> = (about.iter())
        .filter(|held| held.role == role)
        .cloned()
        .collect();
    newest_first(&mut found);
    let Some(newest) = found.first() else {
        let roles: BTreeSet<&str> = (about.iter())
            .filter_map(|held| held.role.map(Role::name))
            .collect();
        if role.is_none() && !roles.is_empty() {
            let flags: Vec<String> = roles.iter().map(|role| format!("--role {role}")).collect();
            return Err(hinted(
                "handoff::show::none",
                format!(
                    "no current {} record for {subject} has no role; the roles {} hold one",
                    kind.name(),
                    roles.iter().copied().collect::<Vec<_>>().join(", ")
                ),
                &[
                    ("subject", json!(subject)),
                    ("kind", json!(kind.name())),
                    ("roles", json!(roles)),
                ],
                format!(
                    "run `board handoff show --subject {subject}{kind_flag}` again with {}",
                    flags.join(" or ")
                ),
            ));
        }
        let role_flag = role.map_or_else(String::new, |role| format!(" --role {}", role.name()));
        return Err(hinted(
            "handoff::show::none",
            format!(
                "no current {} record has the subject {subject}{}",
                kind.name(),
                role.map_or_else(String::new, |role| format!(" and the role {}", role.name()))
            ),
            &[("subject", json!(subject)), ("kind", json!(kind.name()))],
            format!(
                "run `board handoff list --subject {subject}{kind_flag}{role_flag} --all` to see every \
                 record"
            ),
        ));
    };
    let also: Vec<String> = found[1..].iter().map(|held| held.path.clone()).collect();
    // One current record in each board is the normal state; two in the
    // board that holds the newest are not.
    let twins: Vec<&str> = (found[1..].iter())
        .filter(|held| held.board == newest.board)
        .map(|held| held.path.as_str())
        .collect();
    if !twins.is_empty() {
        warn(
            host,
            "handoff::show::several_current",
            format!(
                "{} other {} records for {subject} are current too in the board that holds \
                 the newest; show prints the newest, {}",
                twins.len(),
                kind.name(),
                newest.path
            ),
            &[("also_current", json!(twins))],
        );
    }
    let (text, _) = read(host, &newest.path)?;
    let parts = split(&text, &newest.path)?;
    let by = (parts.fields.as_ref())
        .and_then(|fields| fields.get("by"))
        .and_then(|by| serde_json::from_value(by.clone()).ok());
    let output = ShowOutput {
        path: newest.path.clone(),
        title: newest.title.clone(),
        kind: kind.name().to_owned(),
        subject: newest.subject.clone(),
        role: newest.role.map(|role| role.name().to_owned()),
        by,
        written: newest.written.clone(),
        body: parts.body.to_owned(),
        also_current: also,
    };
    Ok(serde_json::to_value(output).expect("the output is plain strings"))
}

pub(crate) fn list(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input {
        subject,
        kind,
        role,
        all,
    } = PluginError::read_input("handoff", "list", input)?;
    let all = all.unwrap_or(false);
    let subject = subject.as_deref().map(subject_of);
    let mut found: Vec<Held> = (held(host)?.records.into_iter())
        .filter(|held| all || held.current())
        .filter(|held| {
            subject
                .as_ref()
                .is_none_or(|subject| &held.group == subject)
        })
        .filter(|held| kind.is_none() || held.kind == kind)
        .filter(|held| role.is_none() || held.role == role)
        .collect();
    newest_first(&mut found);
    found.sort_by(|a, b| (&a.subject, a.kind, a.role).cmp(&(&b.subject, b.kind, b.role)));
    let records = (found.into_iter())
        .map(|held| Row {
            kind: held.kind.map(|kind| kind.name().to_owned()),
            role: held.role.map(|role| role.name().to_owned()),
            status: held.status.map(|status| status.name().to_owned()),
            path: held.path,
            subject: held.subject,
            title: held.title,
            written: held.written,
            superseded_by: held.superseded_by,
        })
        .collect();
    Ok(serde_json::to_value(Output { records }).expect("the output is plain strings"))
}

/// `found` newest first by `written`, then by path; the sort is stable, so
/// a later sort by subject keeps this order within each.
fn newest_first(found: &mut [Held]) {
    found.sort_by(|a, b| (order(&b.written), &b.path).cmp(&(order(&a.written), &a.path)));
}
