//! What a plugin's check returns, as `check` and `plugin findings` list it
//! and the index keeps it (docs/plugins.md, Checks).

use board_model::{Code, LogicalPath};
use board_plugin::Manifest;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The most findings `check` lists from one plugin's check.
pub const MAX_FINDINGS: usize = 1000;
/// The most bytes a check's output may take as JSON, as a process plugin's
/// output may.
const MAX_OUTPUT: usize = 16 << 20;

/// One finding a plugin's check reported, or, when `failed`, why the check
/// gave none: its code is then Board's or the plugin's refusal, and its
/// path the plugin's manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    #[serde(skip)]
    pub plugin: String,
    pub code: String,
    pub path: String,
    pub says: String,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(skip)]
    pub failed: bool,
}

/// What the index keeps of one check: the findings it listed and how many
/// it dropped past [`MAX_FINDINGS`].
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Kept {
    pub(super) findings: Vec<Finding>,
    pub(super) dropped: usize,
}

/// A finding as a check returns it: `hint` may be left out.
#[derive(Deserialize)]
struct Returned {
    path: String,
    code: String,
    says: String,
    #[serde(default)]
    hint: Option<String>,
}

/// The findings in a check's `output` at or beneath `scope`, the first
/// [`MAX_FINDINGS`] of them and how many more there were, or why the output
/// is refused: past 16 MiB, not `{"findings": [...]}`, or with a finding,
/// in the scope or not, whose path is not a board path or whose code the
/// manifest does not list.
pub(super) fn findings(
    manifest: &Manifest,
    scope: Option<&LogicalPath>,
    output: &Value,
) -> Result<Kept, (Code, String)> {
    let bytes = serde_json::to_vec(output).map_or(0, |bytes| bytes.len());
    if bytes > MAX_OUTPUT {
        return Err((Code::PluginTooLarge, format!("{bytes} bytes, past 16 MiB")));
    }
    let bad = |says: String| (Code::PluginBadOutput, says);
    let Some(listed) = output.get("findings").and_then(Value::as_array) else {
        return Err(bad("no findings list".to_owned()));
    };
    let codes = &manifest.check.as_ref().expect("a check").codes;
    let (mut findings, mut dropped) = (Vec::new(), 0);
    for (at, item) in listed.iter().enumerate() {
        let returned = Returned::deserialize(item).map_err(|error| {
            bad(format!(
                "finding {at}, which is not a path, a code, what it says and a hint: {error}"
            ))
        })?;
        let Ok(path) = returned.path.parse::<LogicalPath>() else {
            return Err(bad(format!(
                "finding {at} at {:?}, which is not a board path such as /tasks/a",
                board_model::escaped(&returned.path)
            )));
        };
        if !codes.contains_key(&returned.code) {
            return Err(bad(format!(
                "finding {at} with the code {:?}, which its manifest's check does not list",
                board_model::escaped(&returned.code)
            )));
        }
        // The cap counts only what the scope holds, so findings outside it
        // never push out one inside it.
        if scope.is_some_and(|scope| !beneath(&path, scope)) {
            continue;
        }
        if findings.len() == MAX_FINDINGS {
            dropped += 1;
        } else {
            findings.push(Finding {
                plugin: String::new(),
                code: returned.code,
                path: returned.path,
                says: returned.says,
                hint: returned.hint,
                failed: false,
            });
        }
    }
    Ok(Kept { findings, dropped })
}

/// Whether `path` is `scope` or beneath it.
pub(super) fn beneath(path: &LogicalPath, scope: &LogicalPath) -> bool {
    let mut segments = path.segments();
    scope
        .segments()
        .all(|segment| segments.next() == Some(segment))
}
