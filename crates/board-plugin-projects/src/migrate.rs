//! `migrate`: turns the board's v2 project tasks, its /projects/ folders
//! and its /projects/ pointers into project records
//! (plugins/projects/README.md, Migrating). Without `--plan` it reads the
//! board and prints a proposal, which `--out` stores as a
//! `projects/proposal/v1` record for the owner to edit. `--plan <path>`
//! checks that proposal against the board, and with `--yes` applies it.

mod apply;
mod edits;
mod output;
mod propose;
mod survey;

use board_model::{LogicalPath, utc_seconds};
use board_ops::{Host, PluginError};
use board_plugin::shape::{BoardPath, Record};
use board_repos::{Repo, listed};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::records::proposal::Proposal;
use crate::write::{put, text_line};
use crate::{refusal, refused};
use output::{EntryRow, PointerRow, RepoRow, State};

/// What to do: propose, store the proposal, or check and apply one.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "MigrateInput")]
pub(crate) struct Input {
    /// Where to store the proposal, as a projects/proposal/v1 Markdown record, such as /proposals/projects.md.
    #[schemars(with = "Option<BoardPath>")]
    out: Option<String>,
    /// The proposal to check, and with --yes to apply.
    #[schemars(with = "Option<BoardPath>")]
    plan: Option<String>,
    /// Apply the proposal --plan names.
    yes: Option<bool>,
}

/// The proposal made or read, where `--out` stored it, and what became of
/// each entry, pointer and repository. `wrote` says whether `--yes` wrote
/// anything.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "MigrateOutput")]
pub(crate) struct Output {
    proposal: Proposal,
    #[schemars(with = "Option<BoardPath>")]
    out: Option<String>,
    entries: Vec<EntryRow>,
    pointers: Vec<PointerRow>,
    repos: Vec<RepoRow>,
    wrote: bool,
}

pub(crate) fn migrate(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input { out, plan, yes } = PluginError::read_input("projects", "migrate", input)?;
    let yes = yes == Some(true);
    let output = match (plan, out) {
        (Some(_), Some(_)) => return Err(misused("--out and --plan cannot be given together")),
        (None, _) if yes => {
            return Err(misused(
                "--yes applies the proposal --plan names, and none was given",
            ));
        }
        (Some(plan), None) => {
            let proposal = read(host, &plan)?;
            let applied = apply::apply(host, &proposal, yes)?;
            Output {
                proposal,
                out: None,
                entries: applied.entries,
                pointers: applied.pointers,
                repos: applied.repos,
                wrote: applied.wrote,
            }
        }
        (None, out) => {
            let survey = survey::Survey::read(host)?;
            let proposal = propose::propose(&survey, utc_seconds(host.settings().now));
            unheld(&proposal)?;
            if let Some(out) = &out {
                put(host, &[text_line(out, None, &text(&proposal, out))])?;
            }
            let entries = (proposal.projects.iter())
                .map(|entry| {
                    let mut row = EntryRow::checked(entry, None);
                    if entry.recorded {
                        row.state = State::Recorded;
                    }
                    row
                })
                .collect();
            let pointers = (proposal.pointers.iter())
                .map(|pointer| PointerRow::new(&pointer.path, pointer.delete, &survey))
                .collect();
            Output {
                proposal,
                out,
                entries,
                pointers,
                repos: Vec::new(),
                wrote: false,
            }
        }
    };
    Ok(serde_json::to_value(output).expect("the output is strings, lists and booleans"))
}

fn misused(why: &str) -> PluginError {
    let mut refused = refusal("projects::migrate::input", why.to_owned(), &[]);
    refused.hint = Some(
        "run `board projects migrate --out <path>`, edit the proposal, then run `board projects \
         migrate --plan <path> --yes`"
            .to_owned(),
    );
    refused
}

/// This board's own tree and each notes repository it mounts directly.
pub(crate) fn roots(host: &dyn Host) -> Result<Vec<Repo>, PluginError> {
    let mut repos = vec![Repo {
        root: "/".to_owned(),
        clone: None,
    }];
    repos.extend(
        (listed(host, crate::PLUGIN)?.into_iter())
            .filter(|each| each.direct && each.root != "/")
            .map(|each| Repo {
                root: each.root,
                clone: each.clone,
            }),
    );
    Ok(repos)
}

/// The proposal at `path`, or `projects::proposal::invalid`.
fn read(host: &dyn Host, path: &str) -> Result<Proposal, PluginError> {
    let invalid = |why: String| {
        let mut refused = refusal(
            "projects::proposal::invalid",
            format!("{path} is not a {}: {why}", Proposal::TYPE),
            &[("path", path)],
        );
        refused.hint = Some(format!("run `board check {path}` to see what is wrong"));
        refused
    };
    let logical: LogicalPath = path
        .parse()
        .map_err(|_| invalid("not a board path".to_owned()))?;
    let answers = (host.get_each(std::slice::from_ref(&logical)))
        .map_err(|error| refused("get", &error.refusal("get")))?;
    let report = (answers.into_iter().next())
        .ok_or_else(|| invalid("nothing is there".to_owned()))?
        .map_err(|error| invalid(error.refusal("get").message))?;
    let record = report.record.map_err(|refusal| invalid(refusal.message))?;
    Proposal::deserialize(&record).map_err(|error| invalid(error.to_string()))
}

/// The proposal's Markdown record: its frontmatter in block style, each
/// value written as JSON, which is YAML, so each entry's fields sit one to
/// a line for the owner to edit.
fn text(proposal: &Proposal, path: &str) -> String {
    let value = serde_json::to_value(proposal).expect("a proposal is JSON");
    let mut lines = vec!["---".to_owned()];
    for key in ["$type", "made"] {
        lines.push(format!("{key}: {}", value[key]));
    }
    for key in ["projects", "pointers"] {
        let items = value[key].as_array().cloned().unwrap_or_default();
        if items.is_empty() {
            lines.push(format!("{key}: []"));
            continue;
        }
        lines.push(format!("{key}:"));
        for item in items {
            let fields = item.as_object().cloned().unwrap_or_default();
            for (at, (field, value)) in fields.iter().enumerate() {
                let lead = if at == 0 { "  - " } else { "    " };
                lines.push(format!("{lead}{field}: {value}"));
            }
        }
    }
    lines.push("---".to_owned());
    let body = format!(
        "\n# Projects migration\n\nEach entry under `projects` becomes /projects/<name>.md. Edit \
         an entry's name, title, status, reason, parent or keep_task, or set `skip: true` to \
         leave it out, then run `board projects migrate --plan {path} --yes`. An entry whose \
         task changed since {} is refused alone.\n",
        proposal.made
    );
    format!("{}\n{body}", lines.join("\n"))
}

/// Refuses a proposal that holds a path its `PathKey` fields cannot: one
/// with whitespace or a brace, which a board path may hold. Renaming the
/// file is simpler than widening the shared shape.
fn unheld(proposal: &Proposal) -> Result<(), PluginError> {
    let mut paths = Vec::new();
    for entry in &proposal.projects {
        paths.push(&entry.task);
        paths.extend(&entry.folder);
        paths.extend(&entry.candidates);
        paths.extend(&entry.blocking);
        paths.extend(entry.evidence.iter().map(|each| &each.record));
    }
    for pointer in &proposal.pointers {
        paths.extend([&pointer.path, &pointer.target]);
        paths.extend(&pointer.refs);
    }
    let held = |path: &str| {
        path.starts_with('/') && !path.contains(char::is_whitespace) && !path.contains(['{', '}'])
    };
    let mut unheld: Vec<&str> = (paths.into_iter())
        .map(String::as_str)
        .filter(|path| !held(path))
        .collect();
    unheld.sort_unstable();
    unheld.dedup();
    if unheld.is_empty() {
        return Ok(());
    }
    let mut refused = refusal(
        "projects::proposal::path",
        format!(
            "a proposal cannot hold a path with whitespace or a brace, and the board holds {}",
            unheld.join(", ")
        ),
        &[],
    );
    refused
        .fields
        .insert("paths".to_owned(), serde_json::json!(unheld));
    refused.hint = Some(
        "rename each file to a path without whitespace or braces, then run `board projects \
         migrate` again"
            .to_owned(),
    );
    Err(refused)
}
