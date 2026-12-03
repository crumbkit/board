//! The check that keeps an approval off a pull request that changes a file
//! a `signing-owner` rule names, since only the owner approves those.

use board_model::Refusal;
use board_ops::PluginError;
use board_plugin::Target;
use serde_json::{Map, Value, json};

use crate::send::Origin;

/// The last segment of the path of every rule this check honours.
const RULE: &str = "signing-owner";
/// The most files one `rules.for-paths` call names.
const BATCH: usize = 100;
/// What a refusal says to do instead.
const INSTEAD: &str = "post it as `--verdict comment` or `request-changes`; the owner approves \
    this pull request by hand";

/// Nothing when no file of `files` falls under a `signing-owner` rule in
/// the personal board, read through the checkout's mount; otherwise
/// `github::review::signing_owner`, which it also gives when the mount or
/// the file list is not known, or the rules cannot be read.
pub(crate) fn check(place: &Origin<'_>, files: Option<&[String]>) -> Result<(), PluginError> {
    let Some(mount) = place.mount.as_deref() else {
        return Err(refused(
            "the personal board mounts this checkout at no one place, so Board cannot tell \
             whether the pull request changes a file only the owner may approve",
            Map::new(),
        ));
    };
    let Some(files) = files else {
        return Err(refused(
            "GitHub listed fewer files than the pull request changes, so Board cannot tell \
             whether it changes a file only the owner may approve",
            Map::new(),
        ));
    };
    let target: Target = "rules.for-paths"
        .parse()
        .expect("rules.for-paths is <plugin>.<capability>");
    let (mut owned, mut rules) = (Vec::new(), Vec::new());
    for batch in files.chunks(BATCH) {
        let paths: Vec<String> = (batch.iter())
            .map(|file| format!("{mount}/{}", literal(file)))
            .collect();
        let report = (place.personal.call(&target, &json!({"paths": paths})))
            .map_err(|refusal| unread(&refusal))?;
        let listed = report.output.get("rules").and_then(Value::as_array);
        for applying in listed.into_iter().flatten() {
            let rule = applying.get("rule").and_then(Value::as_str).unwrap_or("");
            if rule.rsplit('/').next() != Some(RULE) {
                continue;
            }
            rules.push(rule.to_owned());
            let matched = applying.get("matched").and_then(Value::as_array);
            for path in matched.into_iter().flatten().filter_map(Value::as_str) {
                if let Some(index) = paths.iter().position(|asked| asked == path) {
                    owned.push(batch[index].clone());
                }
            }
        }
    }
    if rules.is_empty() {
        return Ok(());
    }
    owned.sort();
    owned.dedup();
    rules.sort();
    rules.dedup();
    let mut fields = Map::new();
    fields.insert("files".to_owned(), json!(owned));
    fields.insert("rules".to_owned(), json!(rules));
    Err(refused(
        &format!(
            "the pull request changes {}, which {} names, and only the owner approves such a \
             change",
            owned.join(", "),
            rules.join(", ")
        ),
        fields,
    ))
}

/// `file` as a GLOB pattern that matches only itself, since
/// `rules.for-paths` reads `*`, `?` and `[` as pattern characters.
fn literal(file: &str) -> String {
    file.chars()
        .map(|character| match character {
            '[' | '*' | '?' => format!("[{character}]"),
            other => other.to_string(),
        })
        .collect()
}

/// `github::review::signing_owner`, saying `why` and naming `fields`.
fn refused(why: &str, fields: Map<String, Value>) -> PluginError {
    PluginError {
        code: "github::review::signing_owner".to_owned(),
        message: format!("this approval is refused: {why}; nothing was sent"),
        fields,
        hint: Some(INSTEAD.to_owned()),
    }
}

/// `github::review::signing_owner` when `rules.for-paths` refused, with
/// Board's code in `fields.code`.
fn unread(refusal: &Refusal) -> PluginError {
    let mut fields = Map::new();
    fields.insert("code".to_owned(), Value::from(refusal.code.as_str()));
    refused(
        &format!(
            "Board could not read the rules on the pull request's files: {}",
            refusal.message
        ),
        fields,
    )
}
