//! The boundary in the personal board, which checks a comment before
//! `post` sends it to GitHub and records where it went, as the github
//! plugin's sending actions do.

use board_model::Refusal;
use board_ops::{Elsewhere, Host, PluginError};
use board_plugin::Target;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::{PLUGIN, refused};

/// The action a crossing names for a review comment: the github plugin's
/// `comment` action, so a boundary that lists `github.*` or
/// `github.comment` checks review comments as it checks other comments.
pub(crate) const ACTION: &str = "github.comment";
/// The part that holds the comment, as the github plugin's `comment` names
/// it, so a boundary's checks on comments cover both.
pub(crate) const PART: &str = "comment.body";
/// The fields Board adds to a plugin's refusal, which it adds again to the
/// refusal this plugin passes on.
const ADDED: [&str; 2] = ["plugin", "stderr"];

/// What `post` reads of a passing check.
#[derive(Debug, Deserialize)]
struct Passed {
    digest: String,
}

/// The personal board, which holds the boundaries and the crossings.
pub(crate) fn personal(host: &dyn Host) -> Result<Box<dyn Host + '_>, PluginError> {
    (host.board(&Elsewhere::Personal)).map_err(|refusal| refused("--personal", &refusal))
}

/// The destination the boundary matches for the pull request `pr`, such as
/// github:octo/widgets for `https://github.com/Octo/Widgets/pull/7`, in lower
/// case as the github plugin names it.
pub(crate) fn destination(pr: &str) -> String {
    let repository = (pr.strip_prefix("https://github.com/"))
        .and_then(|rest| rest.split_once("/pull/"))
        .map_or(pr, |(repository, _)| repository);
    format!("github:{}", repository.to_lowercase())
}

/// The digest of the crossing that let `text` through to `pr`, or the
/// boundary's refusal as `review::boundary::refused`.
pub(crate) fn check(personal: &dyn Host, pr: &str, text: &str) -> Result<String, PluginError> {
    let input = json!({"action": ACTION, "to": destination(pr), "parts": {PART: text}});
    let output = call(personal, "check", &input).map_err(|refusal| passed_on(&refusal))?;
    let passed = Passed::deserialize(&output).map_err(|error| PluginError {
        code: "review::boundary::unreadable".to_owned(),
        message: format!("boundary.check gave output this plugin cannot read: {error}"),
        fields: Map::new(),
        hint: Some("update Board so its review and boundary plugins agree".to_owned()),
    })?;
    Ok(passed.digest)
}

/// Records `url`, the comment gh posted, on the crossing of `digest`.
pub(crate) fn record(personal: &dyn Host, digest: &str, url: &str) -> Result<(), PluginError> {
    let input = json!({"digest": digest, "result": url});
    call(personal, "record", &input)
        .map(|_| ())
        .map_err(|refusal| refused("--personal call boundary.record", &refusal))
}

/// Runs `boundary.<capability>` in the personal board with `input`.
fn call(personal: &dyn Host, capability: &str, input: &Value) -> Result<Value, Box<Refusal>> {
    let target: Target = format!("boundary.{capability}")
        .parse()
        .expect("boundary.<capability> is <plugin>.<capability>");
    personal.call(&target, input).map(|report| report.output)
}

/// The boundary's refusal as this plugin's own: its message, fields and
/// hint, with the boundary's code in `code` and any code it carried in
/// `cause`. Any other refusal is `review::board::refused`.
fn passed_on(refusal: &Refusal) -> PluginError {
    let code = refusal.code.as_str();
    if !code.starts_with("boundary::") {
        return refused("--personal call boundary.check", refusal);
    }
    let mut fields = refusal.fields.clone();
    for added in ADDED {
        fields.remove(added);
    }
    if let Some(cause) = fields.remove("code") {
        fields.insert("cause".to_owned(), cause);
    }
    fields.insert("code".to_owned(), Value::from(code));
    PluginError {
        code: format!("{PLUGIN}::boundary::refused"),
        message: format!(
            "{}; the comment was not posted",
            refusal.message.trim_end_matches('.')
        ),
        fields,
        hint: refusal.hint.clone(),
    }
}
