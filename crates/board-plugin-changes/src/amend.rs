//! The `plan-amend` capability: a new plan version that only adds text
//! under the two test headings of the change's current plan, paths to its
//! `paths`, or both, and the `changes/amendment/v1` record that names the
//! headings it filled, which `next` and the pull request body show the
//! owner.
//!
//! An added path comes with a warning. A test, doc or CHANGELOG path
//! (`kind`) keeps an owner approval of an earlier revision; any other path
//! lapses it (`gates::revision`), as the owner chose in
//! /projects/board/answers/20261129T0312Z-a922. It takes no owed entries,
//! which still need the owner's resend through `changes plan`.

use board_ops::{Host, PluginError, literal};
use board_plugin::shape::{Record, Ref, Tag};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::board::{self, rows, text};
use crate::change::{self, line, plan_at, read, touch};
use crate::gates::Revision;
use crate::gates::revision::listed;
use crate::gates::{FENCES, HEADING, sections};
use crate::phases::final_phase;
use crate::plan::{Planned, check_words, outside_mount, plan_lines, stamp};
use crate::records::{PlanRecord, is_final};
use crate::{PLUGIN, Warning, refusal, to_value};

/// `changes/amendment/v1`: the test headings one `changes.plan-amend`
/// filled in a plan.
///
/// It lives at `/changes/<name>/amendments/<stamp>`, with the stamp of the
/// plan it wrote.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("x-board-folder" = "/changes/{change}/amendments/"))]
pub(crate) struct AmendmentRecord {
    /// The record's type.
    #[serde(rename = "$type")]
    pub(crate) tag: Tag<Self>,
    /// The plan version the amendment wrote.
    #[schemars(with = "Ref<PlanRecord>")]
    pub(crate) plan: String,
    /// The plan version it added to.
    #[schemars(with = "Ref<PlanRecord>")]
    pub(crate) from: String,
    /// The test headings it filled in the plan's text, one or both.
    #[schemars(length(min = 1))]
    pub(crate) sections: Vec<Section>,
}

impl Record for AmendmentRecord {
    const TYPE: &'static str = "changes/amendment/v1";
}

/// A heading of a plan's text that an amendment may fill, which the land
/// gate's `test-sections` check reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(inline)]
pub(crate) enum Section {
    #[serde(rename = "What the tests prove")]
    Proves,
    #[serde(rename = "What the tests do not prove")]
    DoesNotProve,
}

impl Section {
    pub(crate) fn heading(self) -> &'static str {
        match self {
            Self::Proves => "What the tests prove",
            Self::DoesNotProve => "What the tests do not prove",
        }
    }
}

/// What `changes.plan-amend` adds, as flags: text for one or both test
/// headings, paths, or both, and nothing else.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PlanAmendInput")]
pub(crate) struct Input {
    #[schemars(
        regex(pattern = "^/"),
        extend("format" = "board-path"),
        description = "The change's logical path, such as /changes/suite-timeout."
    )]
    path: String,
    #[schemars(
        regex(pattern = r"\S"),
        description = "Markdown for the plan's \"What the tests prove\" heading, refused when \
                       that heading already holds text."
    )]
    proves: Option<String>,
    #[schemars(
        regex(pattern = r"\S"),
        description = "Markdown for the plan's \"What the tests do not prove\" heading, refused \
                       when that heading already holds text."
    )]
    does_not_prove: Option<String>,
    #[schemars(
        description = "A path to add to the plan's paths: a mounted path or SQLite GLOB pattern, \
                       such as /repos/board/crates/x/tests/a.rs, or one inside the repository, \
                       such as crates/x/tests/a.rs. A test, doc or CHANGELOG path keeps the \
                       owner's approval; any other path lapses it.",
        extend("items" = {"type": "string", "pattern": "\\S"})
    )]
    paths: Option<Vec<String>>,
}

/// The plan version written, its text, the amendment record, the plan it
/// added to, the headings it filled, the paths it added, and a warning
/// that names those paths. An amendment that fills no heading writes no
/// amendment record, so `amendment` then names the plan version it wrote,
/// which a released reader still finds there.
#[derive(Debug, Serialize, JsonSchema)]
#[schemars(rename = "PlanAmendOutput")]
pub(crate) struct Output {
    path: String,
    text: String,
    amendment: String,
    from: String,
    sections: Vec<Section>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    paths: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<Warning>,
}

/// One amendment as `next` and the pull request body show it: its path, the
/// plan it added to, and the headings it filled.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub(crate) struct Amended {
    pub(crate) path: String,
    pub(crate) from: String,
    pub(crate) sections: Vec<Section>,
}

pub(crate) fn plan_amend(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input {
        path,
        proves,
        does_not_prove,
        paths,
    } = PluginError::read_input(PLUGIN, "plan-amend", input)?;
    let (mut change, blob) = read(host, &path)?;
    if is_final(&change.phase) {
        return Err(final_phase(
            &path,
            &change.phase,
            format!(
                "the change at {path} is {}, so its plan takes no amendment; list open changes \
                 with `board changes open`, or start a new one",
                change.phase
            ),
        ));
    }
    let (from, plan) = current(host, &path, change.plan.as_deref())?;
    crate::plan::file::not_amendable(&path, plan.file.as_ref())?;
    let held = board::get_text(host, &plan.text)?.unwrap_or_default();
    let given = [
        (Section::Proves, proves),
        (Section::DoesNotProve, does_not_prove),
    ];
    let (text, filled) = new_sections(&path, held, given)?;
    let planned = plan.paths.clone().unwrap_or_default();
    let added = new_paths(&path, &change.mount, &planned, paths.unwrap_or_default())?;
    if filled.is_empty() && added.is_empty() {
        return Err(refusal(
            "changes::amend::nothing",
            format!(
                "the amendment adds nothing to the plan of {path}; give text for `proves` or \
                 `does_not_prove`, or a `--paths` the plan does not list yet. To add an owed \
                 entry, the owner resends the plan with `board changes plan`"
            ),
            [("path", json!(path))],
        ));
    }
    check_words(&path, &text)?;
    let now = host.settings().now;
    let planned = Planned {
        uses: plan.uses.clone(),
        paths: planned.iter().chain(&added).cloned().collect(),
        considered: plan.considered.clone().unwrap_or_default(),
        owed: plan.owed.clone().unwrap_or_default(),
        lifecycle: plan.lifecycle.clone(),
        answers: plan.answers,
        file: plan.file.clone(),
    };
    let kept = plan.records.clone().filter(|records| !records.is_empty());
    let (record, mut lines) = plan_lines(now, &path, &text, planned, kept);
    // The amendment record names at least one heading, so an amendment
    // that only adds paths writes none, and `chain` steps over its plan.
    let amendment = (!filled.is_empty()).then(|| format!("{path}/amendments/{}", stamp(now)));
    if let Some(amendment) = &amendment {
        let body = AmendmentRecord {
            tag: Tag::default(),
            plan: record.clone(),
            from: from.clone(),
            sections: filled.clone(),
        };
        lines.push(json!({"path": amendment, "expect": "none", "record": body}));
    }
    let mount = change.mount.clone();
    change.plan = Some(record.clone());
    lines.push(line(&path, &blob, &touch(host, change)));
    board::put(host, &lines)?;
    let warnings = added_warning(&path, &mount, &added).into_iter().collect();
    Ok(to_value(Output {
        text: format!("{record}.md"),
        amendment: amendment.unwrap_or_else(|| record.clone()),
        path: record,
        from,
        sections: filled,
        paths: added,
        warnings,
    }))
}

/// Each of `given` as a mounted path, a path inside the repository read
/// under `mount`, that `planned` does not list, each once, in order.
/// Refuses any outside the mount as `changes::plan::outside_mount`.
fn new_paths(
    path: &str,
    mount: &str,
    planned: &[String],
    given: Vec<String>,
) -> Result<Vec<String>, PluginError> {
    let mounted: Vec<String> = (given.into_iter())
        .map(|each| {
            let each = each.trim();
            if each.starts_with('/') {
                each.to_owned()
            } else {
                let inside = each.trim_start_matches("./");
                format!("{}/{inside}", mount.trim_end_matches('/'))
            }
        })
        .collect();
    outside_mount(path, mount, &mounted)?;
    let mut added: Vec<String> = Vec::new();
    for each in mounted {
        if !planned.contains(&each) && !added.contains(&each) {
            added.push(each);
        }
    }
    Ok(added)
}

/// The warning that names the paths an amendment of the change at `path`
/// added, and whether an owner approval of an earlier revision still counts;
/// none when it added none.
fn added_warning(path: &str, mount: &str, added: &[String]) -> Option<Warning> {
    if added.is_empty() {
        return None;
    }
    let all = listed(added);
    let lapsing: Vec<String> = (kind::lapsing(mount, added.iter().map(String::as_str)).into_iter())
        .map(str::to_owned)
        .collect();
    if lapsing.is_empty() {
        let they = if added.len() == 1 {
            "it is a"
        } else {
            "they are"
        };
        let which = if added.len() == 1 { "path" } else { "paths" };
        return Some(Warning {
            code: "changes::amend::paths_added",
            detail: format!(
                "the plan of {path} now lists {all}; {they} test, doc or CHANGELOG {which}, so an \
                 owner approval of an earlier revision still counts"
            ),
        });
    }
    let (verb, which) = if lapsing.len() == 1 {
        ("is", "path")
    } else {
        ("are", "paths")
    };
    Some(Warning {
        code: "changes::amend::approval_lapsed",
        detail: format!(
            "the plan of {path} now lists {all}; {} {verb} not a test, doc or CHANGELOG {which}, \
             so an owner approval of an earlier revision no longer counts. Where the change's \
             flow asks for one, `board changes next --path {path}` waits on the owner until the \
             owner approves this revision; ask with `board changes ask --path {path}`",
            listed(&lapsing)
        ),
    })
}

/// The path of the change's current plan and its record, refusing with
/// `changes::amend::no_plan` when the change names no plan Board reads.
fn current(
    host: &dyn Host,
    path: &str,
    plan: Option<&str>,
) -> Result<(String, PlanRecord), PluginError> {
    let found = match plan {
        Some(plan) => plan_at(host, plan)?.map(|(record, _)| (plan.to_owned(), record)),
        None => None,
    };
    found.ok_or_else(|| {
        refusal(
            "changes::amend::no_plan",
            format!(
                "the change at {path} names no plan record to amend; write its plan with \
                 `board changes plan`, then run this again"
            ),
            [("path", json!(path))],
        )
    })
}

/// `text` with each given section's text under its heading, and the
/// headings filled, refusing when any given heading already holds text.
fn new_sections(
    path: &str,
    mut text: String,
    given: [(Section, Option<String>); 2],
) -> Result<(String, Vec<Section>), PluginError> {
    let mut filled = Vec::new();
    let mut held = Vec::new();
    for (section, added) in given {
        let Some(added) = added else {
            continue;
        };
        match with_section(&text, section, &added) {
            Some(amended) => {
                text = amended;
                filled.push(section);
            }
            None => held.push(section.heading()),
        }
    }
    if !held.is_empty() {
        return Err(refusal(
            "changes::amend::section_held",
            format!(
                "the plan of {path} already has text under {}; an amendment only adds, so leave \
                 that heading out, or rewrite the plan with `board changes plan`",
                held.join(" and ")
            ),
            [("path", json!(path)), ("sections", json!(held))],
        ));
    }
    Ok((text, filled))
}

/// `text` with `added`, trimmed, under the heading of `section`: in place
/// when the text has that heading with nothing under it, or after the text
/// under a new `##` heading when it has none. None when the heading holds
/// text already. Every other byte of `text` is kept.
pub(crate) fn with_section(text: &str, section: Section, added: &str) -> Option<String> {
    let heading = section.heading();
    let name = heading.to_lowercase();
    let added = added.trim();
    match sections(text).get(&name) {
        Some(under) if !under.is_empty() => return None,
        Some(_) => {
            let mut fenced = false;
            let mut at = 0;
            for each in text.split_inclusive('\n') {
                let line = each.trim_end_matches(['\n', '\r']);
                let fence = FENCES.iter().any(|f| line.trim_start().starts_with(f));
                let named = !fenced
                    && (HEADING.captures(line).and_then(|found| found.get(1)))
                        .is_some_and(|found| found.as_str().to_lowercase() == name);
                if fence {
                    fenced = !fenced;
                }
                at += each.len();
                if named {
                    let newline = if each.ends_with('\n') { "" } else { "\n" };
                    return Some(format!(
                        "{}{newline}\n{added}\n{}",
                        &text[..at],
                        &text[at..]
                    ));
                }
            }
        }
        None => {}
    }
    let newline = if text.is_empty() || text.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    Some(format!("{text}{newline}\n## {heading}\n\n{added}\n"))
}

/// The amendments since the last plan `changes.plan` wrote for the change at
/// `path`, oldest first: the amendment that wrote `plan`, the one that wrote
/// the plan it added to, and so on. A plan that an amendment adding only
/// paths wrote has no amendment record; the walk steps over it to the
/// revision before it, when that revision differs from it only by having
/// fewer paths.
pub(crate) fn chain(
    host: &dyn Host,
    path: &str,
    plan: Option<&str>,
) -> Result<Vec<Amended>, PluginError> {
    let Some(mut current) = plan.map(str::to_owned) else {
        return Ok(Vec::new());
    };
    let prefix = format!("{path}/amendments/");
    let sql = format!(
        "SELECT logical, body FROM records WHERE type = {} AND code IS NULL AND \
         substr(logical, 1, {}) = {}",
        literal(AmendmentRecord::TYPE),
        prefix.chars().count(),
        literal(&prefix)
    );
    let mut by_plan: std::collections::HashMap<String, (String, AmendmentRecord)> =
        std::collections::HashMap::new();
    for row in rows(host, &sql)? {
        let Some(logical) = text(row.first()) else {
            continue;
        };
        let parsed =
            serde_json::from_value::<AmendmentRecord>(Value::Object(board::body(row.get(1))));
        if let Ok(record) = parsed {
            by_plan.insert(record.plan.clone(), (logical.to_owned(), record));
        }
    }
    let mut found = Vec::new();
    let mut revisions: Option<Vec<Revision>> = None;
    // Each step removes an entry or moves to an older revision, so a cycle
    // of `from` cannot loop.
    loop {
        if let Some((logical, record)) = by_plan.remove(&current) {
            current.clone_from(&record.from);
            found.push(Amended {
                path: logical,
                from: record.from,
                sections: record.sections,
            });
            continue;
        }
        if by_plan.is_empty() {
            break;
        }
        let listed = match &revisions {
            Some(listed) => listed,
            None => revisions.insert(change::revisions(host, path)?),
        };
        match paths_only_from(listed, &current) {
            Some(before) => current = before,
            None => break,
        }
    }
    found.reverse();
    Ok(found)
}

/// The revision before `plan` in `revisions`, oldest first, when `plan`
/// is what an amendment adding only paths wrote from it: the same text and
/// fields, apart from the records attached since, and every one of its
/// paths and more.
fn paths_only_from(revisions: &[Revision], plan: &str) -> Option<String> {
    let at = revisions.iter().position(|each| each.path == plan)?;
    let (before, after) = (revisions.get(at.checked_sub(1)?)?, &revisions[at]);
    let paths = |revision: &Revision| -> Vec<Value> {
        (revision.record.get("paths").and_then(Value::as_array)).map_or_else(Vec::new, Clone::clone)
    };
    let (was, now) = (paths(before), paths(after));
    let rest = |revision: &Revision| {
        let mut record = revision.record.clone();
        for key in ["text", "paths", "records"] {
            record.remove(key);
        }
        record
    };
    let grew = now.len() > was.len() && was.iter().all(|each| now.contains(each));
    (grew && before.text.is_some() && before.text == after.text && rest(before) == rest(after))
        .then(|| before.path.clone())
}

pub(crate) mod kind;

#[cfg(test)]
mod tests;
