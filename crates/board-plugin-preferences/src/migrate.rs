//! `migrate`: turns each untyped preference file of the board the call
//! opened into a `preferences/preference/v1` record, rewritten in the
//! layout `write` renders for the same preference on the file's own date.
//! The legacy `scope` becomes `when` or nothing, and the body keeps every
//! byte. A file holding a line that layout has no place for, such as a
//! comment, is refused with that line, and so is a body the layout would
//! change. Without `yes` it only lists what it
//! would write; with it, it writes every file in one bulk commit, or
//! nothing when any file is refused.

use board_model::{LogicalPath, Object};
use board_ops::{Bulk, Host, PluginError};
use board_plugin::shape::Record;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::records::{MOST_DESCRIPTION, PreferenceRecord};
use crate::session::{PERSONAL, board_name, personal};
use crate::store::{UNTYPED, read};
use crate::write::render;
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

/// Why `line` of a legacy frontmatter has no place in the standard
/// layout, or `None` when the layout carries it: a `key: value` line of a
/// legacy key whose value fits on the line and holds no comment.
///
/// The shape checks read lines, not YAML: they know only the shapes the
/// home script wrote, a key at the start of a line and a value on the same
/// line. The comment check asks Board's own reader: see [`commented`].
fn uncarried(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Some("is blank".to_owned());
    }
    if trimmed.starts_with('#') {
        return Some("is a comment".to_owned());
    }
    if line.starts_with([' ', '\t', '-']) {
        return Some("continues a value over more than one line".to_owned());
    }
    let Some((key, value)) = line.split_once(':') else {
        return Some("is not a key and its value".to_owned());
    };
    if !LEGACY.contains(&key) {
        return Some(format!("holds the key {key}, which a preference does not"));
    }
    let value = value.trim();
    if value.is_empty() || value.starts_with(['|', '>']) {
        return Some("starts a value that spans more than one line".to_owned());
    }
    commented(key, value).then(|| "ends in a comment".to_owned())
}

/// What Board's frontmatter reader reads `key: value` as, or `None` when
/// it does not parse.
fn reading(key: &str, value: &str) -> Option<Value> {
    let yaml = format!(
        "---\n$type: {}\n{key}: {value}\n---\n",
        PreferenceRecord::TYPE
    );
    let read = board_model::frontmatter(yaml.as_bytes()).ok()??;
    read.get(key).cloned()
}

/// Whether Board's reader drops text from `value` as a comment. YAML
/// starts a comment only at a `#` that opens the value or follows a space
/// or tab, so for each such `#` this reads the value cut just before it:
/// when the cut reads the same as the whole, the text from that `#` on
/// was dropped. A `#` inside a quoted or flow value leaves the cut
/// unparsable or reading differently, so it is kept.
fn commented(key: &str, value: &str) -> bool {
    let Some(whole) = reading(key, value) else {
        // A value that does not parse is refused by the parse that follows.
        return false;
    };
    value.char_indices().any(|(at, mark)| {
        mark == '#'
            && (at == 0 || value[..at].ends_with([' ', '\t']))
            && reading(key, &value[..at]).is_some_and(|cut| cut == whole)
    })
}

/// The file `text`, at `/preferences/<stem>.md` in the board named
/// `board` whose id is `id`, as a typed preference in the layout `write`
/// renders, with its legacy scope and the condition it becomes; or why it
/// cannot be one. A legacy scope names a board by the name the home script
/// gave it, and the record names it by its id.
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
            block = Some((&rest[..at], &rest[at + line.len()..]));
            break;
        }
        at += line.len();
    }
    let (yaml, body) = block.ok_or("its frontmatter has no closing ---")?;
    // The opening --- is line 1, so the frontmatter starts at line 2.
    for (index, line) in yaml.lines().enumerate() {
        if let Some(why) = uncarried(line) {
            return Err(format!(
                "line {}, `{line}`, {why}, and the standard layout has no place for it",
                index + 2
            ));
        }
    }
    let typed = format!("---\n$type: {}\n{yaml}---\n", PreferenceRecord::TYPE);
    let value = (board_model::frontmatter(typed.as_bytes()))
        .map_err(|error| format!("its frontmatter does not parse: {error}"))?
        .ok_or("its frontmatter does not parse")?;
    let mut fields = value
        .as_object()
        .ok_or("its frontmatter is not a mapping")?
        .clone();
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
    let scope = text_of("scope").ok_or("it has no scope")?.to_owned();
    let when = match (scope.as_str(), id) {
        ("all", _) => None,
        (named, Some(id)) if named == board => Some(json!({"board": [id]})),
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
    fields.remove("scope");
    if let Some(when) = when {
        fields.insert("when".to_owned(), when);
    }
    // `render` writes a blank line, the body's trimmed text and a newline,
    // so a body held otherwise would change; refuse it, so every file
    // written keeps its body byte for byte.
    if body != format!("\n{}\n", body.trim()) {
        return Err(
            "its body is not a blank line, its text and a final newline, so the standard \
             layout would change it"
                .to_owned(),
        );
    }
    let mut record = PreferenceRecord::deserialize(&Value::Object(fields))
        .map_err(|error| format!("it is no preference once rewritten: {error}"))?;
    record.description = record.description.trim().to_owned();
    let written = render(&record, body);
    let shown = match (&record.when, id) {
        (Some(_), Some(id)) => format!("when.board: [{id}]"),
        _ => "no when".to_owned(),
    };
    Ok((written, scope, shown))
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
