//! What `add` says about where it wrote a task: the remote its repo
//! pushes to, whether the call pushed it off this Mac, and one sentence
//! that says both; and the commands its routing refusals give.

use std::path::Path;

use board_model::{Refusal, shown_remote};
use board_ops::{Host, Limit, Origin, PluginError};
use board_repos::{Listed, Repo, covering};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};

use super::Written;
use crate::{PLUGIN, hinted};

/// What a hint's command gives `--reason`, for the reader to fill in.
const REASON: &str = "'<why it belongs with this board>'";
/// What each routing hint ends with: its commands carry only the title.
const OTHER_FLAGS: &str = ", with the call's other flags";

/// The task as `add` left it, with where it went. `about` says in one
/// sentence which repo holds the task and whether it left this Mac.
/// `remote` is the remote, owner/name for GitHub, that the task's repo
/// pushes to, null for the board's own tree. `leaves_this_mac` is true
/// when this call pushed the task to that remote; it cannot see a later
/// push by anything else.
#[derive(Debug, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub(crate) struct Added {
    pub(crate) about: String,
    #[serde(flatten)]
    pub(crate) written: Written,
    pub(crate) remote: Option<String>,
    pub(crate) leaves_this_mac: bool,
}

/// How `add` came to its repo: named with `--repo`, or routed by the
/// remote it was given, if any.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Route<'a> {
    Named,
    Routed(Option<&'a str>),
}

/// `written` with where it went, `reason` printed in its sentence.
pub(crate) fn added(
    host: &dyn Host,
    repo: &Repo,
    written: Written,
    route: Route<'_>,
    reason: Option<&str>,
) -> Added {
    let remote = repo
        .clone
        .as_deref()
        .and_then(|clone| pushes_to(host, clone));
    let unpushed = written.unpushed.as_deref();
    let about = said(
        &written.path,
        &repo.root,
        (remote.as_deref(), unpushed),
        route,
        reason,
    );
    Added {
        about,
        leaves_this_mac: repo.clone.is_some() && unpushed.is_none(),
        written,
        remote,
    }
}

/// The remote the clone at `clone` pushes to, as it may be shown.
fn pushes_to(host: &dyn Host, clone: &str) -> Option<String> {
    match host.clone_origin(Path::new(clone)) {
        Origin::Url(url) => Some(shown_remote(&url)),
        Origin::Outside | Origin::Unread(_) => None,
    }
}

/// The sentence that says where the task at `path` went: to `repo`,
/// pushed to `remote` unless `unpushed` gives the push's code, or to the
/// board's own tree, which `add` never pushes.
pub(crate) fn said(
    path: &str,
    repo: &str,
    (remote, unpushed): (Option<&str>, Option<&str>),
    route: Route<'_>,
    reason: Option<&str>,
) -> String {
    let mut said = match (repo, unpushed) {
        ("/", _) => {
            let why = match route {
                Route::Named => String::new(),
                Route::Routed(remote) => {
                    let covered = remote.map_or_else(
                        || "the call gave no git remote".to_owned(),
                        |remote| format!("no notes repo covers {}", shown_remote(remote)),
                    );
                    format!(", because {covered} and the board lists no personal notes repo")
                }
            };
            format!(
                "Wrote {path} to this board's own tree{why}. tasks add does not push it, so it \
                 stays on this Mac unless something else pushes this board."
            )
        }
        (_, None) => format!(
            "Wrote {path} to {repo} and pushed it to {}.",
            remote.unwrap_or("its remote")
        ),
        (_, Some(code)) => format!(
            "Wrote {path} to {repo}, but the push failed with {code}, so the task is only on this \
             Mac until the next sync."
        ),
    };
    if let Some(reason) = reason.filter(|_| repo == "/") {
        let reason = reason.trim().trim_end_matches('.');
        said.extend([" The reason given: ", reason, "."]);
    }
    said
}

/// The command that adds the task titled `title` to `repo` in the board
/// `board` names, with a reason to fill in when `reason`. The title is
/// given with `=`, so one that starts with `-` is not read as a flag.
pub(crate) fn command(board: &str, title: &str, repo: &str, reason: bool) -> String {
    let mut command = format!("{board} tasks add --title={} --repo {repo}", quote(title));
    if reason {
        command.extend([" --reason ", REASON]);
    }
    command
}

/// `board -C <root>` for the board this call runs in, so a hint's command
/// opens it from any directory; `board` when its root is not known.
fn board_of(host: &dyn Host) -> String {
    let sql = "SELECT repository FROM sources WHERE source = 'worktree'";
    let report = host.query(sql, Limit::ALL).ok();
    (report.as_ref())
        .and_then(|report| report.rows.first())
        .and_then(|row| row.first())
        .and_then(Value::as_str)
        .map_or_else(
            || "board".to_owned(),
            |root| format!("board -C {}", quote(root)),
        )
}

/// `text` quoted for a POSIX shell, as Python's `shlex.quote` quotes it.
fn quote(text: &str) -> String {
    let safe =
        |character: char| character.is_ascii_alphanumeric() || "@%+=:,./-_".contains(character);
    if !text.is_empty() && text.chars().all(safe) {
        return text.to_owned();
    }
    format!("'{}'", text.replace('\'', "'\"'\"'"))
}

/// The board's one personal notes repo, with the remote it pushes to.
fn personal(host: &dyn Host, found: &[Listed]) -> Option<(String, Option<String>)> {
    let (_, personal) = covering(PLUGIN, found, None).ok()?;
    let [root] = personal.as_slice() else {
        return None;
    };
    let clone = (found.iter())
        .find(|listed| &listed.root == root)?
        .clone
        .as_deref();
    Some((root.clone(), clone.and_then(|clone| pushes_to(host, clone))))
}

/// `, which pushes to <remote>`, when the remote is known.
fn pushing(remote: Option<&str>) -> String {
    remote.map_or_else(String::new, |remote| format!(", which pushes to {remote}"))
}

/// The ways to file the task titled `title` other than by routing: the
/// personal notes repo first, when the board has one, then `/` with a
/// reason.
fn ways(board: &str, personal: Option<&(String, Option<String>)>, title: &str) -> Vec<String> {
    let mut ways = Vec::new();
    if let Some((root, remote)) = personal {
        ways.push(format!(
            "`{}` to file it in the personal notes repo{}",
            command(board, title, root, false),
            pushing(remote.as_deref())
        ));
    }
    ways.push(format!(
        "`{}` to keep it in this board's own tree, where it stays on this Mac",
        command(board, title, "/", true)
    ));
    ways
}

/// The hint of `tasks::repo::origin_unread` for the task titled `title`.
pub(crate) fn unread_hint(host: &dyn Host, found: &[Listed], title: &str) -> String {
    let mut ways = ways(&board_of(host), personal(host, found).as_ref(), title);
    ways.push("`--remote <owner/name>` for the repository it belongs to".to_owned());
    format!("run it again as {}{OTHER_FLAGS}", ways.join(", or "))
}

/// The hint of `tasks::repo::ambiguous`: a command for each candidate.
pub(crate) fn ambiguous_hint(host: &dyn Host, candidates: &[String], title: &str) -> String {
    let board = board_of(host);
    let commands: Vec<String> = (candidates.iter())
        .map(|candidate| format!("`{}`", command(&board, title, candidate, false)))
        .collect();
    format!("run one of {}{OTHER_FLAGS}", commands.join(" or "))
}

/// The refusal of `--repo /` given without a reason, naming the
/// personal notes repo and its remote when the board has one.
pub(crate) fn reason_needed(host: &dyn Host, found: &[Listed], title: &str) -> PluginError {
    let personal = personal(host, found);
    let elsewhere = personal
        .as_ref()
        .map_or_else(String::new, |(root, remote)| {
            format!(
                ", or file it in the personal notes repo {root}{}",
                pushing(remote.as_deref())
            )
        });
    let why = format!(
        "--repo / writes the task to this board's own tree, which tasks add never pushes, so it \
         stays on this Mac; give --reason to say why it belongs with this board{elsewhere}"
    );
    let ways = ways(&board_of(host), personal.as_ref(), title);
    let hint = format!("run {}{OTHER_FLAGS}", ways.join(", or "));
    let (root, remote) = personal.unzip();
    hinted(
        "tasks::repo::reason_needed",
        why,
        [
            ("personal", json!(root)),
            ("remote", json!(remote.flatten())),
        ],
        &hint,
    )
}

/// The refusal of `--stands-for` on a task for `repo`, a notes repo: a
/// stand-in task lives in the board's own tree, beside the foreign
/// reference it names.
pub(crate) fn not_local(repo: &str) -> PluginError {
    hinted(
        "tasks::stands_for::not_local",
        format!(
            "a task that stands for another board's task lives in this board's own tree, beside \
             its foreign reference in /foreign/, so it cannot be written to {repo}"
        ),
        [("repo", json!(repo))],
        "run it again without --repo, or with --repo /",
    )
}

/// Writes, with `foreign.add`, a foreign reference titled `title` to the
/// record at `target` in a mounted board, or finds the one there is, and
/// gives its path. A refusal of `foreign.add` is
/// `tasks::stands_for::refused`, with its code in `fields.code`; any other
/// refusal of the call is `tasks::board::refused`.
pub(crate) fn stand_in(host: &dyn Host, title: &str, target: &str) -> Result<String, PluginError> {
    let call: board_plugin::Target = "foreign.add"
        .parse()
        .expect("foreign.add is <plugin>.<capability>");
    let report = (host.call(&call, &json!({"title": title, "target": target})))
        .map_err(|refusal| passed_on(&refusal))?;
    (report.output.get("path").and_then(Value::as_str))
        .map(str::to_owned)
        .ok_or_else(|| {
            hinted(
                "tasks::foreign::bad_output",
                format!("foreign.add gave no path for {target}"),
                [("target", json!(target))],
                "run `board foreign list` to see the foreign references there are",
            )
        })
}

/// `refusal` as this call's own. Board admits only a plugin's own codes
/// from it, so the foreign plugin's refusal is `tasks::stands_for::refused`
/// with its message and hint, and its code in `fields.code`; Board's own
/// refusal of the call is `tasks::board::refused`.
fn passed_on(refusal: &Refusal) -> PluginError {
    let code = refusal.code.as_str();
    if !code.starts_with("foreign::") {
        return PluginError::board_refused(PLUGIN, "call foreign.add", refusal);
    }
    let mut fields = refusal.fields.clone();
    for added in ["plugin", "stderr"] {
        fields.remove(added);
    }
    if let Some(cause) = fields.remove("code") {
        fields.insert("cause".to_owned(), cause);
    }
    fields.insert("code".to_owned(), json!(code));
    PluginError {
        code: "tasks::stands_for::refused".to_owned(),
        message: format!(
            "foreign.add refused the task's foreign reference: {}",
            refusal.message
        ),
        fields,
        hint: refusal.hint.clone(),
    }
}

#[cfg(test)]
mod tests;

/// The refusal of `add --kind project`: a project is a
/// `projects/project/v1` record, which `board projects new` writes.
pub(crate) fn project_kind(title: &str) -> PluginError {
    hinted(
        "tasks::add::project_kind",
        format!(
            "a project is a projects/project/v1 record, not a task, so tasks add does not write \
             {title:?} as one; nothing was written"
        ),
        [("title", json!(title))],
        "write the project with `board projects new --name <slug> --title '<title>'`, or leave \
         out --kind for a task",
    )
}
