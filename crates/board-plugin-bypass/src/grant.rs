//! `grant`: writes one `bypass/grant/v1` for one gate code and one scope.
//! It refuses before writing anything when the confirmation does not
//! repeat the code and scope exactly, the reason is shorter than
//! [`REASON_WORDS`] words, the code is no gate, `change` is not the change
//! the scope names, a leak grant's `finding` is not the scope's pin, or
//! `BOARD_SESSION` is not the host's session. A grant counts only once the
//! board's git history holds it, so on a board that does not commit each
//! put it says to commit it. An owner, signing or
//! leak grant first files the owner's question, then writes the grant
//! naming it, then asks for the owner's signature through a pending effect.
//! Only that signature admits it; the question tells the owner in /ask.

use std::time::Duration;

use board_model::Unbypassable;
use board_model::{Code, LogicalPath, utc_seconds};
use board_ops::{Host, PluginError, Shown};
use board_plugin::Target;
use board_plugin::shape::{Actor, CodeName, Summary, Tag, whole};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::records::{Class, GrantRecord};
use crate::state::scope_change;
use crate::{FOLDER, GRANT, refusal, refused};

/// The fewest words a reason holds.
pub(crate) const REASON_WORDS: usize = 20;

/// How long a grant counts when `for` is left out, in minutes.
const DEFAULT_MINUTES: u16 = 60;

/// The longest a grant counts, in minutes: 24 hours.
pub(crate) const MOST_MINUTES: u16 = 1440;

/// The variables that name the granting session: the one a caller sets,
/// and the one the host sets.
pub(crate) const SESSION_VARIABLES: [&str; 2] = ["BOARD_SESSION", "CLAUDE_CODE_HOST_SESSION_ID"];

/// The project a grant's question is filed under when none is given.
const PROJECT: &str = "bypass";

/// The option of a grant's question that says the owner will sign.
const SIGNED: &str = "signed";

/// The option of a grant's question that says the owner will refuse.
const REFUSED: &str = "refused";

/// The bypass to grant.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "GrantInput")]
pub(crate) struct Input {
    /// The code the gate refused with, as it printed it, such as
    /// `changes::wip::full`.
    #[schemars(with = "CodeName")]
    gate: String,
    /// The `bypass_scope` the gate printed, such as /changes/x#head.
    #[schemars(regex(pattern = r"^/\S*$"))]
    scope: String,
    /// Why, in at least 20 words: what refused, why fixing it or waiting is
    /// worse, and what puts it right.
    reason: String,
    /// `I bypass <gate> for <scope>`, exactly.
    confirm: String,
    /// How many minutes the grant counts, from 1 to 1440 (24 hours); left
    /// out, 60.
    #[serde(rename = "for", default, deserialize_with = "optional_whole")]
    #[schemars(rename = "for", range(min = 1, max = 1440))]
    minutes: Option<u16>,
    /// The change the bypass serves, such as /changes/x; left out, the
    /// change the scope names, which it must equal when given.
    #[schemars(regex(pattern = "^/"), extend("format" = "board-path"))]
    change: Option<String>,
    /// For a leak gate, the gitleaks fingerprint or boundary finding id it
    /// lets through, never the matched text; left out, the pin at the end
    /// of the scope, which it must equal when given.
    #[schemars(with = "Option<Summary>")]
    finding: Option<String>,
    /// The project the owner's question is filed under; left out, bypass.
    #[schemars(regex(pattern = r"^[a-z0-9][a-z0-9._-]*$"))]
    project: Option<String>,
}

/// The grant written: its path, class and window, whether it already
/// admits the gate, and for an owner, signing or leak grant the pending
/// effect and question that wait for the owner.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "GrantOutput")]
pub(crate) struct Output {
    path: String,
    class: Class,
    until: String,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    effect: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    question: Option<String>,
    next: String,
}

fn optional_whole<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u16>, D::Error> {
    whole(deserializer).map(Some)
}

pub(crate) fn grant(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let input: Input = PluginError::read_input(crate::PLUGIN, "grant", input)?;
    checked(&input)?;
    let class: Class = board_model::bypass_class(&input.gate, &input.scope)
        .expect("checked refuses a code that is no gate")
        .into();
    let change = given(
        ("change", "bypass::grant::change_differs"),
        input.change.as_deref(),
        scope_change(&input.scope),
        &input.scope,
    )?;
    let finding = if class == Class::Leak {
        let pin = board_model::bypass_pin(&input.gate, &input.scope);
        let field = ("finding", "bypass::grant::finding_differs");
        given(field, input.finding.as_deref(), pin, &input.scope)?
    } else {
        input.finding.clone()
    };
    let (by, claimed) = session(host)?;
    let now = host.settings().now;
    let minutes = input.minutes.unwrap_or(DEFAULT_MINUTES);
    let until = now + Duration::from_secs(u64::from(minutes) * 60);
    let mut record = GrantRecord {
        tag: Tag::default(),
        gate: input.gate.clone(),
        scope: input.scope.clone(),
        class,
        reason: input.reason.clone(),
        by,
        claimed,
        at: utc_seconds(now),
        until: utc_seconds(until),
        change,
        question: None,
        finding,
    };
    if class.signed() {
        record.question = Some(ask(host, &input, &record)?);
    }
    let line = json!({"new": FOLDER, "record": record});
    let put = (host.put(&[line])).map_err(|error| refused("put", &error.refusal()))?;
    let path = (put.writes.first())
        .map(|written| written.display.to_string())
        .expect("a put of one line writes one path");
    let (state, effect) = match (class.signed(), put.commit.is_some()) {
        (true, _) => ("pending", Some(pending(host, &path, &record)?)),
        (false, true) => ("active", None),
        (false, false) => ("uncommitted", None),
    };
    let commit = if put.commit.is_some() {
        ""
    } else {
        "commit the grant first, since this board does not commit each put and a grant counts \
         only once the board's git history holds it; "
    };
    let next = match &effect {
        None => format!("{commit}run the refused command again before `until`"),
        Some(effect) => format!(
            "{commit}the owner signs with `board answer {effect} approve`, which asks for Touch \
             ID; the question {} asks him in /ask; then run the refused command again",
            record.question.as_deref().unwrap_or_default()
        ),
    };
    let output = Output {
        path,
        class,
        until: record.until.clone(),
        state,
        effect,
        question: record.question.clone(),
        next,
    };
    Ok(serde_json::to_value(output).expect("the output serializes"))
}

/// Refuses an input whose confirmation, reason or gate is wrong.
fn checked(input: &Input) -> Result<(), PluginError> {
    let expected = format!("I bypass {} for {}", input.gate, input.scope);
    if input.confirm != expected {
        let mut unconfirmed = refusal(
            "bypass::grant::unconfirmed",
            format!(
                "--confirm is {:?}, not {expected:?}; it repeats the code and scope exactly",
                input.confirm
            ),
            &[("confirm", &input.confirm)],
        );
        unconfirmed.hint = Some(format!("pass --confirm '{expected}'"));
        return Err(unconfirmed);
    }
    let words = input.reason.split_whitespace().count();
    if words < REASON_WORDS {
        let mut short = refusal(
            "bypass::grant::reason_short",
            format!("the reason has {words} words; a bypass needs at least {REASON_WORDS}"),
            &[],
        );
        short.hint = Some(
            "say what refused, why fixing it or waiting is worse, and what puts it right"
                .to_owned(),
        );
        return Err(short);
    }
    if let Err(why) = board_model::bypass_classify(&input.gate, &input.scope) {
        let mut gate = refusal(
            "bypass::grant::not_a_gate",
            match why {
                Unbypassable::NoCheck => format!(
                    "{} names no check; an unmet flow check or the merge gate is bypassed for \
                     /changes/<name>#<check id>",
                    input.scope
                ),
                Unbypassable::NoPin => format!(
                    "{} names no plan revision or head; {} judged one, so its scope ends \
                     @<plan revision or head>, as the gate printed it",
                    input.scope, input.gate
                ),
                Unbypassable::NotAGate => format!(
                    "{} is no gate: Board gives it when it cannot act, so fix the cause instead",
                    input.gate
                ),
            },
            &[("gate", &input.gate), ("scope", &input.scope)],
        );
        gate.hint = Some(
            "pass the code and the bypass_scope the gate printed; docs/plugins/built-in/bypass/README.md \
             lists every gate"
                .to_owned(),
        );
        return Err(gate);
    }
    Ok(())
}

/// `given` when it equals `named`, `named` when `given` is left out, or
/// the refusal `code` when the two differ.
fn given(
    (field, code): (&str, &str),
    given: Option<&str>,
    named: Option<&str>,
    scope: &str,
) -> Result<Option<String>, PluginError> {
    match (given, named) {
        (Some(given), Some(named)) if given != named => {
            let mut differs = refusal(
                code,
                format!("--{field} is {given}, and the scope {scope} names {named}"),
                &[(field, given), ("scope", scope)],
            );
            differs.hint = Some(format!("leave --{field} out, or pass --{field} {named}"));
            Err(differs)
        }
        (given, named) => Ok(given.or(named).map(str::to_owned)),
    }
}

/// The session that grants, as an actor, and whether only the caller's
/// `BOARD_SESSION` named it. The host's `CLAUDE_CODE_HOST_SESSION_ID`
/// names it when set, and `BOARD_SESSION` must then equal it.
fn session(host: &dyn Host) -> Result<(Option<Actor>, bool), PluginError> {
    let environment = &host.settings().environment;
    let named = |name: &str| {
        (environment.get(name).and_then(|value| value.to_str()))
            .filter(|id| board_plugin::shape::session_id(id))
    };
    let actor = |id: &str| Actor::of(Some(id.to_owned()), None, None, None);
    match (named(SESSION_VARIABLES[0]), named(SESSION_VARIABLES[1])) {
        (Some(claimed), Some(host)) if claimed != host => {
            let mut differs = refusal(
                "bypass::grant::session_differs",
                format!(
                    "{} is {claimed}, and the host names this session {host}; a grant names \
                     the session that wrote it",
                    SESSION_VARIABLES[0]
                ),
                &[("session", claimed), ("host", host)],
            );
            differs.hint = Some(format!(
                "unset {} or set it to {host}",
                SESSION_VARIABLES[0]
            ));
            Err(differs)
        }
        (_, Some(host)) => Ok((actor(host), false)),
        (Some(claimed), None) => Ok((actor(claimed), true)),
        (None, None) => Ok((None, false)),
    }
}

/// Files the owner's question about `record` through `plans.ask`: its path.
/// The question names who asks, so a grant whose environment names no
/// session is refused before anything is written. The question names the
/// grant's gate, scope and until; an answer to it admits nothing.
fn ask(host: &dyn Host, input: &Input, record: &GrantRecord) -> Result<String, PluginError> {
    let Some(by) = (record.by.as_ref()).filter(|by| by.session.is_some() || by.person.is_some())
    else {
        let mut unnamed = refusal(
            "bypass::grant::no_asker",
            format!(
                "a {} grant asks the owner, and the question names who asks; the environment \
                 names no session",
                record.class.as_str()
            ),
            &[],
        );
        unnamed.hint = Some(format!(
            "set {} to your session's id, such as local_0a1b",
            SESSION_VARIABLES[0]
        ));
        return Err(unnamed);
    };
    let text = format!(
        "May the {} gate {} be bypassed for {} until {}? Only your Touch ID signature of the \
         grant's pending effect admits it; an answer here admits nothing. The reason given: {}",
        record.class.as_str(),
        record.gate,
        record.scope,
        record.until,
        record.reason
    );
    let mut question = json!({
        "question": text,
        "options": [
            {"id": SIGNED, "text": "Yes: I sign the pending effect with `board answer <effect> \
                approve`, which asks for Touch ID."},
            {"id": REFUSED, "text": "No: I refuse the pending effect with `board answer \
                <effect> refuse`."},
        ],
        "recommendation": SIGNED,
        "by": by,
    });
    if let Some(change) = &record.change {
        question["blocks"] = json!(change);
    }
    let project = input.project.as_deref().unwrap_or(PROJECT);
    let target: Target = "plans.ask".parse().expect("plans.ask is a target");
    let asked = (host.call(&target, &json!({"project": project, "question": question})))
        .map_err(|refusal| refused("call plans.ask", &refusal))?;
    Ok((asked.output.get("path").and_then(Value::as_str))
        .expect("plans.ask names the question it filed or merged into")
        .to_owned())
}

/// The id of the pending effect that asks the owner to sign the grant at
/// `path`, which Board writes in the personal board.
pub(crate) fn pending(
    host: &dyn Host,
    path: &str,
    record: &GrantRecord,
) -> Result<String, PluginError> {
    let at: LogicalPath = path.parse().expect("a written path is a logical path");
    let shown = Shown::Record(serde_json::to_vec(record).expect("a grant serializes"));
    let effect = match host.decide(GRANT, &at, Some(&shown)) {
        Ok(report) => report.effect,
        Err(refusal)
            if [Code::SettingsAsked.as_str(), Code::SettingsRefused.as_str()]
                .contains(&refusal.code.as_str()) =>
        {
            (refusal.fields.get("effect").and_then(Value::as_str)).map(str::to_owned)
        }
        Err(refusal) => return Err(refused("decide", &refusal)),
    };
    effect.filter(|effect| !effect.is_empty()).ok_or_else(|| {
        refusal(
            "bypass::grant::no_effect",
            format!(
                "Board named no pending effect for the grant at {path}, so the owner has \
                 nothing to sign; run the command as a plugin call, `board call bypass.<capability>`"
            ),
            &[("grant", path)],
        )
    })
}
