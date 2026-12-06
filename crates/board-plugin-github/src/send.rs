//! The actions that send content to GitHub. Board checks no boundary
//! here; the owner's pre-push hook and gh wrapper do, when installed
//! (plugins/boundary/SKILL.md).

use std::path::PathBuf;

use board_ops::{Elsewhere, Host, PluginError};
use board_plugin::shape::Repository;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::aimed::{self, Aim};
use crate::attach::{attach, mount};
use crate::gh;
use crate::git;
use crate::objects::{Kind, Object, write};
use crate::remote;

/// Where a call sends from and to: the personal board, the checkout's root,
/// its GitHub repository, and its mount in the personal board, if any.
pub(crate) struct Origin<'a> {
    host: &'a dyn Host,
    pub(crate) personal: Box<dyn Host + 'a>,
    pub(crate) top: PathBuf,
    pub(crate) owner: String,
    pub(crate) repo: String,
    pub(crate) mount: Option<String>,
}

impl Origin<'_> {
    /// The repository as gh names it, such as octo/widgets.
    pub(crate) fn repository(&self) -> String {
        format!("{}/{}", self.owner, self.repo)
    }

    /// Number `number` in the checkout's repository.
    fn object(&self, number: u64) -> Object {
        Object {
            owner: self.owner.clone(),
            repo: self.repo.clone(),
            number,
        }
    }
}

/// The checkout Board was started in, its GitHub repository and its mount
/// in the personal board.
pub(crate) fn origin(host: &dyn Host) -> Result<Origin<'_>, PluginError> {
    origin_at(host, git::top(host)?)
}

/// [`origin`] for the checkout whose root is `top`.
fn origin_at(host: &dyn Host, top: PathBuf) -> Result<Origin<'_>, PluginError> {
    let (owner, repo) = remote::repository(host, &top)?;
    let personal = personal(host)?;
    let mount = mount(&*personal, &top)?;
    Ok(Origin {
        host,
        personal,
        top,
        owner,
        repo,
        mount,
    })
}

/// The personal board, which merge reads a change's gate and the mount
/// from, or `github::board::refused` when none is named or it cannot be
/// opened.
fn personal(host: &dyn Host) -> Result<Box<dyn Host + '_>, PluginError> {
    host.board(&Elsewhere::Personal)
        .map_err(|refusal| PluginError::board_refused("github", "--personal", &refusal))
}

/// What GitHub returned for what was sent.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "SentOutput")]
pub(crate) struct Delivered {
    pub(crate) sent: String,
}

/// The branch pushed and the commits sent, oldest first; `sent` is git's
/// line for the branch.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PushOutput")]
pub(crate) struct Pushed {
    sent: String,
    branch: String,
    commits: Vec<String>,
}

/// The pushed branch and the pull request opened from it; `sent` is its URL
/// and `path` its record. `change` is the change the pull request was
/// attached to, or `change_note` says why it was attached to none.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PrCreateOutput")]
pub(crate) struct Opened {
    sent: String,
    branch: String,
    commits: Vec<String>,
    number: u64,
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    change: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    change_note: Option<String>,
}

/// The issue opened; `sent` is its URL and `path` its record.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "IssueCreateOutput")]
pub(crate) struct Filed {
    sent: String,
    number: u64,
    path: String,
}

/// What a push left: the branch, the commits and git's line.
struct Push {
    branch: String,
    commits: Vec<String>,
    line: String,
}

/// The checkout Board was started in and the branch it is on, read before
/// the personal board is opened, so a detached HEAD is
/// `github::checkout::detached` whatever the personal board's state.
fn branched(host: &dyn Host) -> Result<(Origin<'_>, String, String), PluginError> {
    let top = git::top(host)?;
    let (branch, head) = git::branch(host, &top)?;
    Ok((origin_at(host, top)?, branch, head))
}

/// Pushes `head` to `branch` on origin and makes it the branch's upstream.
/// `pr_create` says what was left undone when tracking fails after the
/// push.
fn pushed(
    place: &Origin<'_>,
    branch: String,
    head: &str,
    pr_create: bool,
) -> Result<Push, PluginError> {
    let (host, top) = (place.host, &place.top);
    let have = git::advertised(host, top, "origin")?;
    let commits = git::outgoing(host, top, head, &have)?;
    let line = git::push(host, top, &branch, head)?;
    git::track(host, top, &branch).map_err(|error| {
        let lead = if pr_create {
            format!(
                "{head} was pushed to {branch} on origin, but the pull request was not opened; \
                 run pr-create again to open it"
            )
        } else {
            format!("{head} was already pushed to {branch} on origin, so do not push it again")
        };
        after_sent(&lead, &line, error)
    })?;
    Ok(Push {
        branch,
        commits,
        line,
    })
}

/// Push the branch checked out to origin.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PushInput")]
pub(crate) struct PushInput {}

/// Pushes the branch checked out.
pub(crate) fn push(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let PushInput {} = PluginError::read_input("github", "push", input)?;
    let (place, branch, head) = branched(host)?;
    let Push {
        branch,
        commits,
        line,
    } = pushed(&place, branch, &head, false)?;
    Ok(output(&Pushed {
        sent: line,
        branch,
        commits,
    }))
}

/// Push the branch checked out and open a pull request from it.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PrCreateInput")]
pub(crate) struct PrCreateInput {
    /// The pull request's title.
    #[schemars(length(min = 1))]
    title: String,
    /// The pull request's body, in Markdown.
    body: String,
    /// The branch to merge into; GitHub's default branch when left out.
    #[schemars(length(min = 1))]
    base: Option<String>,
    /// Whether to open it as a draft.
    draft: Option<bool>,
    /// The change in the board this command runs in to attach the pull
    /// request to, such as /changes/lever. Left out, it is the open change
    /// on the checkout's mount named after the branch, if there is one.
    #[schemars(regex(pattern = "^/changes/"))]
    change: Option<String>,
}

/// Pushes the branch and opens a pull request from it, then attaches it to
/// its change.
pub(crate) fn pr_create(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let PrCreateInput {
        title,
        body,
        base,
        draft,
        change,
    } = PluginError::read_input("github", "pr-create", input)?;
    let (place, branch, head) = branched(host)?;
    let Push {
        branch, commits, ..
    } = pushed(&place, branch, &head, true)?;
    let repository = place.repository();
    let mut arguments: Vec<String> = ["pr", "create", "--repo", &repository, "--head", &branch]
        .into_iter()
        .chain(["--title", &title, "--body-file", "-"])
        .map(str::to_owned)
        .collect();
    if let Some(base) = base {
        arguments.extend(["--base".to_owned(), base]);
    }
    if draft == Some(true) {
        arguments.push("--draft".to_owned());
    }
    // In the checkout, so gh reads no other repository's state.
    let printed = gh::send(host, &arguments, &body, "gh pr create", Some(&place.top))?;
    let url = printed
        .split_whitespace()
        .last()
        .unwrap_or_default()
        .to_owned();
    let number = (url.rsplit_once("/pull/"))
        .filter(|_| url.starts_with("https://"))
        .and_then(|(_, number)| number.parse::<u64>().ok());
    let Some(number) = number else {
        return Err(gh::unsent(
            "gh pr create",
            &format!("printed no pull request URL after pushing {branch}"),
        ));
    };
    let (path, _) = write(host, &place.object(number), Kind::Pull, Some(&title))
        .map_err(|error| sent_already(&url, error))?;
    let (change, change_note) = match attach(host, &place.top, change.as_deref(), &branch, &path) {
        Ok(change) => (Some(change), None),
        Err(note) => (None, Some(note)),
    };
    Ok(output(&Opened {
        sent: url,
        branch,
        commits,
        number,
        path,
        change,
        change_note,
    }))
}

/// Change a pull request's title or body.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PrEditInput")]
#[schemars(extend("anyOf" = [{"required": ["title"]}, {"required": ["body"]}]))]
pub(crate) struct PrEditInput {
    /// The pull request's number in the checkout's repository.
    #[schemars(range(min = 1))]
    number: u64,
    /// The new title.
    #[schemars(length(min = 1))]
    title: Option<String>,
    /// The new body, in Markdown.
    body: Option<String>,
    /// The change in the board this command runs in whose pull request
    /// this is, such as /changes/lever. The call needs it or `repo`, and is
    /// refused when this checkout is not of the repository the change's
    /// mount checks out.
    #[schemars(regex(pattern = "^/changes/"))]
    change: Option<String>,
    /// The repository the pull request is in, as `<owner>/<name>`. The
    /// call needs it or `change`, and is refused when this checkout is not
    /// of that repository.
    #[schemars(with = "Option<Repository>")]
    repo: Option<String>,
}

/// Changes a pull request's title or body.
pub(crate) fn pr_edit(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let PrEditInput {
        number,
        title,
        body,
        change,
        repo,
    } = PluginError::read_input("github", "pr-edit", input)?;
    let place = origin(host)?;
    let aim = Aim::new(change.as_deref(), repo.as_deref());
    aimed::guard(host, "pr-edit", aim, &place.repository())?;
    let mut fields = serde_json::Map::new();
    for (name, text) in [("title", title), ("body", body)] {
        if let Some(text) = text {
            fields.insert(name.to_owned(), Value::from(text));
        }
    }
    let endpoint = format!("repos/{}/pulls/{number}", place.repository());
    let (_, sent) = gh::send_json(host, "PATCH", &endpoint, &Value::Object(fields))?;
    Ok(output(&Delivered { sent }))
}

/// Comment on a pull request or issue.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "CommentInput")]
pub(crate) struct CommentInput {
    /// The pull request's or issue's number in the checkout's repository.
    #[schemars(range(min = 1))]
    number: u64,
    /// The comment, in Markdown.
    #[schemars(length(min = 1))]
    body: String,
    /// The change in the board this command runs in whose pull request or
    /// issue this is, such as /changes/lever. The call needs it or `repo`,
    /// and is refused when this checkout is not of the repository the
    /// change's mount checks out.
    #[schemars(regex(pattern = "^/changes/"))]
    change: Option<String>,
    /// The repository the pull request or issue is in, as `<owner>/<name>`.
    /// The call needs it or `change`, and is refused when this checkout is
    /// not of that repository.
    #[schemars(with = "Option<Repository>")]
    repo: Option<String>,
}

/// Comments on a pull request or issue.
pub(crate) fn comment(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let CommentInput {
        number,
        body,
        change,
        repo,
    } = PluginError::read_input("github", "comment", input)?;
    let place = origin(host)?;
    let aim = Aim::new(change.as_deref(), repo.as_deref());
    aimed::guard(host, "comment", aim, &place.repository())?;
    let endpoint = format!("repos/{}/issues/{number}/comments", place.repository());
    let (_, sent) = gh::send_json(host, "POST", &endpoint, &json!({"body": body}))?;
    Ok(output(&Delivered { sent }))
}

/// Open an issue in the checkout's repository.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "IssueCreateInput")]
pub(crate) struct IssueCreateInput {
    /// The issue's title.
    #[schemars(length(min = 1))]
    title: String,
    /// The issue's body, in Markdown.
    body: String,
}

/// Opens an issue and writes its record.
pub(crate) fn issue_create(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let IssueCreateInput { title, body } =
        PluginError::read_input("github", "issue-create", input)?;
    let place = origin(host)?;
    let endpoint = format!("repos/{}/issues", place.repository());
    let body = json!({"title": title, "body": body});
    let (answer, url) = gh::send_json(host, "POST", &endpoint, &body)?;
    let Some(number) = answer.get("number").and_then(Value::as_u64) else {
        return Err(gh::unsent(
            "gh api --method POST issues",
            "answered without the issue's number",
        ));
    };
    let (path, _) = write(host, &place.object(number), Kind::Issue, Some(&title))
        .map_err(|error| sent_already(&url, error))?;
    Ok(output(&Filed {
        sent: url,
        number,
        path,
    }))
}

/// `error`, a failure after GitHub took the content at `url`, saying so.
fn sent_already(url: &str, error: PluginError) -> PluginError {
    let lead = format!("{url} was already sent, so do not send it again");
    after_sent(&lead, url, error)
}

/// `error`, a failure after content reached GitHub, starting with `lead`,
/// which says what was sent and whether to run the action again, and
/// naming what GitHub returned, `sent`, in `fields.sent`.
pub(crate) fn after_sent(lead: &str, sent: &str, mut error: PluginError) -> PluginError {
    error.message = format!("{lead}; {}", error.message);
    error.fields.insert("sent".to_owned(), Value::from(sent));
    error
}

/// An output as JSON.
pub(crate) fn output(value: &impl Serialize) -> Value {
    serde_json::to_value(value).expect("an output holds only strings, numbers, lists and maps")
}
