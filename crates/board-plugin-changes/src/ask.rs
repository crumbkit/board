//! The `ask` capability: one question that asks the owner to approve a
//! change's plan, its data understanding checks and its mockups at once,
//! filed through `plans.ask` and attached to the change. Its approving
//! option names the plan's current revision in `approves`, and each data
//! understanding check and each mockup version record Board holds in
//! `refs`, so one answer passes owner-approval, data-signed and mockups.

use board_ops::{Host, PluginError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::board::call;
use crate::change::{attached, read, referenced};
use crate::gates::design::versioned;
use crate::gates::revision::APPROVE;
use crate::gates::{UNDERSTANDING_TYPE, mockups, sections};
use crate::phases::{attach, plan_text};
use crate::{PLUGIN, refusal, to_value};

/// The record type of one version of a mockup artifact.
const VERSION_TYPE: &str = "artifacts/version/v1";

/// The change to ask about, the project its question is filed under, and
/// who asks.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AskInput")]
pub(crate) struct Input {
    #[schemars(
        regex(pattern = "^/"),
        extend("format" = "board-path"),
        description = "The change's logical path, such as /changes/suite-timeout."
    )]
    path: String,
    #[schemars(
        regex(pattern = r"^[a-z0-9][a-z0-9._-]*$"),
        description = "The project the question is filed under, such as board: \
                       /projects/<project>/questions/."
    )]
    project: String,
    #[schemars(
        description = "Who asks, as a plans/question/v1 `by`: the asking session's \
                              `session`, or the `person` who asks without one."
    )]
    by: Map<String, Value>,
}

/// The question attached to the change: its path, what `plans.ask` did
/// with it (`filed`, `merged` into the same open question, or `answered`
/// earlier), and the approving option's text.
#[derive(Debug, Serialize, JsonSchema)]
#[schemars(rename = "AskOutput")]
pub(crate) struct Output {
    path: String,
    question: String,
    outcome: String,
    approve: String,
}

/// The approving and the revising option of the question about the change
/// at `path`: the first approves its current `plan` and concerns `refs`, and
/// its text names the change, the plan, each understanding check in
/// `records` and each mockup in `named` with its version; the second
/// approves and concerns nothing.
pub(crate) fn options(
    path: &str,
    plan: &str,
    records: &[String],
    named: &[String],
    refs: &[String],
) -> (Value, Value) {
    let data = if records.is_empty() {
        String::new()
    } else {
        format!(
            ", with the data its understanding checks record: {}",
            records.join(", ")
        )
    };
    let shown = if named.is_empty() {
        String::new()
    } else {
        format!(", and the mockups {}", named.join(", "))
    };
    let approve = format!("Approve {path} as planned in {plan}{data}{shown}.");
    let approve = json!({"id": APPROVE, "text": approve, "approves": plan, "refs": refs});
    let revise = json!({"id": "revise", "text": "Revise the plan, then ask again."});
    (approve, revise)
}

/// The path of the version record of `mockup` that `version` names, as
/// `artifacts/version/v1` keeps it: `/artifacts/<id>/versions/<version>`,
/// where `<id>` is the artifact path's id or a URL's last path segment. A
/// mockup named by its version path is that path.
pub(crate) fn version_record(mockup: &str, version: Option<&str>) -> Option<String> {
    if let Some((artifact, _)) = mockup.split_once("/versions/") {
        return artifact
            .starts_with("/artifacts/")
            .then(|| mockup.to_owned());
    }
    let version = version?;
    let path = (mockup.strip_prefix("https://"))
        .or_else(|| mockup.strip_prefix("http://"))
        .map_or(mockup, |rest| {
            rest.split(['?', '#']).next().unwrap_or_default()
        });
    let path = path.trim_end_matches('/');
    let id = path.rsplit('/').next()?;
    let plain = |each: char| each.is_ascii_alphanumeric() || "-_.".contains(each);
    (!id.is_empty() && id.chars().all(plain) && path.contains('/'))
        .then(|| format!("/artifacts/{id}/versions/{version}"))
}

pub(crate) fn ask(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input { path, project, by } = PluginError::read_input(PLUGIN, "ask", input)?;
    let path = path.trim_end_matches('/').to_owned();
    let (change, _) = read(host, &path)?;
    let cited = attached(host, &path)?;
    let found = referenced(host, &cited)?;
    let records: Vec<String> = (found.of_type(UNDERSTANDING_TYPE))
        .filter(|(_, body)| {
            body.get("change").and_then(Value::as_str) == Some(path.as_str())
                && body.get("subject").and_then(Value::as_str) == Some("data")
        })
        .map(|(record, _)| record.to_owned())
        .collect();
    let plan = sections(plan_text(host, &change)?.as_deref().unwrap_or_default());
    let versions = versioned(&plan);
    let listed = mockups(&plan);
    let candidates: Vec<String> = (listed.iter())
        .filter_map(|mockup| {
            let version = versions.iter().find(|(each, _)| each == mockup);
            version_record(mockup, version.map(|(_, version)| version.as_str()))
        })
        .collect();
    // `plans.ask` refuses a `refs` entry Board does not hold, so the option
    // concerns only the version records the board holds.
    let held = referenced(host, &candidates)?;
    let mut refs = records.clone();
    refs.extend(held.of_type(VERSION_TYPE).map(|(path, _)| path.to_owned()));
    let named: Vec<String> = (listed.into_iter())
        .map(
            |mockup| match versions.iter().find(|(each, _)| *each == mockup) {
                Some((_, version)) if !mockup.contains("/versions/") => {
                    format!("{mockup} version {version}")
                }
                _ => mockup,
            },
        )
        .collect();
    let Some(current) = change.plan.as_deref() else {
        return Err(refusal(
            "changes::ask::no_plan",
            format!("{path} names no plan to approve; write one with `board changes plan`"),
            [("path", json!(path))],
        ));
    };
    let (approve, revise) = options(&path, current, &records, &named, &refs);
    // `plans.ask` matches an earlier question by its words, so naming the
    // plan asks again once the plan is revised.
    let text = format!(
        "Do you approve the plan {current} of {path} ({})?",
        change.title
    );
    let question = json!({
        "question": text,
        "options": [approve, revise],
        "recommendation": "approve",
        "blocks": path,
        "mount": change.mount,
        "by": by,
    });
    let asked = call(
        host,
        "plans.ask",
        &json!({"project": project, "question": question}),
    )?;
    let field = |key: &str| {
        asked
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let filed = field("path");
    attach(host, &json!({"path": path, "ref": filed}))?;
    Ok(to_value(Output {
        path: filed,
        question: text,
        outcome: field("outcome"),
        approve: approve["text"].as_str().unwrap_or_default().to_owned(),
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{options, version_record};

    /// The approving option approves the current revision and concerns the
    /// records it is given, in typed fields; the revising option approves
    /// and concerns nothing.
    #[test]
    fn the_approving_option_approves_the_revision_and_concerns_its_refs_and_revising_names_none() {
        let records = ["/changes/t/understanding/data".to_owned()];
        let named = ["https://claude.ai/artifact/m1 version v2".to_owned()];
        let refs = [records[0].clone(), "/artifacts/m1/versions/v2".to_owned()];
        let plan = "/changes/t/plans/2";
        let (approve, revise) = options("/changes/t", plan, &records, &named, &refs);
        assert_eq!(approve["approves"], json!(plan));
        assert_eq!(approve["refs"], json!(refs));
        assert_eq!(revise.get("approves"), None);
        assert_eq!(revise.get("refs"), None);
        let (bare, _) = options("/changes/t", plan, &[], &[], &[]);
        assert_eq!(
            bare["text"],
            json!("Approve /changes/t as planned in /changes/t/plans/2.")
        );
    }

    /// A mockup's version record is the artifact's id with the named
    /// version, or the version path itself; a mockup with no version, or
    /// a URL with no id, has none.
    #[test]
    fn a_mockup_with_a_version_names_its_version_record_and_one_without_names_none() {
        let cases = [
            (
                "https://claude.ai/artifact/m1",
                Some("v2"),
                Some("/artifacts/m1/versions/v2"),
            ),
            (
                "https://claude.ai/artifact/m1?x=1",
                Some("v2"),
                Some("/artifacts/m1/versions/v2"),
            ),
            (
                "/artifacts/m1",
                Some("v2"),
                Some("/artifacts/m1/versions/v2"),
            ),
            (
                "/artifacts/m1/versions/v7",
                None,
                Some("/artifacts/m1/versions/v7"),
            ),
            ("https://claude.ai/artifact/m1", None, None),
            ("https://claude.ai/", Some("v2"), None),
        ];
        for (mockup, version, record) in cases {
            assert_eq!(
                version_record(mockup, version).as_deref(),
                record,
                "{mockup}"
            );
        }
    }
}
