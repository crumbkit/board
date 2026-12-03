//! Applying a proposal: every entry is checked before anything is
//! written, the board's own tree takes one bulk commit holding each
//! project, stand-in task, rewritten or deleted record and each reference
//! rewritten from a pointer to its target, and each notes repository then
//! takes one bulk commit that
//! rewrites its far project tasks as v3. An entry whose check fails is
//! refused alone.

use std::collections::{BTreeMap, BTreeSet};

use board_ops::{Bulk, Host, PluginError};
use board_repos::{Repo, Through, Writer, landed, push};
use serde_json::{Value, json};

use super::output::{EntryRow, PointerRow, RepoRow, State};
use super::survey::{ProjectTask, Survey};
use super::{edits::Edits, roots};
use crate::PLUGIN;
use crate::records::proposal::{Entry, Proposal};
use crate::write::{project_path, text_line};
use checks::{check, refuse_orphans, refuse_repeated};
use stand_in::stand_ins;

mod checks;
mod stand_in;

/// The reason each bulk commit's trailer gives.
const BULK: &str = "projects migrate";

/// What applying a proposal did, or with `yes` false would do.
pub(crate) struct Applied {
    pub(crate) entries: Vec<EntryRow>,
    pub(crate) pointers: Vec<PointerRow>,
    pub(crate) repos: Vec<RepoRow>,
    pub(crate) wrote: bool,
}

/// Checks each entry of `proposal` against the board and, with `yes`,
/// applies those that pass.
pub(crate) fn apply(
    host: &dyn Host,
    proposal: &Proposal,
    yes: bool,
) -> Result<Applied, PluginError> {
    let clones = Through::new(host);
    let writer = Writer {
        host,
        clones: &clones,
        plugin: PLUGIN,
        deadline: board_tree::GIT_DEADLINE,
    };
    let mut repos: Vec<RepoRow> = Vec::new();
    if yes {
        for repo in roots(host)?.iter().filter(|repo| repo.clone.is_some()) {
            let unsynced = push(writer, repo);
            let refused = repo.pin(writer).err();
            repos.push(RepoRow::new(&repo.root, unsynced, refused));
        }
    }
    let survey = Survey::read(host)?;
    let tasks: BTreeMap<&str, &ProjectTask> = survey
        .tasks
        .iter()
        .map(|task| (task.path.as_str(), task))
        .collect();
    let mut rows: Vec<EntryRow> = (proposal.projects.iter())
        .map(|entry| EntryRow::checked(entry, check(&survey, &tasks, entry)))
        .collect();
    refuse_repeated(&proposal.projects, &mut rows);
    refuse_orphans(&survey, &proposal.projects, &mut rows);
    let mut pointers: Vec<PointerRow> = (proposal.pointers.iter())
        .map(|pointer| PointerRow::new(&pointer.path, pointer.delete, &survey))
        .collect();
    if !yes {
        return Ok(Applied {
            entries: rows,
            pointers,
            repos,
            wrote: false,
        });
    }
    let stand_ins = stand_ins(host, &survey, proposal, &tasks, &mut rows)?;
    // foreign.add can refuse an entry, so no child keeps a parent that
    // will never be written.
    refuse_orphans(&survey, &proposal.projects, &mut rows);
    let mut lines = Vec::new();
    let mut edits = Edits::default();
    let applying: BTreeSet<&str> = (proposal.projects.iter().zip(&rows))
        .filter(|(_, row)| row.state == State::Proposed)
        .map(|(entry, _)| entry.task.as_str())
        .collect();
    let bodies = bodies(host, &applying)?;
    for (entry, row) in proposal.projects.iter().zip(&rows) {
        if row.state != State::Proposed || entry.recorded {
            continue;
        }
        let task = tasks[entry.task.as_str()];
        let listed = if task.repo == "/" {
            own_task(&survey, &applying, entry, task, &mut edits)
        } else {
            let (path, foreign) = &stand_ins[&entry.task];
            if let Some(foreign) = foreign {
                let fields = [
                    ("$type", json!(crate::records::TASK_TYPE)),
                    ("title", json!(entry.title)),
                    ("status", json!("open")),
                    ("stands_for", json!(foreign)),
                ];
                lines.push(text_line(
                    path,
                    None,
                    &crate::frontmatter::record(&fields, ""),
                ));
            }
            vec![path.clone()]
        };
        lines.push(project_line(entry, &listed, bodies.get(&entry.task)));
    }
    rewrite_pointers(&survey, proposal, &mut pointers, &mut edits);
    lines.extend(edits.lines(host)?);
    let (root, mut wrote) = root_commit(host, writer, &lines, proposal, &mut rows, &mut pointers);
    repos.insert(0, root);
    name_left_references(proposal, &stand_ins, &mut rows);
    for (entry, row) in proposal.projects.iter().zip(rows.iter_mut()) {
        let own_task = tasks
            .get(entry.task.as_str())
            .is_some_and(|task| task.repo == "/");
        if row.state == State::Proposed && own_task {
            row.state = State::Done;
        } else if row.state == State::Proposed {
            row.state = State::Recorded;
        }
    }
    wrote |= far_commits(host, writer, &survey, proposal, &mut rows, &mut repos);
    Ok(Applied {
        entries: rows,
        pointers,
        repos,
        wrote,
    })
}

/// Adds to each refused entry's message the `board rm` that removes the
/// foreign reference `foreign.add` wrote for it before it was refused.
fn name_left_references(
    proposal: &Proposal,
    stand_ins: &BTreeMap<String, (String, Option<String>)>,
    rows: &mut [EntryRow],
) {
    for (entry, row) in proposal.projects.iter().zip(rows.iter_mut()) {
        let Some((_, Some(foreign))) = stand_ins.get(&entry.task) else {
            continue;
        };
        if row.state == State::Refused {
            let message = row.message.take().unwrap_or_default();
            row.message = Some(format!(
                "{message}; the foreign reference {foreign} it wrote stays, so remove it with \
                 `board rm {foreign}` unless the next run reuses it"
            ));
        }
    }
}

/// The line that writes `entry`'s project listing `listed`, with the
/// task's body as its brief, or `# <title>` when the body is empty.
fn project_line(entry: &Entry, listed: &[String], body: Option<&String>) -> Value {
    let parent = entry.parent.as_deref().map(project_path);
    let fields = crate::write::fields(
        &entry.title,
        entry.status,
        entry.reason.as_deref(),
        parent.as_deref(),
        &[],
        listed,
    );
    let body = match body {
        Some(body) if !body.trim().is_empty() => body.clone(),
        _ => format!("\n# {}\n", entry.title),
    };
    let text = crate::frontmatter::record(&fields, &body);
    text_line(&project_path(&entry.name), None, &text)
}

/// Rewrites each own-tree reference through a pointer the proposal deletes
/// to the pointer's target, and marks its row `rewritten` with the `board
/// rm` that removes it.
fn rewrite_pointers(
    survey: &Survey,
    proposal: &Proposal,
    pointers: &mut [PointerRow],
    edits: &mut Edits,
) {
    for (pointer, row) in proposal.pointers.iter().zip(pointers.iter_mut()) {
        let Some(pointed) = (survey.pointers.iter()).find(|each| each.path == pointer.path) else {
            continue;
        };
        if !pointer.delete {
            continue;
        }
        let under = format!("{}/", pointed.path);
        for each in &survey.references {
            let own = !(survey.repos.iter()).any(|repo| {
                repo.root != "/" && each.record.starts_with(&format!("{}/", repo.root))
            });
            if let Some(rest) = each.target.strip_prefix(&under).filter(|_| own) {
                edits.set(
                    &each.record,
                    &each.pointer,
                    json!(format!("{}/{rest}", pointed.target)),
                );
            } else if own && each.target == pointed.path {
                edits.set(&each.record, &each.pointer, json!(pointed.target));
            }
        }
        // Board lets only the owner remove a link or mount, outside a
        // plugin, so the pointer stays for the owner's `board rm`.
        row.state = State::Rewritten;
        row.remove = Some(format!("board rm {}", pointed.path));
    }
}

/// Writes `lines` in the board's own tree in one bulk commit. When the
/// commit is refused, each entry and pointer it carried is refused with it.
fn root_commit(
    host: &dyn Host,
    writer: Writer<'_>,
    lines: &[Value],
    proposal: &Proposal,
    rows: &mut [EntryRow],
    pointers: &mut [PointerRow],
) -> (RepoRow, bool) {
    if lines.is_empty() {
        return (RepoRow::new("/", None, None), false);
    }
    let own = Repo {
        root: "/".to_owned(),
        clone: None,
    };
    match bulk(host, lines).and_then(|commit| landed(writer, &own, commit)) {
        Ok((commit, unpushed)) => (RepoRow::landed("/", commit, unpushed), true),
        Err(error) => {
            for (entry, row) in proposal.projects.iter().zip(rows.iter_mut()) {
                if row.state == State::Proposed && !entry.recorded {
                    row.refuse(&error);
                }
            }
            for row in pointers
                .iter_mut()
                .filter(|row| row.state == State::Rewritten)
            {
                row.state = State::Refused;
                row.remove = None;
            }
            (RepoRow::new("/", None, Some(error)), false)
        }
    }
}

/// The edits that turn the in-tree project task `task` into `entry`'s
/// project, and the root tasks the project lists. Unless the task stays,
/// decisions' `refs` move to the project, its children lose `parent` and
/// become the project's tasks, and the task is deleted.
fn own_task(
    survey: &Survey,
    applying: &BTreeSet<&str>,
    entry: &Entry,
    task: &ProjectTask,
    edits: &mut Edits,
) -> Vec<String> {
    let parent_is_project = task
        .parent()
        .is_some_and(|parent| applying.contains(parent.as_str()));
    let blocked = !super::propose::blocking(survey, task).is_empty();
    // A child that is itself a project task and is not applied, because
    // its entry is skipped or refused, keeps this task as its parent.
    let holds_child = survey.naming(&task.path).any(|each| {
        each.pointer == "/parent"
            && !applying.contains(each.record.as_str())
            && (survey.tasks.iter()).any(|other| other.path == each.record)
    });
    if entry.keep_task || blocked || holds_child {
        edits.as_v3(&task.path);
        if parent_is_project {
            edits.remove(&task.path, "/parent");
        }
        return vec![task.path.clone()];
    }
    let mut children = Vec::new();
    for each in survey.naming(&task.path) {
        if each.pointer == "/parent" {
            if !applying.contains(each.record.as_str()) {
                edits.as_v3(&each.record);
                edits.remove(&each.record, "/parent");
                children.push(each.record.clone());
            }
        } else {
            edits.set(
                &each.record,
                &each.pointer,
                json!(project_path(&entry.name)),
            );
        }
    }
    edits.delete(&task.path, Some(&task.blob));
    children.sort();
    children.dedup();
    children
}

/// The Markdown body of each task in `paths`, by path.
fn bodies(
    host: &dyn Host,
    paths: &BTreeSet<&str>,
) -> Result<BTreeMap<String, String>, PluginError> {
    let parsed: Vec<board_model::LogicalPath> =
        paths.iter().filter_map(|path| path.parse().ok()).collect();
    let answers =
        (host.get_each(&parsed)).map_err(|error| crate::refused("get", &error.refusal("get")))?;
    Ok((parsed.iter().zip(answers))
        .filter_map(|(path, answer)| {
            let report = answer.ok()?;
            Some((
                path.to_string(),
                crate::frontmatter::body(&String::from_utf8_lossy(&report.bytes)),
            ))
        })
        .collect())
}

/// Writes `lines` in one bulk commit: the commit, none when uncommitted.
fn bulk(host: &dyn Host, lines: &[Value]) -> Result<Option<String>, PluginError> {
    let refused = |error: board_model::Refusal| crate::refused("put --bulk", &error);
    let bulk = Bulk::new(BULK).map_err(|error| refused(error.refusal()))?;
    let report = host
        .put_bulk(lines, &bulk)
        .map_err(|error| refused(error.refusal()))?;
    Ok(report.commit.map(|commit| commit.to_string()))
}

/// Rewrites each far project task of a recorded entry as v3, one bulk
/// commit per notes repository, and marks its entries done.
fn far_commits(
    host: &dyn Host,
    writer: Writer<'_>,
    survey: &Survey,
    proposal: &Proposal,
    rows: &mut [EntryRow],
    repos: &mut Vec<RepoRow>,
) -> bool {
    let mut wrote = false;
    for repo in survey.repos.iter().filter(|repo| repo.root != "/") {
        let mut edits = Edits::default();
        let mut here = Vec::new();
        for (at, entry) in proposal.projects.iter().enumerate() {
            let in_repo = entry.task.starts_with(&format!("{}/", repo.root));
            let recorded = rows[at].state == State::Recorded
                || (entry.recorded && rows[at].state == State::Proposed);
            if in_repo && recorded {
                edits.as_v3(&entry.task);
                here.push(at);
            }
        }
        if edits.is_empty() {
            continue;
        }
        let landing = edits
            .lines(host)
            .and_then(|lines| bulk(host, &lines))
            .and_then(|commit| landed(writer, repo, commit));
        let row = match landing {
            Ok((commit, unpushed)) => {
                wrote = true;
                for at in &here {
                    rows[*at].state = State::Done;
                }
                RepoRow::landed(&repo.root, commit, unpushed)
            }
            Err(error) => {
                for at in &here {
                    rows[*at].state = State::Recorded;
                    rows[*at].note(&error);
                }
                RepoRow::new(&repo.root, None, Some(error))
            }
        };
        match repos.iter_mut().find(|each| each.repo == repo.root) {
            Some(each) => each.merge(row),
            None => repos.push(row),
        }
    }
    wrote
}
