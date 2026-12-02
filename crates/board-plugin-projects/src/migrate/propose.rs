//! The proposal `migrate` makes of what it read. A task pairs with a
//! folder only through typed evidence: a decision's `refs` or a question's
//! `blocks` in the folder that name the task, or a keeper map project
//! whose `id` is the folder's name and whose `task` or `tasks` name it.
//! Titles are never compared. A folder two tasks claim, or a task with
//! evidence for two folders, pairs with nothing, and each such task lists
//! the folders in `candidates`.

use std::collections::{BTreeMap, BTreeSet};

use board_plugin::shape::Tag;

use super::survey::{KEEPER_MAP, ProjectTask, Survey};
use crate::records::proposal::{Entry, Evidence, EvidenceKind, Pointer, Proposal};
use crate::records::{FOLDER, Status};

const DECISION: &str = "plans/decision/v1";
const QUESTIONS: [&str; 2] = ["plans/question/v1", "plans/question/v2"];
const TASKS: [&str; 2] = ["tasks/task/v2", "tasks/task/v3"];

/// The proposal for what `survey` read, made at `made`.
pub(crate) fn propose(survey: &Survey, made: String) -> Proposal {
    let claims = claims(survey);
    let mut by_task: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (folder, tasks) in &claims {
        for task in tasks.keys() {
            by_task
                .entry(task.as_str())
                .or_default()
                .insert(folder.as_str());
        }
    }
    let paired_with = |task: &ProjectTask| {
        let folders = by_task.get(task.path.as_str()).cloned().unwrap_or_default();
        match folders.iter().collect::<Vec<_>>().as_slice() {
            [folder] if claims[**folder].len() == 1 => Some((**folder).to_owned()),
            _ => None,
        }
    };
    // Every paired folder's name, every recorded project's name, every
    // folder and every project is reserved before an unpaired task takes a
    // name, so a task never takes a folder it has no evidence for.
    let mut taken: BTreeSet<String> = (survey.tasks.iter())
        .filter_map(|task| {
            survey
                .recorded(task)
                .map(str::to_owned)
                .or_else(|| paired_with(task))
        })
        .chain(survey.folders.iter().cloned())
        .chain(survey.projects.iter().cloned())
        .chain(
            (survey.pointers.iter())
                .filter_map(|each| Some(each.path.strip_prefix(FOLDER)?.to_owned())),
        )
        .collect();
    let mut projects: Vec<Entry> = (survey.tasks.iter())
        .map(|task| {
            let folders = by_task.get(task.path.as_str()).cloned().unwrap_or_default();
            let recorded = survey.recorded(task).map(str::to_owned);
            let paired = paired_with(task);
            let mut evidence: Vec<Evidence> = (folders.iter())
                .flat_map(|folder| claims[*folder][&task.path].iter().cloned())
                .collect();
            evidence.sort();
            evidence.dedup();
            let name = match (&recorded, &paired) {
                (Some(name), _) | (None, Some(name)) => name.clone(),
                (None, None) => unique(&slug(stem(&task.path)), &mut taken),
            };
            let blocking = if task.repo == "/" {
                blocking(survey, task)
            } else {
                Vec::new()
            };
            Entry {
                name,
                title: task.text("title").unwrap_or_default().to_owned(),
                status: status(task.text("status")),
                reason: task.text("reason").map(str::to_owned),
                skip: false,
                parent: None,
                task: task.path.clone(),
                blob: task.blob.clone(),
                keep_task: !blocking.is_empty(),
                folder: paired.as_ref().map(|folder| format!("{FOLDER}{folder}")),
                candidates: match paired {
                    Some(_) => Vec::new(),
                    None => folders
                        .iter()
                        .map(|folder| format!("{FOLDER}{folder}"))
                        .collect(),
                },
                evidence,
                blocking,
                recorded: recorded.is_some(),
            }
        })
        .collect();
    let names: BTreeMap<String, String> = (projects.iter())
        .map(|entry| (entry.task.clone(), entry.name.clone()))
        .collect();
    for (entry, task) in projects.iter_mut().zip(&survey.tasks) {
        // A parent that is no longer a project task, because a run kept it
        // as a project's root task, is reached through that project.
        entry.parent = task.parent().and_then(|parent| {
            (names.get(&parent).cloned())
                .or_else(|| survey.project_listing(&parent).map(str::to_owned))
        });
    }
    let pointers = pointers(survey);
    Proposal {
        tag: Tag::default(),
        made,
        projects,
        pointers,
    }
}

/// One entry for each pointer at `/projects/<name>`, with the records in
/// this board's own tree whose typed references pass through it.
fn pointers(survey: &Survey) -> Vec<Pointer> {
    let own = |record: &str| {
        survey
            .repos
            .iter()
            .all(|repo| repo.root == "/" || !record.starts_with(&format!("{}/", repo.root)))
    };
    (survey.pointers.iter())
        .map(|pointed| {
            let under = format!("{}/", pointed.path);
            let refs: BTreeSet<String> = (survey.references.iter())
                .filter(|each| own(&each.record))
                .filter(|each| each.target == pointed.path || each.target.starts_with(&under))
                .map(|each| each.record.clone())
                .collect();
            Pointer {
                path: pointed.path.clone(),
                target: pointed.target.clone(),
                refs: refs.into_iter().collect(),
                delete: true,
            }
        })
        .collect()
}

/// Each folder's claimants: the tasks it holds evidence for, each with
/// that evidence.
fn claims(survey: &Survey) -> BTreeMap<String, BTreeMap<String, Vec<Evidence>>> {
    let tasks: BTreeSet<&str> = survey.tasks.iter().map(|task| task.path.as_str()).collect();
    let task_of = |target: &str| {
        tasks
            .get(target)
            .or_else(|| tasks.get(format!("{target}.md").as_str()))
            .map(|task| (*task).to_owned())
    };
    let mut claims: BTreeMap<String, BTreeMap<String, Vec<Evidence>>> = BTreeMap::new();
    let mut claim = |folder: &str, task: String, kind: EvidenceKind, record: &str| {
        if !survey.folders.contains(folder) || slug(folder) != folder {
            return;
        }
        let evidence = Evidence {
            kind,
            record: record.to_owned(),
        };
        (claims
            .entry(folder.to_owned())
            .or_default()
            .entry(task)
            .or_default())
        .push(evidence);
    };
    for each in &survey.references {
        let Some(folder) =
            (each.record.strip_prefix(FOLDER)).and_then(|rest| rest.split('/').next())
        else {
            continue;
        };
        let kind = each.kind.as_deref();
        let evidence = if kind == Some(DECISION) && each.pointer.starts_with("/refs/") {
            EvidenceKind::DecisionRefs
        } else if kind.is_some_and(|kind| QUESTIONS.contains(&kind)) && each.pointer == "/blocks" {
            EvidenceKind::QuestionBlocks
        } else {
            continue;
        };
        if let Some(task) = task_of(&each.target) {
            claim(folder, task, evidence, &each.record);
        }
    }
    for (folder, named) in &survey.keeper {
        for task in named.iter().filter_map(|task| task_of(task)) {
            claim(folder, task, EvidenceKind::KeeperMap, KEEPER_MAP);
        }
    }
    claims
}

/// The records whose references to `task` cannot move to its project: any
/// but a decision's `refs` and a task's `parent`.
pub(crate) fn blocking(survey: &Survey, task: &ProjectTask) -> Vec<String> {
    let mut found: Vec<String> = (survey.naming(&task.path))
        .filter(|each| each.record != task.path)
        .filter(|each| {
            let kind = each.kind.as_deref();
            let moves = (kind == Some(DECISION) && each.pointer.starts_with("/refs/"))
                || (kind.is_some_and(|kind| TASKS.contains(&kind)) && each.pointer == "/parent");
            !moves
        })
        .map(|each| each.record.clone())
        .collect();
    found.sort();
    found.dedup();
    found
}

/// A project's status for a task's: active for open or anything else.
fn status(task: Option<&str>) -> Status {
    match task {
        Some("done") => Status::Done,
        Some("dropped") => Status::Dropped,
        _ => Status::Active,
    }
}

/// The file name of `path` without its folder and `.md`.
pub(crate) fn stem(path: &str) -> &str {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.strip_suffix(".md").unwrap_or(file)
}

/// `text` as a slug: its ASCII letters and digits in lower case, each run
/// of anything else one `-`.
pub(crate) fn slug(text: &str) -> String {
    let mut slug = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-').to_owned();
    if slug.is_empty() {
        "project".to_owned()
    } else {
        slug
    }
}

/// `name`, or `name-2` and on when an earlier entry took it.
fn unique(name: &str, taken: &mut BTreeSet<String>) -> String {
    let mut chosen = name.to_owned();
    let mut number = 2;
    while !taken.insert(chosen.clone()) {
        chosen = format!("{name}-{number}");
        number += 1;
    }
    chosen
}
