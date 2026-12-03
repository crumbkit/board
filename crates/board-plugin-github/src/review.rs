//! `review`: one pull-request review, with a verdict and comments on lines,
//! pinned to the commit the reviewer read. It reads the pull request first,
//! refuses what the verdict forbids, has the boundary check the body and
//! every comment as one check, and records what GitHub took.

mod comments;
mod pull;
mod signing;

use std::time::SystemTime;

use board_ops::{Host, PluginError};
use board_plugin::shape::{Actor, ObjectId, Tag, session_id};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::crossing::Passed;
use crate::gh;
use crate::objects::{Kind, Object, ensure, held};
use crate::parts::Parts;
use crate::records::{LineComment, ReviewRecord, Verdict};
use crate::send::{after_sent, origin, output};

pub(crate) use comments::reshape;

/// The variables that name the session that sends a review, which its
/// record's `by` holds when one is set.
pub(crate) const SESSION_VARIABLES: [&str; 2] = ["BOARD_SESSION", "CLAUDE_CODE_HOST_SESSION_ID"];

/// Post one review of a pull request, pinned to the commit the reviewer
/// read, once the boundary passes its body and every comment.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ReviewInput")]
pub(crate) struct ReviewInput {
    /// The pull request's number in the checkout's repository.
    #[schemars(range(min = 1))]
    number: u64,
    /// The full commit the reviewer read, which GitHub pins the review to.
    #[schemars(with = "ObjectId")]
    head: String,
    /// What the review asks: comment, request-changes or approve.
    verdict: Verdict,
    /// The review's body, in Markdown.
    #[schemars(length(min = 1))]
    body: Option<String>,
    /// The line comments, as a JSON array of objects with `path`, `line`,
    /// an optional `start_line` before `line`, an optional `side` (LEFT or
    /// RIGHT, RIGHT when left out) and `body`, such as
    /// `[{"path": "src/main.rs", "line": 4, "body": "Name this."}]`; `[]`
    /// for none.
    comments: String,
    /// Ask the owner to let this exact content through when a check fails,
    /// which files one request the owner answers; left out, an earlier answer
    /// still applies but no request is filed.
    ask_owner: Option<bool>,
}

/// The crossing the boundary passed, the review's URL in `sent`, its
/// record's `path` and GitHub's `review_id`. For a review posted on a
/// commit older than the pull request's head, `head` and `pull_head` name
/// both commits.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ReviewOutput")]
pub(crate) struct Reviewed {
    digest: String,
    crossing: String,
    note: Option<String>,
    sent: String,
    path: String,
    review_id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    head: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pull_head: Option<String>,
}

/// Posts one review of a pull request once its checks pass, then writes
/// its record.
pub(crate) fn review(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let ReviewInput {
        number,
        head,
        verdict,
        body,
        comments,
        ask_owner,
    } = PluginError::read_input("github", "review", input)?;
    let comments = comments::parse(&comments).map_err(|why| PluginError {
        code: "github::call::bad_input".to_owned(),
        message: why,
        fields: Map::new(),
        hint: None,
    })?;
    let place = origin(host)?;
    let repository = place.repository();
    let pull = pull::read(host, &repository, number)?;
    let object = Object {
        owner: place.owner.clone(),
        repo: place.repo.clone(),
        number,
    };
    let pull_recorded = held(host, &object)?.is_some_and(|held| held.kind == Kind::Pull);
    let approving = verdict == Verdict::Approve;
    if approving && head != pull.head {
        return Err(head_moved(&head, &pull.head));
    }
    let login = pull::login(host)?;
    if verdict != Verdict::Comment && login.eq_ignore_ascii_case(&pull.author) {
        return Err(own_pull(&login, number));
    }
    if approving {
        let files = pull::files(host, &repository, number, &pull)?;
        signing::check(&place, files.as_deref())?;
    }
    let parts = review_parts(body.as_deref(), &comments);
    let passed = place.check_asking("review", &parts, ask_owner == Some(true))?;
    if !passed.boundaries.is_empty() && !passed.unchecked.is_empty() {
        return Err(unchecked(&passed));
    }
    let endpoint = format!("repos/{repository}/pulls/{number}/reviews");
    let answer = gh::post_or_rejected(
        host,
        &endpoint,
        &sent_body(&head, verdict, body.as_deref(), &comments),
    )?
    .map_err(|message| rejected(&message))?;
    let taken = Taken::read(&answer).ok_or_else(|| {
        gh::unsent(
            &format!("gh api --method POST {endpoint}"),
            "answered without the review's id and https html_url",
        )
    })?;
    let stale = !approving && head != pull.head;
    let record = ReviewRecord {
        pull: object.path(Kind::Pull),
        review_id: taken.id,
        url: taken.url.clone(),
        head: head.clone(),
        pull_head: pull.head.clone(),
        stale,
        verdict,
        body,
        comments,
        crossing: passed.crossing.clone(),
        digest: passed.digest.clone(),
        by: actor(host, &login),
        sent: taken.sent,
        tag: Tag::default(),
    };
    let lead = format!("{} was already posted, so do not send it again", taken.url);
    let path = format!("/gh/{}/{}/reviews/{}", object.owner, object.repo, taken.id);
    write(
        host,
        &object,
        &path,
        &record,
        pull_recorded,
        pull.title.as_deref(),
    )
    .map_err(|error| after_sent(&lead, &taken.url, error))?;
    let delivered = place.sent(passed, taken.url.clone())?;
    let (head, pull_head) = if stale {
        (Some(head), Some(pull.head))
    } else {
        (None, None)
    };
    Ok(output(&Reviewed {
        digest: delivered.digest,
        crossing: delivered.crossing,
        note: delivered.note,
        sent: delivered.sent,
        path,
        review_id: taken.id,
        head,
        pull_head,
    }))
}

/// The parts the boundary checks: the body, and each comment's path and
/// body by its place in the list, from 0.
fn review_parts(body: Option<&str>, comments: &[LineComment]) -> Parts {
    let mut parts = Parts::new();
    if let Some(body) = body {
        parts.insert("review.body".to_owned(), body.to_owned());
    }
    for (index, comment) in comments.iter().enumerate() {
        let name = |field: &str| format!("review.comment.{index}.{field}");
        parts.insert(name("path"), comment.path.clone());
        parts.insert(name("body"), comment.body.clone());
    }
    parts
}

/// The JSON GitHub's create-review call takes. A range's start is on the
/// same side as its end.
fn sent_body(head: &str, verdict: Verdict, body: Option<&str>, comments: &[LineComment]) -> Value {
    let comments: Vec<Value> = (comments.iter())
        .map(|comment| {
            let mut sent = json!({
                "path": comment.path,
                "line": comment.line,
                "side": comment.side,
                "body": comment.body,
            });
            if let Some(start) = comment.start_line {
                sent["start_line"] = json!(start);
                sent["start_side"] = json!(comment.side);
            }
            sent
        })
        .collect();
    let mut sent = json!({"commit_id": head, "event": verdict.event(), "comments": comments});
    if let Some(body) = body {
        sent["body"] = json!(body);
    }
    sent
}

/// What GitHub returned for a review it took.
struct Taken {
    id: u64,
    url: String,
    /// When GitHub took it, or when Board read the answer when GitHub's
    /// time is missing or not in UTC.
    sent: String,
}

impl Taken {
    fn read(answer: &Map<String, Value>) -> Option<Self> {
        let id = answer
            .get("id")
            .and_then(Value::as_u64)
            .filter(|id| *id > 0)?;
        let url = (answer.get("html_url").and_then(Value::as_str))
            .filter(|url| url.starts_with("https://"))?
            .to_owned();
        let sent = (answer.get("submitted_at").and_then(Value::as_str))
            .filter(|at| at.ends_with('Z') && board_model::moment(at).is_some())
            .map_or_else(
                || board_model::utc_seconds(SystemTime::now()),
                str::to_owned,
            );
        Some(Self { id, url, sent })
    }
}

/// Who sends the review: the gh account, and the session when a variable
/// names one.
fn actor(host: &dyn Host, login: &str) -> Actor {
    let environment = &host.settings().environment;
    let session = (SESSION_VARIABLES.iter())
        .filter_map(|name| environment.get(name).and_then(|value| value.to_str()))
        .find(|id| session_id(id))
        .map(str::to_owned);
    Actor {
        session,
        agent: Some(format!("gh account {login}")),
        ..Actor::default()
    }
}

/// Writes the review's record at `path`, and the pull request's record,
/// with its repository's when the board lacks it, unless `pull_recorded`,
/// in one batch.
fn write(
    host: &dyn Host,
    object: &Object,
    path: &str,
    record: &ReviewRecord,
    pull_recorded: bool,
    title: Option<&str>,
) -> Result<(), PluginError> {
    let mut lines = vec![json!({"path": path, "expect": "none", "record": output(record)})];
    if !pull_recorded {
        let remote = object.remote()?;
        let mut pull = json!({
            "$type": Kind::Pull.record_type(),
            "repository": remote.path().as_str(),
            "number": object.number,
        });
        if let Some(title) = title {
            pull["title"] = json!(title);
        }
        let pull_path = object.path(Kind::Pull);
        lines.push(json!({"path": pull_path, "expect": "none", "record": pull}));
        lines.extend(ensure(host, &remote)?);
    }
    (host.put(&lines))
        .map(|_| ())
        .map_err(|error| PluginError::board_refused("github", "put --batch", &error.refusal()))
}

/// A refusal of this action with `code`, `message`, `fields` and `hint`.
fn refusal(code: &str, message: String, fields: Map<String, Value>, hint: &str) -> PluginError {
    PluginError {
        code: code.to_owned(),
        message,
        fields,
        hint: Some(hint.to_owned()),
    }
}

/// `github::review::head_moved`: an approval of a commit that is not the
/// pull request's head.
fn head_moved(head: &str, pull_head: &str) -> PluginError {
    let mut fields = Map::new();
    fields.insert("head".to_owned(), json!(head));
    fields.insert("pull_head".to_owned(), json!(pull_head));
    refusal(
        "github::review::head_moved",
        format!(
            "the pull request's head is {pull_head}, not --head {head}, so the approval would \
             not cover what would merge; nothing was sent or written"
        ),
        fields,
        "review the new head and approve that commit, or post what you read as --verdict comment",
    )
}

/// `github::review::own_pull`: an approval or request for changes on a
/// pull request the gh account opened.
fn own_pull(login: &str, number: u64) -> PluginError {
    let mut fields = Map::new();
    fields.insert("login".to_owned(), json!(login));
    refusal(
        "github::review::own_pull",
        format!(
            "{login}, the account gh sends as, opened pull request {number}, and GitHub lets no \
             one approve or request changes on their own pull request; nothing was sent, so post it \
             as --verdict comment"
        ),
        fields,
        "post it as --verdict comment",
    )
}

/// `github::review::unchecked`: a boundary covers the review but none of
/// its checks names some of its parts.
fn unchecked(passed: &Passed) -> PluginError {
    let mut fields = Map::new();
    fields.insert("unchecked".to_owned(), json!(passed.unchecked));
    fields.insert("boundaries".to_owned(), json!(passed.boundaries));
    fields.insert("digest".to_owned(), json!(passed.digest));
    refusal(
        "github::review::unchecked",
        format!(
            "{} cover this review, but no check of theirs names {}, so that text was not \
             checked; nothing was sent",
            passed.boundaries.join(", "),
            passed.unchecked.join(", ")
        ),
        fields,
        "ask the owner to add `review.*` to a check's parts in the boundary, beside \
         `comment.body`, then run this again",
    )
}

/// `github::review::rejected`: GitHub refused the review with `message`.
fn rejected(message: &str) -> PluginError {
    let mut fields = Map::new();
    fields.insert("github".to_owned(), json!(message));
    refusal(
        "github::review::rejected",
        format!("GitHub rejected the review: {message}; nothing was posted"),
        fields,
        "fix what GitHub names, such as a comment on a line outside the pull request's diff, \
         and run this again",
    )
}
