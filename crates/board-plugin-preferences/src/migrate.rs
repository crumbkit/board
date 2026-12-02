//! `migrate`: turns each untyped preference file of the board the call
//! opened into a `preferences/preference/v1` record. It adds `$type` as the
//! frontmatter's first line and replaces the legacy `scope` line, and keeps
//! every other byte. Without `yes` it only lists what it would write; with
//! it, it writes every file in one bulk commit, or nothing when any file
//! is refused.

use board_model::{ID_KEY, LogicalPath, Object};
use board_ops::{Bulk, Host, PluginError};
use board_plugin::shape::Record;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::records::{MOST_DESCRIPTION, PreferenceRecord};
use crate::session::{PERSONAL, board_name, personal};
use crate::store::{UNTYPED, read};
use crate::{refusal, refused};

/// The reason the migration's commit gives in its `Board-Bulk:` trailer.
const BULK: &str = "migrate preferences to preferences/preference/v1";

/// The frontmatter keys a legacy preference may hold.
const LEGACY: [&str; 6] = ["name", "description", "scope", "date", "priority", "roles"];

/// Whether to write.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "MigrateInput")]
pub(crate) struct Input {
    /// Write every file in one commit; without it nothing is written.
    #[serde(default)]
    yes: bool,
}

/// One file the migration rewrites, and the condition its scope becomes.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Rewritten {
    path: String,
    scope: String,
    becomes: String,
}

/// One file the migration cannot rewrite, and why.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Refused {
    path: String,
    why: String,
}

/// The board migrated, whether the files were written, each file and what
/// it becomes, each file refused, how many were typed already, and the
/// other files that are not typed preferences, which it leaves.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "MigrateOutput")]
pub(crate) struct Output {
    board: String,
    applied: bool,
    files: Vec<Rewritten>,
    refused: Vec<Refused>,
    typed: usize,
    left: Vec<crate::store::Skipped>,
}

/// The file `text`, at `/preferences/<stem>.md` in the board named
/// `board` whose id is `id`, as a typed preference, with its legacy scope
/// and the condition it becomes; or why it cannot be one. A legacy scope
/// names a board by the name the home script gave it, and the record
/// names it by its id.
pub(crate) fn migrated(
    text: &str,
    stem: &str,
    board: &str,
    id: Option<&str>,
) -> Result<(String, String, String), String> {
    let rest = text.strip_prefix("---\n").ok_or("it has no frontmatter")?;
    let mut at = 0;
    let mut block = None;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            block = Some((&rest[..at], &rest[at..]));
            break;
        }
        at += line.len();
    }
    let (yaml, after) = block.ok_or("its frontmatter has no closing ---")?;
    let typed = format!("---\n$type: {}\n{yaml}---\n", PreferenceRecord::TYPE);
    let value = (board_model::frontmatter(typed.as_bytes()))
        .map_err(|error| format!("its frontmatter does not parse: {error}"))?
        .ok_or("its frontmatter does not parse")?;
    let fields = value
        .as_object()
        .ok_or("its frontmatter is not a mapping")?;
    if let Some(key) = fields
        .keys()
        .find(|key| *key != "$type" && *key != ID_KEY && !LEGACY.contains(&key.as_str()))
    {
        return Err(format!(
            "its frontmatter holds {key}, which a preference does not"
        ));
    }
    let text_of = |key: &str| fields.get(key).and_then(Value::as_str);
    let name = text_of("name").ok_or("it has no name")?;
    if name != stem {
        return Err(format!("its name {name} is not its file's name {stem}"));
    }
    let description = text_of("description").ok_or("it has no description")?;
    if description.contains('\n') {
        return Err("its description is more than one line".to_owned());
    }
    if description.chars().count() > MOST_DESCRIPTION {
        return Err(format!(
            "its description is over {MOST_DESCRIPTION} characters"
        ));
    }
    if text_of("date").is_none() {
        return Err("it has no date".to_owned());
    }
    let scope = text_of("scope").ok_or("it has no scope")?;
    let becomes = match (scope, id) {
        ("all", _) => String::new(),
        (named, Some(id)) if named == board => format!("when:\n  board: [{id}]\n"),
        (named, None) if named == board => {
            return Err(format!(
                "its scope {named} names this board, which holds no board id to name in \
                 when.board; run `board id show --apply` to give it one"
            ));
        }
        (other, _) => {
            return Err(format!(
                "its scope {other} is neither all nor this board's name, {board}"
            ));
        }
    };
    let mut lines = format!("$type: {}\n", PreferenceRecord::TYPE);
    let mut replaced = false;
    for line in yaml.split_inclusive('\n') {
        if !replaced && line.starts_with("scope:") {
            lines.push_str(&becomes);
            replaced = true;
        } else {
            lines.push_str(line);
        }
    }
    let written = format!("---\n{lines}{after}");
    let mut check = (board_model::frontmatter(written.as_bytes()))
        .map_err(|error| format!("it does not parse once rewritten: {error}"))?
        .ok_or("it does not parse once rewritten")?;
    if let Some(object) = check.as_object_mut() {
        object.remove(ID_KEY);
    }
    PreferenceRecord::deserialize(&check)
        .map_err(|error| format!("it is no preference once rewritten: {error}"))?;
    let shown = match id {
        Some(id) if !becomes.is_empty() => format!("when.board: [{id}]"),
        _ => "no when".to_owned(),
    };
    Ok((written, scope.to_owned(), shown))
}

pub(crate) fn migrate(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let asked: Input = PluginError::read_input("preferences", "migrate", input)?;
    let board = match personal(host) {
        Ok(None) => PERSONAL.to_owned(),
        Ok(Some(_)) | Err(_) => board_name(host.board_root()),
    };
    let id = host.board_id().map(|id| id.as_str().to_owned());
    let store = read(host, &board)?;
    let (untyped, left): (Vec<_>, Vec<_>) =
        (store.skipped.iter()).partition(|(row, _)| row.code == UNTYPED);
    // Each file keeps its own read: a path that does not parse is
    // refused here, and the rest are read in order.
    let (mut files, mut refusals, mut lines) = (Vec::new(), Vec::new(), Vec::new());
    let mut readable = Vec::new();
    let mut paths: Vec<LogicalPath> = Vec::new();
    for one in &untyped {
        match one.0.path.parse() {
            Ok(path) => {
                paths.push(path);
                readable.push(*one);
            }
            Err(_) => refusals.push(Refused {
                path: one.0.path.clone(),
                why: "its path is not a logical path Board reads".to_owned(),
            }),
        }
    }
    let read = (host.get_each(&paths)).map_err(|error| refused("get", &error.refusal("get")))?;
    for ((row, blob), got) in readable.into_iter().zip(read) {
        let stem = (row.path.rsplit('/').next())
            .and_then(|file| file.strip_suffix(".md"))
            .unwrap_or_default();
        let text = match got {
            Ok(report) if matches!(report.location.object, Object::Blob(_)) => {
                String::from_utf8(report.bytes).map_err(|_| "it is not UTF-8".to_owned())
            }
            Ok(_) => Err("it is not a file".to_owned()),
            Err(error) => Err(error.refusal("get").message),
        };
        let line = (text.and_then(|text| migrated(&text, stem, &board, id.as_deref()))).and_then(
            |(written, scope, becomes)| {
                let line = json!({"path": row.path, "expect": blob, "text": written});
                // Board's own check of the line, as --yes would put it.
                (host.check(std::slice::from_ref(&line)))
                    .map_err(|error| format!("Board refuses it: {}", error.refusal().message))?;
                Ok((line, scope, becomes))
            },
        );
        match line {
            Ok((line, scope, becomes)) => {
                lines.push(line);
                files.push(Rewritten {
                    path: row.path.clone(),
                    scope,
                    becomes,
                });
            }
            Err(why) => refusals.push(Refused {
                path: row.path.clone(),
                why,
            }),
        }
    }
    let applied = asked.yes && refusals.is_empty() && !lines.is_empty();
    if asked.yes && !refusals.is_empty() {
        let paths: Vec<&str> = refusals
            .iter()
            .map(|refused| refused.path.as_str())
            .collect();
        let mut refused = refusal(
            "preferences::migrate::refused",
            format!(
                "{} of the files cannot be migrated, so nothing was written: {}",
                refusals.len(),
                (refusals.iter())
                    .map(|one| format!("{}: {}", one.path, one.why))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
            &[],
        );
        refused.fields.insert("paths".to_owned(), json!(paths));
        refused.hint = Some(
            "fix each file, then run `board preferences migrate` again to see the dry run"
                .to_owned(),
        );
        return Err(refused);
    }
    if applied {
        let bulk = Bulk::new(BULK).map_err(|error| refused("put", &error.refusal()))?;
        (host.put_bulk(&lines, &bulk)).map_err(|error| refused("put", &error.refusal()))?;
    }
    let output = Output {
        board,
        applied,
        files,
        refused: refusals,
        typed: store.held.len(),
        left: left.into_iter().map(|(row, _)| row.clone()).collect(),
    };
    Ok(serde_json::to_value(output).expect("the output is plain data"))
}
