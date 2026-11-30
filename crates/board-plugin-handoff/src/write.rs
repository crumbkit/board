//! `write`: one record beside its subject, as the current one, with the
//! record it replaces marked superseded in the same put.

use board_ops::{Host, PluginError};

use board_plugin::shape::{Actor, BoardPath, Person, Prose, SessionId, Slug};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use board_model::Code;
use board_ops::PutError;

use crate::doc::{
    Front, GIVEN, Held, actor, carried, folder, free_path, held, named, now, order, read, split,
    superseded, unknown_actor,
};
use crate::records::{Kind, Role, Status};
use crate::{hinted, refused, warn, warn_hinted};

/// The most bytes a handoff holds before the write warns, as the lead
/// handoff budget sets it.
pub(crate) const HANDOFF_BYTES: usize = 8_000;

/// The rule that sets [`HANDOFF_BYTES`].
const BUDGET_RULE: &str = "/rules/handoff/lead-handoff-budget";

/// The shortest command that writes a record.
const SMALLEST: &str = "board handoff write --kind handoff --subject /projects/<project> \
                        --title '<title>' --body '<what the next session needs>'";

/// The record to write.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "WriteInput")]
pub(crate) struct Input {
    /// What the record is: handoff, research, retro or role-state.
    kind: Option<Kind>,
    /// The project, change or task it concerns, such as /projects/lead.
    #[schemars(with = "Option<BoardPath>")]
    subject: Option<String>,
    /// The role whose handoff or state it holds; role-state needs one.
    role: Option<Role>,
    /// What the record is about.
    #[schemars(with = "Option<Prose>", length(min = 1))]
    title: Option<String>,
    /// The Markdown body. Frontmatter at its top gives title, kind, subject
    /// and role where no flag does; any other field there moves into the
    /// body, as written, with the warning `handoff::frontmatter::carried`.
    #[schemars(with = "Option<Prose>")]
    body: Option<String>,
    /// A record this one replaces, such as an earlier research report,
    /// which is marked superseded too.
    #[schemars(with = "Option<BoardPath>")]
    supersedes: Option<String>,
    /// The session that writes it, by its local_ id; `BOARD_SESSION` or
    /// Claude Code's session when left out.
    #[schemars(with = "Option<SessionId>")]
    session: Option<String>,
    /// The program that writes it, such as claude-code.
    #[schemars(with = "Option<Slug>")]
    program: Option<String>,
    /// The person who writes it, such as ana.
    #[schemars(with = "Option<Person>")]
    person: Option<String>,
    /// The name the agent that writes it was given.
    #[schemars(with = "Option<Prose>")]
    agent: Option<String>,
}

/// The record written, the records it superseded, the commit, and each
/// warning.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "WriteOutput")]
pub(crate) struct Output {
    /// The new record's logical path.
    path: String,
    /// Each record this write marked superseded.
    superseded: Vec<String>,
    /// The commit that holds the write, or null when the board does not
    /// commit each put.
    commit: Option<String>,
    /// What the write filled or dropped, or why the record may need a look.
    warnings: Vec<String>,
}

/// What the write gives the record: the flags, filled from the body's
/// frontmatter where they are left out.
struct Named {
    kind: Kind,
    subject: String,
    role: Option<Role>,
    title: String,
}

pub(crate) fn write(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let given: Input = PluginError::read_input("handoff", "write", input)?;
    let mut warnings = Vec::new();
    let body = given.body.clone().unwrap_or_default();
    let parts = split(&body, "the body")?;
    let mut found = parts.fields.clone().unwrap_or_default();
    // A record's own `$type` is the one Board fills.
    found.remove("$type");
    let Named {
        kind,
        subject,
        role,
        title,
    } = named_fields(&given, &found)?;
    let dropped: Vec<&str> = (found.keys().map(String::as_str))
        .filter(|key| !GIVEN.contains(key))
        .collect();
    if !dropped.is_empty() {
        warnings.push(warn(
            host,
            "handoff::frontmatter::carried",
            format!(
                "the body's frontmatter held {}, which the type has no field for, so the write \
                 moves them into the body, as written, under the frontmatter",
                dropped.join(", ")
            ),
            &[("fields", json!(dropped))],
        ));
    }
    let body = carried(&parts, &dropped) + parts.body;
    let by = writer(host, &given, &mut warnings);
    let written = now(host);
    let base = folder(&subject, kind, role);
    let front = Front {
        title,
        kind,
        subject: subject.clone(),
        role,
        by,
        written,
        status: Status::Current,
        superseded_by: None,
    };
    let text = front.text(&body);
    if kind == Kind::Handoff && text.len() > HANDOFF_BYTES {
        warnings.push(warn(
            host,
            "handoff::write::over_budget",
            format!(
                "the handoff holds {} bytes, more than the {HANDOFF_BYTES} that {BUDGET_RULE} \
                 allows; rewrite it as current state",
                text.len()
            ),
            &[("bytes", json!(text.len())), ("rule", json!(BUDGET_RULE))],
        ));
    }
    // A record this write replaces can change before the put commits, as
    // when another session writes for the same subject at once; the put is
    // then refused as stale and the write reads the board again.
    let mut tries = 0;
    let mut path;
    let (olds, report) = loop {
        // A record written with the same title in the same second holds
        // the plain name, so this one takes the next free suffix.
        path = free_path(&base, &front.written, &front.title, &|taken| {
            read(host, taken).is_ok()
        });
        let olds = replaced(host, &front, &path, given.supersedes.as_deref())?;
        let mut lines = vec![json!({"path": path, "expect": "none", "text": text})];
        for old in &olds {
            let (held_text, blob) = read(host, &old.path)?;
            let marked = superseded(&held_text, &path, &old.path)?;
            lines.push(json!({"path": old.path, "expect": blob, "text": marked}));
        }
        tries += 1;
        match host.put(&lines) {
            Ok(report) => break (olds, report),
            Err(error) if error.code() == Code::PutStale && tries < TRIES => {}
            Err(error) => return Err(raced(&error, "write")),
        }
    };
    let mut marked: Vec<String> = olds.into_iter().map(|held| held.path).collect();
    let mut commit = report.commit.map(|commit| commit.to_string());
    if kind.supersedes_by_itself() {
        let settled = settle(host, &front, &path, "write")?;
        if let Some(winner) = &settled.winner {
            warnings.push(outrun(host, &front, winner));
        }
        warnings.extend(settled.warning);
        marked.extend(settled.superseded);
        commit = settled.commit.or(commit);
    }
    let output = Output {
        path,
        superseded: marked,
        commit,
        warnings,
    };
    Ok(serde_json::to_value(output).expect("the output is plain strings"))
}

/// The warning a write gives when `winner`, another write's record, was
/// the newest of its group when it settled, so its own record is
/// superseded.
fn outrun(host: &dyn Host, front: &Front, winner: &str) -> String {
    let role = (front.role).map_or_else(String::new, |role| format!(" --role {}", role.name()));
    warn_hinted(
        host,
        "handoff::write::not_current",
        format!(
            "another write for {} wrote {winner} at the same time, which was the newest when \
             this write settled, so this record is marked superseded by it",
            front.subject
        ),
        &[("newest", json!(winner))],
        format!(
            "run `board handoff show --subject {}{role}` to read the record that is current now",
            front.subject
        ),
    )
}

/// How many puts a write and [`settle`] each try before the write is
/// refused as `handoff::write::raced`. Each refused put means another
/// writer committed, so a few writes at once settle well within this.
const TRIES: usize = 10;

/// What [`settle`] found and did.
#[derive(Default)]
pub(crate) struct Settled {
    /// The record that stays current, when it is another writer's.
    pub(crate) winner: Option<String>,
    /// The other writers' records it marked superseded.
    pub(crate) superseded: Vec<String>,
    /// The commit that marked them.
    pub(crate) commit: Option<String>,
    /// The warning given when every put it tried was refused as stale.
    pub(crate) warning: Option<String>,
}

/// Leaves one current record with `front`'s kind, subject and role, after
/// the write of `path`. A write finds the current record in the index
/// before its put, so two first writes at once each find none and both
/// stay current. After its put, each writer reads the board again and
/// marks every current record of the group but the newest, by `written`
/// and then by path, superseded by it, expecting each of them and the
/// newest unchanged. A writer whose put is refused because another writer
/// changed one of them reads again, and the writer that commits last reads
/// every record, so the group ends with one current record. `adopt` runs
/// it after each file it types, as `capability` names.
pub(crate) fn settle(
    host: &dyn Host,
    front: &Front,
    path: &str,
    capability: &str,
) -> Result<Settled, PluginError> {
    let mut settled = Settled::default();
    let role = front.role;
    for _ in 0..TRIES {
        // A record in a mounted board is that board's own, so settling
        // reads and writes only the board that holds `path`.
        let holdings = held(host)?;
        let key = front.key(&holdings.board_of(path));
        let mut current: Vec<Held> = (holdings.records.into_iter())
            .filter(|held| held.current_in(&key))
            .collect();
        current.sort_by(|a, b| (order(&a.written), &a.path).cmp(&(order(&b.written), &b.path)));
        let Some(newest) = current.pop() else {
            return Ok(settled);
        };
        if newest.path != path {
            settled.winner = Some(newest.path.clone());
        }
        if current.is_empty() {
            return Ok(settled);
        }
        // The newest is put back as it is, expecting its blob, so a put
        // whose view missed another writer superseding it is refused.
        let (text, blob) = read(host, &newest.path)?;
        let mut lines = vec![json!({"path": newest.path, "expect": blob, "text": text})];
        for old in &current {
            let (text, blob) = read(host, &old.path)?;
            lines.push(json!({
                "path": old.path,
                "expect": blob,
                "text": superseded(&text, &newest.path, &old.path)?,
            }));
        }
        match host.put(&lines) {
            Ok(report) => {
                settled.superseded.extend(
                    (current.into_iter())
                        .map(|held| held.path)
                        .filter(|marked| marked != path),
                );
                settled.commit = report.commit.map(|commit| commit.to_string());
                return Ok(settled);
            }
            Err(error) if error.code() == Code::PutStale => {}
            Err(error) => return Err(raced(&error, capability)),
        }
    }
    let role = role.map_or_else(String::new, |role| format!(" --role {}", role.name()));
    settled.warning = Some(warn_hinted(
        host,
        "handoff::settle::unsettled",
        format!(
            "other writes changed the current records for {} each of the {TRIES} times this \
             {capability} tried to leave one, so more than one may still be current",
            front.subject
        ),
        &[("subject", json!(front.subject))],
        format!(
            "run `board handoff list --subject {}{role}`; the next write for it supersedes \
             every current one",
            front.subject
        ),
    ));
    Ok(settled)
}

/// The refusal of a put that `capability`, `write` or `adopt`, made:
/// `handoff::<capability>::raced` when a record it expected changed under
/// it, as when another session wrote for the same subject at once, and
/// Board's refusal otherwise.
pub(crate) fn raced(error: &PutError, capability: &str) -> PluginError {
    if error.code() != Code::PutStale {
        return refused("put --batch", &error.refusal());
    }
    let (code, next) = if capability == "adopt" {
        (
            "handoff::adopt::raced",
            "it skips the files already typed and reads the records again",
        )
    } else {
        (
            "handoff::write::raced",
            "it then supersedes the record the other write left current",
        )
    };
    hinted(
        code,
        format!(
            "other writes changed the records this {capability} meant to write or replace \
             before it committed, so this put wrote nothing"
        ),
        &[],
        format!("run the same `board handoff {capability}` again; {next}"),
    )
}

/// The kind, subject, role and title, from the flags or else the body's
/// frontmatter, or the refusal of a write that lacks one it needs.
fn named_fields(given: &Input, found: &Map<String, Value>) -> Result<Named, PluginError> {
    let text_of = |key: &str| found.get(key).and_then(Value::as_str).map(str::to_owned);
    let kind = (given.kind)
        .or_else(|| text_of("kind").and_then(|kind: String| named(&kind, &Kind::ALL, Kind::name)));
    let subject = (given.subject.clone()).or_else(|| text_of("subject"));
    let title = (given.title.clone())
        .filter(|title| !title.trim().is_empty())
        .or_else(|| text_of("title"));
    let role = (given.role)
        .or_else(|| text_of("role").and_then(|role: String| named(&role, &Role::ALL, Role::name)));
    let missing: Vec<&str> = [
        ("kind", kind.is_none()),
        ("subject", subject.is_none()),
        ("title", title.is_none()),
    ]
    .into_iter()
    .filter_map(|(name, absent)| absent.then_some(name))
    .collect();
    let (Some(kind), Some(subject), Some(title)) = (kind, subject, title) else {
        return Err(hinted(
            "handoff::write::incomplete",
            format!(
                "a record needs a kind, a subject and a title, and this write gives no {}",
                missing.join(", no ")
            ),
            &[("missing", json!(missing))],
            format!("the smallest write is `{SMALLEST}`"),
        ));
    };
    if !subject.starts_with('/') {
        return Err(hinted(
            "handoff::write::subject_relative",
            format!("the subject {subject} is not an absolute logical path"),
            &[("subject", json!(subject))],
            "give the subject from the board's root, such as /projects/lead".to_owned(),
        ));
    }
    if kind == Kind::RoleState && role.is_none() {
        return Err(hinted(
            "handoff::write::no_role",
            "a role-state record holds one role's state, and this write names no role".to_owned(),
            &[],
            "add --role lead, orchestrator, asker, assistant or worker".to_owned(),
        ));
    }
    Ok(Named {
        kind,
        subject,
        role,
        title,
    })
}

/// Who writes the record, or an unknown agent with a warning when nothing
/// names the writer.
fn writer(host: &dyn Host, given: &Input, warnings: &mut Vec<String>) -> Actor {
    let named = actor(
        host,
        given.session.clone(),
        given.program.clone(),
        given.person.clone(),
        given.agent.clone(),
    );
    named.unwrap_or_else(|| {
        warnings.push(warn(
            host,
            "handoff::write::no_author",
            "no session, program, person or agent names the writer, so `by` records an \
             unknown agent; set BOARD_SESSION or pass --session"
                .to_owned(),
            &[],
        ));
        unknown_actor()
    })
}

/// The records the write of `path` marks superseded: for a handoff or role
/// state, the current one with the same kind, subject and role in the board
/// that holds `path`, and the record `--supersedes` names, which must be
/// current.
fn replaced(
    host: &dyn Host,
    front: &Front,
    path: &str,
    supersedes: Option<&str>,
) -> Result<Vec<Held>, PluginError> {
    let holdings = held(host)?;
    let key = front.key(&holdings.board_of(path));
    let all = holdings.records;
    let mut replaced: Vec<Held> = Vec::new();
    if front.kind.supersedes_by_itself() {
        replaced.extend((all.iter()).filter(|held| held.current_in(&key)).cloned());
    }
    let Some(named) = supersedes else {
        return Ok(replaced);
    };
    let Some(held) = all.iter().find(|held| held.path == named) else {
        return Err(hinted(
            "handoff::supersedes::not_a_record",
            format!("{named} is not a handoff/doc/v1 record, so this write cannot supersede it"),
            &[("supersedes", json!(named))],
            "adopt it first with `board handoff adopt --path <file>`, or leave out --supersedes"
                .to_owned(),
        ));
    };
    if !held.current() {
        return Err(hinted(
            "handoff::supersedes::not_current",
            format!(
                "{named} is already superseded by {}",
                held.superseded_by.as_deref().unwrap_or("another record")
            ),
            &[("supersedes", json!(named))],
            "name the current record, which `board handoff list --all` shows".to_owned(),
        ));
    }
    if !replaced.iter().any(|replaced| replaced.path == named) {
        replaced.push(held.clone());
    }
    Ok(replaced)
}
