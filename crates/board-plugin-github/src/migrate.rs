//! `migrate`: rewrites each github/pull/v1 and github/issue/v1 record of
//! this board as v2, at the same path, and writes the record of each
//! repository they name that the board lacks.
//!
//! Without `--apply` it writes nothing and lists what it would write. With
//! it, each type is one `Board-Bulk:` commit, whose lines expect the blobs
//! the listing read, so a record changed since is `board::put::stale` and
//! that type is left as it was. A type with a record migrate cannot read is
//! not written. The mounted boards are read before anything is written, so
//! a failure there leaves the board as it was. A v1 record in a mounted
//! board is listed with the command to run in that board, since a record
//! never holds a path into another board and migrate writes only in its
//! own.

use std::collections::BTreeSet;

use board_model::{LogicalPath, Remote};
use board_ops::{Absent, Bulk, Host, Limit, PluginError, literal};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::objects::{Kind, Object, ensure};

/// The most rewritten records the output lists (STANDARDS 23).
const LISTED: usize = 100;

/// Whether to write the migration.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "MigrateInput")]
pub(crate) struct Input {
    /// Write the rewritten records and the missing repository records;
    /// without it nothing is written.
    #[serde(default)]
    apply: bool,
}

/// What the migration wrote, or would write.
///
/// `rewritten` lists each v1 record and the v2 type and repository record
/// it gets, at most 100, with `total` and `truncated`. `repositories` lists
/// each repository record written, or that would be. `refused` lists each
/// v1 type left as it is because `unread` names one of its records or the
/// record of a repository it names, including a type none of whose records
/// reads. `elsewhere` lists each mounted board that holds v1 records, with
/// the command that migrates it. `command` is the command that writes the
/// listing, when there is anything to write and `applied` is false.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "MigrateOutput")]
pub(crate) struct Output {
    applied: bool,
    rewritten: Vec<Rewritten>,
    total: usize,
    truncated: bool,
    repositories: Vec<String>,
    refused: Vec<String>,
    unread: Vec<Unread>,
    elsewhere: Vec<Elsewhere>,
    command: Option<String>,
}

/// A v1 record, and the v2 record that replaces it.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Rewritten {
    path: String,
    from: String,
    to: String,
    repository: String,
}

/// A record migrate leaves as it is, and why.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Unread {
    path: String,
    code: String,
    why: String,
}

/// A mounted board that holds v1 records.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Elsewhere {
    /// One of its v1 records, from this board's root.
    path: String,
    /// How many v1 records it holds.
    records: usize,
    command: String,
}

/// One v1 type's lines and what they rewrite.
#[derive(Default)]
struct Planned {
    lines: Vec<Value>,
    rewritten: Vec<Rewritten>,
    remotes: BTreeSet<Remote>,
    unread: bool,
}

pub(crate) fn migrate(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input { apply } = PluginError::read_input("github", "migrate", input)?;
    let Listed {
        mut planned,
        mut unread,
        mounted,
    } = listed(host)?;
    let repositories = ensure_repositories(host, &mut planned, &mut unread);
    let refused: Vec<String> = (Kind::ALL.iter().zip(&planned))
        .filter(|(_, plan)| plan.unread)
        .map(|(kind, _)| kind.old_type().to_owned())
        .collect();
    let any = planned.iter().any(Planned::writable);
    let elsewhere = elsewhere(host, &mounted)?;
    if apply {
        write(host, &planned)?;
    }
    let mut rewritten: Vec<Rewritten> = (planned.into_iter())
        .filter(|plan| !plan.unread)
        .flat_map(|plan| plan.rewritten)
        .collect();
    let total = rewritten.len();
    rewritten.truncate(LISTED);
    let output = Output {
        applied: apply,
        rewritten,
        total,
        truncated: total > LISTED,
        repositories,
        refused,
        unread,
        elsewhere,
        command: (!apply && any).then(|| "board github migrate --apply".to_owned()),
    };
    Ok(serde_json::to_value(output).expect("the output is strings, numbers and booleans"))
}

impl Planned {
    /// Whether apply writes the type: it has lines and nothing unread.
    fn writable(&self) -> bool {
        !self.unread && !self.lines.is_empty()
    }
}

/// What the listing read: each type's plan, by [`Kind::ALL`], the records
/// left as they are, and the paths of the v1 records in mounted boards.
struct Listed {
    planned: [Planned; 2],
    unread: Vec<Unread>,
    mounted: Vec<String>,
}

/// Reads every v1 record and plans its rewrite.
fn listed(host: &dyn Host) -> Result<Listed, PluginError> {
    let types: Vec<String> = (Kind::ALL.into_iter())
        .map(|kind| literal(kind.old_type()))
        .collect();
    let sql = format!(
        "SELECT source, logical, blob, type, code, body FROM records WHERE type IN ({}) \
         ORDER BY logical",
        types.join(", ")
    );
    let report = (host.query(&sql, Limit::ALL))
        .map_err(|error| PluginError::board_refused("github", "query", &error.refusal()))?;
    if report.truncated {
        return Err(PluginError {
            code: "github::migrate::over_budget".to_owned(),
            message: "the board's v1 records passed the output budget of one board run; raise \
                      the budget with BOARD_OUTPUT_BUDGET"
                .to_owned(),
            fields: Map::new(),
            hint: None,
        });
    }
    let mut listed = Listed {
        planned: Default::default(),
        unread: Vec::new(),
        mounted: Vec::new(),
    };
    for row in &report.rows {
        let [
            Value::String(source),
            Value::String(path),
            Value::String(blob),
            Value::String(record_type),
            code,
            body,
        ] = &row[..]
        else {
            continue;
        };
        if source != "worktree" {
            listed.mounted.push(path.clone());
            continue;
        }
        let Some(index) = (Kind::ALL.iter()).position(|kind| kind.old_type() == record_type) else {
            continue;
        };
        let kind = Kind::ALL[index];
        let plan = &mut listed.planned[index];
        match rewrite(kind, path, code, body) {
            Ok((object, remote, record)) => {
                plan.lines
                    .push(json!({"path": path, "expect": blob, "record": record}));
                plan.rewritten.push(Rewritten {
                    path: object.path(kind),
                    from: kind.old_type().to_owned(),
                    to: kind.record_type().to_owned(),
                    repository: remote.path().to_string(),
                });
                plan.remotes.insert(remote);
            }
            Err(why) => {
                plan.unread = true;
                listed.unread.push(why);
            }
        }
    }
    Ok(listed)
}

/// Adds the line that writes each missing repository record to the first
/// type apply writes that names it, and returns their paths. A type with a
/// record or a repository path it cannot read is left out and claims no
/// repository, so a later type still writes it.
fn ensure_repositories(
    host: &dyn Host,
    planned: &mut [Planned; 2],
    unread: &mut Vec<Unread>,
) -> Vec<String> {
    let mut ensured: BTreeSet<Remote> = BTreeSet::new();
    let mut repositories = Vec::new();
    for plan in planned.iter_mut().filter(|plan| !plan.unread) {
        let mut lines = Vec::new();
        let mut written = Vec::new();
        for remote in plan
            .remotes
            .iter()
            .filter(|remote| !ensured.contains(*remote))
        {
            match ensure(host, remote) {
                Ok(Some(line)) => {
                    lines.push(line);
                    written.push(remote.clone());
                }
                Ok(None) => written.push(remote.clone()),
                Err(error) => {
                    plan.unread = true;
                    let code = (error.fields.get("code").and_then(Value::as_str))
                        .map_or_else(|| error.code.clone(), str::to_owned);
                    unread.push(Unread {
                        path: remote.path().to_string(),
                        code,
                        why: error.message,
                    });
                }
            }
        }
        if plan.unread {
            continue;
        }
        repositories
            .extend((lines.iter()).filter_map(|line| line["path"].as_str().map(str::to_owned)));
        plan.lines.extend(lines);
        ensured.extend(written);
    }
    repositories
}

/// Writes each type apply writes in one commit of its own.
fn write(host: &dyn Host, planned: &[Planned; 2]) -> Result<(), PluginError> {
    let refused = |refusal: &board_model::Refusal| {
        PluginError::board_refused("github", "put --batch --bulk", refusal)
    };
    for (kind, plan) in Kind::ALL.iter().zip(planned) {
        if !plan.writable() {
            continue;
        }
        let reason = format!("migrate {} to {}", kind.old_type(), kind.record_type());
        let bulk = Bulk::new(&reason).map_err(|error| refused(&error.refusal()))?;
        (host.put_bulk(&plan.lines, &bulk)).map_err(|error| refused(&error.refusal()))?;
    }
    Ok(())
}

/// The v2 record that replaces the v1 record of `kind` at `path`, which
/// Board checked with `code` and holds `body`, with the object it names and
/// its repository; or why migrate leaves it as it is.
fn rewrite(
    kind: Kind,
    path: &str,
    code: &Value,
    body: &Value,
) -> Result<(Object, Remote, Map<String, Value>), Unread> {
    let unread = |code: &str, why: String| Unread {
        path: path.to_owned(),
        code: code.to_owned(),
        why,
    };
    if let Value::String(code) = code {
        return Err(unread(
            code,
            format!("Board marks it degraded with {code}; run `board check {path}` and fix it"),
        ));
    }
    let record = (body.as_str()).and_then(|body| board_model::parse_json(body.as_bytes()).ok());
    let Some(Value::Object(record)) = record else {
        return Err(unread(
            "github::record::unreadable",
            "it does not read as a JSON object".to_owned(),
        ));
    };
    let text = |key: &str| record.get(key).and_then(Value::as_str);
    let (Some(owner), Some(repo), Some(number)) = (
        text("owner"),
        text("repo"),
        record.get("number").and_then(Value::as_u64),
    ) else {
        return Err(unread(
            "github::record::unreadable",
            "it lacks its owner, repo or number".to_owned(),
        ));
    };
    let object = Object {
        owner: owner.to_owned(),
        repo: repo.to_owned(),
        number,
    };
    if object.path(kind) != path {
        return Err(unread(
            "github::record::path_mismatch",
            format!(
                "it names {owner}/{repo}#{number}, whose record belongs at {}; move or remove it \
                 and run migrate again",
                object.path(kind)
            ),
        ));
    }
    let remote = object
        .remote()
        .map_err(|error| unread(&error.code, error.message))?;
    let mut rewritten = Map::new();
    rewritten.insert("$type".to_owned(), Value::from(kind.record_type()));
    rewritten.insert("repository".to_owned(), Value::from(remote.path().as_str()));
    rewritten.insert("number".to_owned(), Value::from(number));
    if let Some(title) = text("title") {
        rewritten.insert("title".to_owned(), Value::from(title));
    }
    Ok((object, remote, rewritten))
}

/// Each mounted board that holds one of the v1 records at `paths`, with
/// the command that migrates it there.
fn elsewhere(host: &dyn Host, paths: &[String]) -> Result<Vec<Elsewhere>, PluginError> {
    let asked: Vec<LogicalPath> = paths.iter().filter_map(|path| path.parse().ok()).collect();
    if asked.is_empty() {
        return Ok(Vec::new());
    }
    let answers = (host.refs(&asked, Absent::Refuse, &[]))
        .map_err(|error| PluginError::board_refused("github", "refs", &error.refusal()))?;
    let mut found: Vec<Elsewhere> = Vec::new();
    for (path, answer) in paths.iter().zip(answers) {
        let command = match answer {
            Ok(report) => format!(
                "board -C {} github migrate --apply",
                crate::hook::quoted(&report.location.board.repository.display())
            ),
            Err(_) => "board github migrate --apply, in the board that holds it".to_owned(),
        };
        match found.iter_mut().find(|each| each.command == command) {
            Some(each) => each.records += 1,
            None => found.push(Elsewhere {
                path: path.clone(),
                records: 1,
                command,
            }),
        }
    }
    Ok(found)
}
