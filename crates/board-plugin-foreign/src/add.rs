//! `add`: write one foreign reference at `/foreign/<slug>`. A target in a
//! mounted board is stored as the repository record of that board and the
//! target's stable id, never as a path. The boundary checks the creator's
//! title and slug before anything is written, and every refusal comes
//! before the one batch write.

use std::path::Path;

use board_model::{Code, LogicalPath, origin_identity};
use board_ops::{Host, Limit, Origin, PluginError, literal};
use board_plugin::Target;
use board_plugin::shape::{BoardPath, Prose, Record, Ref, Slug, Summary, Tag, Url};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::records::{FOLDER, ForeignRef};
use crate::{hinted, refusal, refused};

/// The most characters a slug made from a title holds.
const SLUG_CHARS: usize = 60;

/// The foreign reference to write.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AddInput")]
pub(crate) struct Input {
    /// What the far thing is, in your words, such as `Ana's release task`.
    #[schemars(with = "Summary")]
    title: String,
    /// More about it.
    #[schemars(with = "Option<Prose>", length(min = 1))]
    description: Option<String>,
    /// A record in a mounted board that it stands for, such as
    /// /repos/notes/tasks/release.md.
    #[schemars(with = "Option<BoardPath>")]
    target: Option<String>,
    /// A page about it.
    #[schemars(with = "Option<Url>")]
    url: Option<String>,
    /// The slug of its path; left out, one made from the title.
    #[schemars(with = "Option<Slug>")]
    name: Option<String>,
}

/// The reference's path, whether it was already there, and each path this
/// call wrote.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AddOutput")]
pub(crate) struct Output {
    #[schemars(with = "Ref<ForeignRef>")]
    path: String,
    unchanged: bool,
    #[schemars(with = "Vec<BoardPath>")]
    written: Vec<String>,
}

pub(crate) fn add(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let input: Input = PluginError::read_input("foreign", "add", input)?;
    let slug = match &input.name {
        Some(name) => name.clone(),
        None => slug(&input.title),
    };
    if slug.is_empty() {
        return Err(hinted(
            refusal(
                "foreign::add::unnamed",
                format!(
                    "the title {:?} holds no letter or digit a slug can take",
                    input.title
                ),
                &[("title", &input.title)],
            ),
            "give the reference's slug with --name, such as --name release".to_owned(),
        ));
    }
    let path = format!("{FOLDER}{slug}");
    let target = match &input.target {
        Some(target) => Some(far(host, target)?),
        None => None,
    };
    let record = ForeignRef {
        tag: Tag::default(),
        title: input.title.clone(),
        description: input.description.clone(),
        board: target
            .as_ref()
            .map(|far| far.remote.path().as_str().to_owned()),
        id: target.as_ref().map(|far| far.id.clone()),
        url: input.url.clone(),
    };
    if let Some(held) = same(host, &path, &record)? {
        return Ok(output(held, true, Vec::new()));
    }
    taken(host, &path)?;
    check(
        host,
        &input,
        &slug,
        target.as_ref().map(|far| far.remote.as_str()),
    )?;
    let mut lines = vec![json!({"path": path, "expect": "none", "record": record})];
    let mut written = vec![path.clone()];
    if let Some(far) = &target
        && let Some(line) = repository(host, &far.remote)?
    {
        written.push(far.remote.path().as_str().to_owned());
        lines.push(line);
    }
    (host.put(&lines)).map_err(|error| refused("put --batch", &error.refusal()))?;
    Ok(output(path, false, written))
}

fn output(path: String, unchanged: bool, written: Vec<String>) -> Value {
    serde_json::to_value(Output {
        path,
        unchanged,
        written,
    })
    .expect("the output is strings")
}

/// A target in a mounted board: the remote of its repository and its id.
struct Far {
    remote: board_model::Remote,
    id: String,
}

/// Reads `target`, which must be a record in a mounted board that holds an
/// id, in a repository whose origin names it.
fn far(host: &dyn Host, target: &str) -> Result<Far, PluginError> {
    let path: LogicalPath = target.parse().map_err(|_| not_found(target))?;
    let answers = (host.get_each(std::slice::from_ref(&path)))
        .map_err(|error| refused("get", &error.refusal("get")))?;
    let report = match answers.into_iter().next() {
        Some(Ok(report)) => report,
        Some(Err(error)) if error.code() == Code::PathNotFound => return Err(not_found(target)),
        Some(Err(error)) => return Err(refused("get", &error.refusal("get"))),
        None => return Err(not_found(target)),
    };
    let board = &report.location.board;
    if own(host, &board.repository)? {
        return Err(hinted(
            refusal(
                "foreign::add::own_board",
                format!("{target} is in this board's own tree, not in another board"),
                &[("target", target)],
            ),
            format!(
                "name {target} with a typed reference in the record that needs it, such as a \
                 task's refs, instead of a foreign reference"
            ),
        ));
    }
    let remote = match host.clone_origin(&board.repository) {
        Origin::Url(url) => origin_identity(&url).map_err(|error| error.to_string()),
        Origin::Outside => Err("it is not in a git repository".to_owned()),
        Origin::Unread(why) => Err(why),
    };
    let remote = remote.map_err(|why| {
        hinted(
            refusal(
                "foreign::add::no_remote",
                format!(
                    "the repository of {target}, {}, has no origin a foreign reference can name: \
                     {why}",
                    board.repository.display()
                ),
                &[("target", target)],
            ),
            format!(
                "add an origin to the clone at {}, such as `git -C {} remote add origin \
                 <url>`, and run this again",
                board.repository.display(),
                board.repository.display()
            ),
        )
    })?;
    let Some(id) = report.id else {
        return Err(hinted(
            refusal(
                "foreign::add::no_id",
                format!("{target} holds no stable id, so a foreign reference cannot name it"),
                &[("target", target)],
            ),
            format!(
                "the records of the board at {} get ids only from the record-ids backfill, \
                 which a later Board release brings; until that board has ids, write the \
                 reference with --url or as a named thing, without --target",
                board.repository.display()
            ),
        ));
    };
    Ok(Far {
        remote,
        id: id.as_str().to_owned(),
    })
}

fn not_found(target: &str) -> PluginError {
    refusal(
        "foreign::add::not_found",
        format!("nothing is at {target}"),
        &[("target", target)],
    )
}

/// Whether `repository` is this board's own.
fn own(host: &dyn Host, repository: &Path) -> Result<bool, PluginError> {
    let rows = (host.query(
        "SELECT repository FROM sources WHERE source = 'worktree'",
        Limit::ALL,
    ))
    .map_err(|error| refused("query", &error.refusal()))?
    .rows;
    Ok(rows
        .first()
        .and_then(|row| row.first())
        .and_then(Value::as_str)
        .is_some_and(|own| Path::new(own) == repository))
}

/// The path of a foreign reference that already stands for what `record`
/// does: the same board and id, else the same page with no board, else
/// the record at `path` when it is the same.
fn same(host: &dyn Host, path: &str, record: &ForeignRef) -> Result<Option<String>, PluginError> {
    let sql = format!(
        "SELECT logical, body FROM records WHERE source = 'worktree' AND type = {} \
         AND status = 'ok' ORDER BY logical",
        literal(ForeignRef::TYPE)
    );
    let rows = (host.query(&sql, Limit::ALL))
        .map_err(|error| refused("query", &error.refusal()))?
        .rows;
    let held = rows.iter().filter_map(|row| match row.as_slice() {
        [Value::String(logical), Value::String(body)] => {
            Some((logical.clone(), ForeignRef::from_body(body)?))
        }
        _ => None,
    });
    let mut at_path = None;
    for (logical, held) in held {
        let matches = match (&record.board, &record.url) {
            (Some(_), _) => held.board == record.board && held.id == record.id,
            (None, Some(_)) => held.board.is_none() && held.url == record.url,
            (None, None) => false,
        };
        if matches {
            return Ok(Some(logical));
        }
        if logical == path && held.same(record) {
            at_path = Some(logical);
        }
    }
    Ok(at_path)
}

/// Refuses when anything is at `path` already.
fn taken(host: &dyn Host, path: &str) -> Result<(), PluginError> {
    let logical: LogicalPath = path.parse().map_err(|_| {
        refusal(
            "foreign::add::unnamed",
            format!("{path} is not a board path"),
            &[("path", path)],
        )
    })?;
    let answers = (host.get_each(std::slice::from_ref(&logical)))
        .map_err(|error| refused("get", &error.refusal("get")))?;
    match answers.into_iter().next() {
        None => Ok(()),
        Some(Err(error)) if error.code() == Code::PathNotFound => Ok(()),
        Some(_) => Err(hinted(
            refusal(
                "foreign::add::taken",
                format!("{path} already holds something else"),
                &[("path", path)],
            ),
            format!("look at it with `board get {path}`, or give another slug with --name"),
        )),
    }
}

/// Runs the boundary on every word the call writes: the title, the slug,
/// the description and the url, and the far board's remote, which names
/// the repository record, as action `foreign.add` to this board.
fn check(
    host: &dyn Host,
    input: &Input,
    slug: &str,
    remote: Option<&str>,
) -> Result<(), PluginError> {
    let mut parts = Map::new();
    parts.insert("foreign.title".to_owned(), json!(input.title));
    parts.insert("foreign.slug".to_owned(), json!(slug));
    for (name, value) in [
        ("foreign.description", input.description.as_deref()),
        ("foreign.url", input.url.as_deref()),
        ("foreign.remote", remote),
    ] {
        if let Some(value) = value {
            parts.insert(name.to_owned(), json!(value));
        }
    }
    let to = destination(host);
    let check = json!({
        "action": "foreign.add",
        "to": to,
        "parts": parts,
        "offer_ask_owner": false,
    });
    let personal = (host.board(&board_ops::Elsewhere::Personal))
        .map_err(|refusal| refused("--personal", &refusal))?;
    let target: Target = "boundary.check"
        .parse()
        .expect("boundary.check is <plugin>.<capability>");
    (personal.call(&target, &check))
        .map(|_| ())
        .map_err(|refusal| passed_on(&refusal))
}

/// This board as a boundary names it: `board:` and the remote of its
/// clone's origin, or its directory when it has none.
fn destination(host: &dyn Host) -> String {
    let Some(root) = host.board_root() else {
        return "board:".to_owned();
    };
    let named = match host.clone_origin(root) {
        Origin::Url(url) => (origin_identity(&url).ok()).map(|remote| remote.as_str().to_owned()),
        _ => None,
    };
    format!(
        "board:{}",
        named.unwrap_or_else(|| root.display().to_string())
    )
}

/// The boundary's refusal as this plugin's own, `foreign::boundary::refused`,
/// with the boundary's code in `fields.code`.
fn passed_on(refusal: &board_model::Refusal) -> PluginError {
    let code = refusal.code.as_str();
    if !code.starts_with("boundary::") {
        return refused("--personal call boundary.check", refusal);
    }
    let mut fields = refusal.fields.clone();
    for added in ["plugin", "stderr"] {
        fields.remove(added);
    }
    if let Some(cause) = fields.remove("code") {
        fields.insert("cause".to_owned(), cause);
    }
    fields.insert("code".to_owned(), Value::from(code));
    PluginError {
        code: "foreign::boundary::refused".to_owned(),
        message: format!(
            "the boundary refused this foreign reference: {}",
            refusal.message
        ),
        fields,
        hint: Some(
            refusal
                .hint
                .clone()
                .unwrap_or_else(|| "choose another title or --name, and run this again".to_owned()),
        ),
    }
}

/// The line that writes the record of `remote` when this board lacks it.
fn repository(host: &dyn Host, remote: &board_model::Remote) -> Result<Option<Value>, PluginError> {
    let line =
        board_ops::repo::ensure_through(host, &LogicalPath::root(), remote).map_err(|error| {
            match error {
                board_ops::repo::EnsureError::Occupied { ref path, .. } => hinted(
                    refusal(
                        "foreign::repo::occupied",
                        error.to_string(),
                        &[("path", path.as_str()), ("code", error.code().as_str())],
                    ),
                    format!(
                        "look at the file with `board get {path}`; if it is not needed, remove it \
                     with `board rm {path}` and run this again"
                    ),
                ),
                error => refused("get", &error.refusal()),
            }
        })?;
    Ok(line.map(|line| serde_json::to_value(line).expect("a batch line is strings and a record")))
}

/// The slug a title makes: its ASCII letters and digits in lower case, each
/// run of anything else one `-`, at most [`SLUG_CHARS`] characters.
pub(crate) fn slug(title: &str) -> String {
    let mut slug = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let capped: String = slug.chars().take(SLUG_CHARS).collect();
    capped.trim_matches('-').to_owned()
}
