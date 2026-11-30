//! `for-path`: the controls that apply to one path.

use std::collections::{BTreeMap, BTreeSet};

use board_model::Code;
use board_ops::{Absent, Host, PluginError, RefsReport, literal, source_name};
use board_plugin::shape::{BoardPath, Prose};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::glob;
use crate::index::{self, Control, FILES};
use crate::logical;
use crate::records::{Checker, Kind, RULE_TYPES, ShowAt, rule_output_schema};

/// The controls that apply to this logical path.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    /// The file to list the controls of, by its logical path, such as /docs/README.md; ask about a new file by the path it will have.
    #[schemars(regex(pattern = "^/"), extend("format" = "board-path"))]
    path: String,
}

/// The controls that apply to the path, by the control's path.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ForPathOutput")]
pub(crate) struct Output {
    rules: Vec<Applying>,
    /// Each mount whose own rules Board could not read, coded as Board
    /// codes the mount; left out when it read every one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<index::Warning>,
}

/// A control that applies to the path asked about, and its rule, null when
/// it has none.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Applying {
    rule: String,
    requirement: String,
    purpose: String,
    #[schemars(schema_with = "rule_output_schema")]
    checker: Option<Checker>,
    kind: Kind,
    show: ShowAt,
    /// How to close an obligation; left out for a standing control.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>")]
    close: Option<String>,
    /// What left an obligation owed; left out when it names nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    owed_by: Option<String>,
    /// The repository's rule that this board rule hides, by its path; left
    /// out when it hides none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<BoardPath>")]
    shadows: Option<String>,
}

/// Each readable control whose `applies_to` reaches the path or whose
/// `paths` match it, by the control's path: the board's own, and those
/// that each mount holding the path holds itself, whose `paths` are read
/// from the mount's root. A board rule at `/rules/<mount name>/<rest>`
/// hides the mount's rule at `<mount>/rules/<rest>`, and names it in
/// `shadows`.
///
/// A pattern matches the file the path resolves to, through any link or
/// mount, as `check` does: by the display path Board gives it, whichever
/// path was asked. A path with nothing there yet, such as a file about to be
/// written, is matched as asked, where Board would place a file there. A
/// path beneath a file, where nothing can be, matches no pattern.
pub(crate) fn for_path(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input { path } = PluginError::read_input("rules", "for-path", input)?;
    let mut controls = index::controls(host)?;
    let asked = [logical(&path)?.to_string()];
    let read = index::Mounts {
        holding: &asked,
        beneath: &[],
        held: false,
    };
    let mut own = index::own(host, &read, &controls)?;
    let applying = applying(host, &path, &own.controls)?;
    own.merge_into(&mut controls);
    let controls = (applying.into_iter())
        .filter_map(|logical| {
            let control = controls.remove(&logical)?;
            Some(Applying {
                show: control.show(),
                kind: control.kind(),
                close: control.kind().close(&logical),
                owed_by: control.owed(),
                shadows: own.shadowed(&logical),
                rule: logical,
                requirement: control.requirement,
                purpose: control.purpose,
                checker: control.checker,
            })
        })
        .collect();
    let output = Output {
        rules: controls,
        warnings: own.warnings(),
    };
    Ok(serde_json::to_value(output).expect("Output holds only strings, numbers and lists"))
}

/// The logical paths of the records whose `applies_to` reaches `path` or
/// whose `paths` match it, matched as [`for_path`] says, with each of
/// `own`, the rules a mount holds, whose `paths` match it. A record that is
/// not a valid control is among them; the caller keeps only controls.
pub(crate) fn applying(
    host: &dyn Host,
    path: &str,
    own: &BTreeMap<String, Control>,
) -> Result<BTreeSet<String>, PluginError> {
    let asked = [logical(path)?];
    let refused = |error: &board_ops::RefsError| {
        PluginError::board_refused("rules", "refs", &error.refusal())
    };
    let answers = host
        .refs(&asked, Absent::Locate, &[])
        .map_err(|e| refused(&e))?;
    let [answer] = <[_; 1]>::try_from(answers).expect("refs answers each path it is asked once");
    let mut applying = BTreeSet::new();
    match answer {
        Ok(report) => {
            applying.extend(referencing(&report));
            applying.extend(matching(host, &report)?);
            if !own.is_empty() {
                let full = full_of(host, &report)?;
                applying.extend(matched_by(own, &full));
            }
        }
        // Only a path beneath a file names nothing, and nothing can be written there.
        Err(error) if error.code() == Code::PathNotFound => {}
        Err(error) => return Err(refused(&error)),
    }
    Ok(applying)
}

/// A file `refs` answered, as `for-paths` matches it with the files it
/// listed: the records whose `applies_to` reaches it, and the source and
/// path where it is or would be, with the display path a pattern matches
/// when no file is there yet.
pub(crate) struct Place {
    pub(crate) referencing: Vec<String>,
    pub(crate) source: String,
    pub(crate) path: String,
    pub(crate) display: String,
}

/// The file each of `paths` names, in order, from one `refs` call: none for
/// a path beneath a file, where nothing can be. No call is made for no
/// path.
pub(crate) fn places(host: &dyn Host, paths: &[&str]) -> Result<Vec<Option<Place>>, PluginError> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let asked: Vec<_> = (paths.iter())
        .map(|path| logical(path))
        .collect::<Result<_, _>>()?;
    let refused = |error: &board_ops::RefsError| {
        PluginError::board_refused("rules", "refs", &error.refusal())
    };
    let answers = host
        .refs(&asked, Absent::Locate, &[])
        .map_err(|e| refused(&e))?;
    (answers.into_iter())
        .map(|answer| match answer {
            Ok(report) => {
                let (source, path, display) = placed(&report);
                Ok(Some(Place {
                    referencing: referencing(&report).collect(),
                    path: path.to_owned(),
                    source,
                    display,
                }))
            }
            // Only a path beneath a file names nothing, and nothing can be written there.
            Err(error) if error.code() == Code::PathNotFound => Ok(None),
            Err(error) => Err(refused(&error)),
        })
        .collect()
}

/// The controls of `controls` one of whose `paths` matches `full`, a
/// display path without its leading `/`.
pub(crate) fn matched_by(controls: &BTreeMap<String, Control>, full: &str) -> Vec<String> {
    (controls.iter())
        .filter(|(_, control)| (control.paths.iter().flatten()).any(|glob| glob::glob(glob, full)))
        .map(|(logical, _)| logical.clone())
        .collect()
}

/// The records whose `applies_to` reaches the path `report` answers.
fn referencing(report: &RefsReport) -> impl Iterator<Item = String> + '_ {
    (report.to.iter())
        .filter(|incoming| {
            (incoming.pointers.iter()).any(|pointer| pointer.starts_with("/applies_to/"))
        })
        .filter_map(|incoming| Some(incoming.logical.as_ref()?.to_string()))
}

/// Where `report` places the file it answers, and the path a pattern
/// matches there when nothing is there yet: its display path without the
/// leading `/`.
fn placed(report: &RefsReport) -> (String, &str, String) {
    let source = source_name(&report.location.board.source);
    let (place, display) = match &report.missing {
        Some(missing) => (missing.path.as_str(), missing.display.to_string()),
        None => (report.location.path.as_str(), report.display.to_string()),
    };
    let display = display.strip_prefix('/').unwrap_or(&display).to_owned();
    (source, place, display)
}

/// The path a pattern matches for the file `report` resolves to, or, when
/// nothing is there yet, the path where a file would be (see [`FILES`]).
fn full_of(host: &dyn Host, report: &RefsReport) -> Result<String, PluginError> {
    let (source, place, display) = placed(report);
    let sql = format!(
        "WITH files AS {FILES} SELECT COALESCE(\
         (SELECT full FROM files WHERE source = {} AND path = {}), {})",
        literal(&source),
        literal(place),
        literal(&display),
    );
    let found: Vec<String> = index::first_strings(host, &sql)?;
    Ok(found.into_iter().next().unwrap_or(display))
}

/// The controls whose patterns match the file `report` resolves to, or,
/// when nothing is there yet, the path where a file would be. Only an
/// existing file has a row in `files`.
fn matching(host: &dyn Host, report: &RefsReport) -> Result<Vec<String>, PluginError> {
    let (source, place, display) = placed(report);
    let sql = format!(
        "WITH files AS {FILES} SELECT DISTINCT r.logical FROM records r, json_each(r.body, '$.paths') p \
         WHERE r.type IN {RULE_TYPES} AND r.source = 'worktree' AND COALESCE(\
         (SELECT full FROM files WHERE source = {} AND path = {}), {}) GLOB p.value",
        literal(&source),
        literal(place),
        literal(&display),
    );
    index::first_strings(host, &sql)
}
