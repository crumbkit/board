//! What a review reads from GitHub before it sends anything: the pull
//! request's author, head, title and changed files, and the gh account's
//! login.

use board_ops::{Host, PluginError};
use serde_json::{Map, Value};

use crate::gh;

/// What to do when gh cannot read what a review needs.
const CHECK: &str = "check --number and `gh auth status`; nothing was sent";

/// A pull request as GitHub reports it just before the review is sent.
pub(crate) struct Pull {
    /// Its author's login.
    pub(crate) author: String,
    /// The full commit its branch is at.
    pub(crate) head: String,
    /// Its title, if any.
    pub(crate) title: Option<String>,
    /// How many files it changes, as GitHub counts them.
    pub(crate) changed_files: u64,
}

/// The string at `pointer` in `answer`, or none.
fn text(answer: &Map<String, Value>, pointer: &str) -> Option<String> {
    let answer = Value::Object(answer.clone());
    (answer.pointer(pointer).and_then(Value::as_str)).map(str::to_owned)
}

/// Pull request `number` of `repository`, or `github::gh::failed` when gh
/// cannot read it or its author, head or file count.
pub(crate) fn read(host: &dyn Host, repository: &str, number: u64) -> Result<Pull, PluginError> {
    let endpoint = format!("repos/{repository}/pulls/{number}");
    let Some(answer) = gh::api(host, &endpoint)? else {
        return Err(gh::failed(&endpoint, "found no such pull request", CHECK));
    };
    let author = text(&answer, "/user/login");
    let head = text(&answer, "/head/sha").map(|sha| sha.to_ascii_lowercase());
    let changed_files = answer.get("changed_files").and_then(Value::as_u64);
    let (Some(author), Some(head), Some(changed_files)) = (author, head, changed_files) else {
        return Err(gh::failed(
            &endpoint,
            "answered without the author, head or file count",
            CHECK,
        ));
    };
    let title = text(&answer, "/title").filter(|title| !title.is_empty());
    Ok(Pull {
        author,
        head,
        title,
        changed_files,
    })
}

/// The login of the account gh sends as.
pub(crate) fn login(host: &dyn Host) -> Result<String, PluginError> {
    let endpoint = "user";
    let login = gh::api(host, endpoint)?.and_then(|answer| text(&answer, "/login"));
    login.ok_or_else(|| gh::failed(endpoint, "answered without a login", CHECK))
}

/// Every file pull request `number` of `repository` changes, or none when
/// GitHub lists fewer than `pull.changed_files`, as it does past 3,000.
pub(crate) fn files(
    host: &dyn Host,
    repository: &str,
    number: u64,
    pull: &Pull,
) -> Result<Option<Vec<String>>, PluginError> {
    let endpoint = format!("repos/{repository}/pulls/{number}/files?per_page=100");
    let files = gh::lines(host, &endpoint, ".[].filename")?;
    let whole = u64::try_from(files.len()).is_ok_and(|count| count == pull.changed_files);
    Ok(whole.then_some(files))
}
