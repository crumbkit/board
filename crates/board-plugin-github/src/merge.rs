//! `merge`: squash-merges a pull request with gh, only once the change it
//! lands is in its land phase with every blocking check passing and the
//! boundary passes the commit's subject and body. The change then moves to
//! its next phase, and the repository's mount moves to the merged commit.

use std::path::PathBuf;

use board_model::LogicalPath;
use board_ops::{Elsewhere, Host, PluginError};
use board_plugin::Target;
use board_plugin::shape::Repository;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::aimed::{self, Aim};
use crate::gh;
use crate::parts::Parts;
use crate::records::Named;
use crate::repin::{Mount, Moved, Warning, repin};
use crate::send::{Delivered, Origin, after_sent, origin, output};

/// The phase a change must be in before its pull request merges.
const LAND: &str = "land";
/// The folder a board's own changes sit in.
const CHANGES: &str = "/changes/";
/// What to run again after a merge, so it opens the board the merge ran in.
const SAME_BOARD: &str = "in the board this merge ran in, with the same `-C` or `--personal`";

/// Squash-merge a pull request in the checkout's repository, once the
/// change it lands passes its land gate and the boundary passes the
/// commit's subject and body.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "MergeInput")]
pub(crate) struct MergeInput {
    /// The pull request's number in the checkout's repository. Optional
    /// with `change` when the change records exactly one pull request of
    /// this repository, whose number is then used.
    #[schemars(range(min = 1))]
    number: Option<u64>,
    /// The squash commit's subject. Optional: the pull request's title
    /// followed by ` (#<number>)`.
    #[schemars(length(min = 1))]
    subject: Option<String>,
    /// The squash commit's body. Optional: the pull request's body.
    body: Option<String>,
    /// The change in the board this command runs in that the pull request
    /// lands, such as /changes/lever. Its land gate must pass, its head is
    /// the commit merged, and it moves to its next phase after the merge.
    #[schemars(regex(pattern = "^/"))]
    change: Option<String>,
    /// The repository the pull request is in, as `<owner>/<name>`. The
    /// call needs it or `change`, and is refused when this checkout is not
    /// of that repository.
    #[schemars(with = "Option<Repository>")]
    repo: Option<String>,
    /// The full 40-hex commit the pull request's head must be at. With
    /// `change` it must equal the change's head; without it, it is
    /// required.
    #[schemars(regex(pattern = "^[0-9a-f]{40}$"))]
    head: Option<String>,
}

/// The crossing the boundary passed, the pull request's URL in `sent`, the
/// head commit merged, whether GitHub only queued the merge, and the phase
/// the change moved to, left out when no change was named or the merge was
/// queued. Then either the mount the merge moved to the merged commit, or
/// why it left the mount at its pin and the command that moves it.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "MergeOutput")]
pub(crate) struct MergeOutput {
    digest: String,
    crossing: String,
    note: Option<String>,
    sent: String,
    head: String,
    queued: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    phase: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mount: Option<Moved>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mount_warning: Option<Warning>,
}

/// What this capability reads of `changes.next`'s output. `stop` is there
/// only when a run of the change set where it stops.
#[derive(Deserialize)]
struct Next {
    phase: String,
    gate: Vec<Gated>,
    stop: Option<Value>,
}

/// One check of a change's gate.
#[derive(Deserialize)]
struct Gated {
    check: String,
    status: String,
    blocks: bool,
    remedy: Option<String>,
}

/// Squash-merges a pull request at its head commit, once the change's land
/// gate and the boundary pass, then advances the change.
pub(crate) fn merge(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let MergeInput {
        number,
        subject,
        body,
        change,
        repo,
        head,
    } = PluginError::read_input("github", "merge", input)?;
    let aim = Aim::new(change.as_deref(), repo.as_deref());
    if let Some(change) = change.as_deref()
        && !change.starts_with(CHANGES)
    {
        return Err(not_a_change(change));
    }
    if change.is_none() {
        crate::signed_rounds::merge_names_a_change(host)?;
    }
    let place = origin(host)?;
    let checkout = place.repository();
    let changed = match change.as_deref() {
        Some(path) => Some((path, own(host)?)),
        None => aimed::guard(host, "merge", aim, &checkout).map(|()| None)?,
    };
    let (head, pulls, mounted) = match &changed {
        Some((change, board)) => {
            let (recorded, pulls, mounted, _) = gated_change(host, &**board, &place, change, aim)?;
            (change_head(change, recorded, head)?, Some(pulls), mounted)
        }
        None => (
            head.ok_or_else(|| {
                head_refused(
                    "merge needs the commit to merge; pass --head <sha> or --change \
                     /changes/<name>"
                        .to_owned(),
                )
            })?,
            None,
            Mount::personal(place.mount.clone()),
        ),
    };
    let repository = place.repository();
    let board = changed.as_ref().map_or(host, |(_, board)| &**board);
    let change = changed.as_ref().map(|(change, _)| *change);
    let number = chosen_pull(host, board, (change, pulls.as_deref()), number, &place)?;
    let (subject, body) = commit_text(host, &repository, number, subject, body)?;
    let parts = Parts::from([
        ("pr.merge.subject".to_owned(), subject.clone()),
        ("pr.merge.body".to_owned(), body.clone()),
    ]);
    let passed = place.check("merge", &parts)?;
    let number_text = number.to_string();
    let arguments: Vec<String> = [
        "pr",
        "merge",
        &number_text,
        "--repo",
        &repository,
        "--squash",
        "--match-head-commit",
        &head,
        "--subject",
        &subject,
        "--body-file",
        "-",
    ]
    .map(str::to_owned)
    .into();
    // In the checkout, so gh reads no other repository's state.
    gh::send(host, &arguments, &body, "gh pr merge", Some(&place.top))?;
    let url = format!("https://github.com/{repository}/pull/{number}");
    let Delivered {
        digest,
        crossing,
        note,
        sent,
    } = place.sent(passed, url)?;
    let queued = !merged(host, &repository, number, &sent)?;
    let phase = match &changed {
        Some((change, board)) if !queued => Some(advance(&**board, change, &sent)?),
        _ => None,
    };
    let board: &dyn Host = match &changed {
        Some((_, board)) => &**board,
        None => &*place.personal,
    };
    let (mount, mount_warning) = repin(host, board, &mounted, queued);
    Ok(output(&MergeOutput {
        digest,
        crossing,
        note,
        sent,
        head,
        queued,
        phase,
        mount,
        mount_warning,
    }))
}

/// The head `change` records, which `asked` must equal when given, or
/// `github::merge::head`.
fn change_head(
    change: &str,
    recorded: Option<String>,
    asked: Option<String>,
) -> Result<String, PluginError> {
    match (recorded, asked) {
        (None, _) => Err(head_refused(format!(
            "the change at {change} records no head commit; record one with `board changes \
             attach --path {change} --head <sha>`"
        ))),
        (Some(recorded), _) if !is_full_commit(&recorded) => Err(head_refused(format!(
            "the change at {change} records the head {recorded}, which is not a full 40-hex \
             commit; attach the full commit with `board changes attach --path {change} --head \
             <sha>`"
        ))),
        (Some(recorded), Some(asked)) if asked != recorded => Err(head_refused(format!(
            "--head {asked} is not {recorded}, the head the change at {change} records; leave \
             --head out or attach the head you mean"
        ))),
        (Some(recorded), _) => Ok(recorded),
    }
}

/// The squash commit's subject and body: each one given, else the pull
/// request's title and number, or its body.
fn commit_text(
    host: &dyn Host,
    repository: &str,
    number: u64,
    subject: Option<String>,
    body: Option<String>,
) -> Result<(String, String), PluginError> {
    if let (Some(subject), Some(body)) = (&subject, &body) {
        return Ok((subject.clone(), body.clone()));
    }
    let endpoint = format!("repos/{repository}/pulls/{number}");
    let pull = gh::api(host, &endpoint)
        .map_err(|mut error| {
            error.message = format!(
                "merge read pull request #{number} for the commit's subject and body: {}",
                error.message
            );
            error.hint = Some(FROM_PULL.to_owned());
            error
        })?
        .ok_or_else(|| {
            pull_refused(
                number,
                format!(
                    "GitHub has no pull request #{number} in {repository} to take the \
                     commit's subject and body from"
                ),
                FROM_PULL,
            )
        })?;
    let text = |key| pull.get(key).and_then(Value::as_str);
    let subject = match (subject, text("title")) {
        (Some(subject), _) => subject,
        (None, Some(title)) if !title.is_empty() => format!("{title} (#{number})"),
        (None, _) => {
            return Err(pull_refused(
                number,
                format!(
                    "GitHub gave pull request #{number} in {repository} no title to \
                     take the commit's subject from"
                ),
                "pass --subject",
            ));
        }
    };
    Ok((
        subject,
        body.unwrap_or_else(|| text("body").unwrap_or_default().to_owned()),
    ))
}

/// What to do when merge cannot read the pull request it would take the
/// commit's subject and body from.
const FROM_PULL: &str = "check --number, or pass --subject and --body";

/// `github::merge::pull`: the pull request `number` gave no subject or
/// body to default to, saying `message`, with `hint`.
fn pull_refused(number: u64, message: String, hint: &str) -> PluginError {
    let mut fields = Map::new();
    fields.insert("number".to_owned(), json!(number));
    PluginError {
        code: "github::merge::pull".to_owned(),
        message,
        fields,
        hint: Some(hint.to_owned()),
    }
}

/// Whether `commit` is a full 40-hex commit name.
pub(crate) fn is_full_commit(commit: &str) -> bool {
    commit.len() == 40
        && commit
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether GitHub says pull request `number` of `repository`, at `url`,
/// merged. gh exits 0 when a merge queue only queued it, so its exit code
/// alone does not say.
fn merged(host: &dyn Host, repository: &str, number: u64, url: &str) -> Result<bool, PluginError> {
    let lead = format!(
        "the merge of pull request {url} was already sent, so do not merge it again; look on \
         GitHub whether it merged, then run `board changes advance` for its change {SAME_BOARD}"
    );
    let endpoint = format!("repos/{repository}/pulls/{number}");
    let answer = gh::api(host, &endpoint).map_err(|error| after_sent(&lead, url, error))?;
    let Some(pull) = answer else {
        let error = gh::failed(
            &endpoint,
            "answered 404",
            "check the pull request on GitHub",
        );
        return Err(after_sent(&lead, url, error));
    };
    Ok(pull.get("merged").and_then(Value::as_bool) == Some(true))
}

/// The board the command runs in, opened again as `board changes next`
/// and `board changes advance` there open it: it reads each mount at its
/// pin and may write, even when the command reads a mount at a checkout.
pub(crate) fn own(host: &dyn Host) -> Result<Box<dyn Host + '_>, PluginError> {
    (host.board(&Elsewhere::Directory(PathBuf::from("."))))
        .map_err(|refusal| PluginError::board_refused("github", "-C .", &refusal))
}

/// Whether `personal` holds a change at `path`.
fn holds_change(personal: &dyn Host, path: &str) -> bool {
    let Ok(logical) = path.parse::<LogicalPath>() else {
        return false;
    };
    let record = (personal.get_each(&[logical]).ok())
        .and_then(|answers| answers.into_iter().next()?.ok())
        .and_then(|report| report.record.ok());
    (record.as_ref())
        .and_then(|record| record.get("$type")?.as_str())
        .is_some_and(|kind| kind.starts_with("changes/change/"))
}

/// Runs `changes.<capability>` in `host`'s board with `path`.
fn changes(
    host: &dyn Host,
    capability: &str,
    path: &str,
) -> Result<Value, Box<board_model::Refusal>> {
    let target: Target = format!("changes.{capability}")
        .parse()
        .expect("changes.<capability> is <plugin>.<capability>");
    (host.call(&target, &json!({"path": path}))).map(|report| report.output)
}

/// Refuses with `github::merge::gate` unless the change at `path` is in
/// its land phase and no blocking check of its gate is missing. When
/// `host` holds no change there, the hint names `--personal` only when
/// `personal` holds one.
fn gate(host: &dyn Host, personal: &dyn Host, path: &str) -> Result<(), PluginError> {
    let output = changes(host, "next", path).map_err(|refusal| {
        let mut error = PluginError::board_refused("github", "call", &refusal);
        if refusal.code.as_str() == "changes::change::not_found" {
            let personal = if holds_change(personal, path) {
                "the personal board holds this change, so add `--personal`; otherwise, "
            } else {
                ""
            };
            error.hint = Some(format!(
                "merge reads the change in the board the command runs in; {personal}check the \
                 path with `board changes open`, or run in the board that holds the change with \
                 `-C <board>`"
            ));
        }
        error
    })?;
    let next = Next::deserialize(&output).map_err(|error| PluginError {
        code: "github::merge::unreadable".to_owned(),
        message: format!("changes.next gave output this plugin cannot read: {error}"),
        fields: Map::new(),
        hint: Some("update Board so its github and changes plugins agree".to_owned()),
    })?;
    let blocking: Vec<Gated> = (next.gate.into_iter())
        .filter(|check| check.status == "missing" && check.blocks)
        .collect();
    let missing: Vec<&str> = blocking.iter().map(|check| check.check.as_str()).collect();
    if next.phase == LAND && missing.is_empty() && next.stop.is_none() {
        return Ok(());
    }
    let why = if let Some(stop) = &next.stop {
        format!("a run of it is set to stop at {stop}; end the run with `board changes stop` first")
    } else if next.phase == LAND {
        format!("its land gate misses {}", missing.join(", "))
    } else {
        format!("it is in its {} phase, not {LAND}", next.phase)
    };
    let mut fields = Map::new();
    fields.insert("path".to_owned(), json!(path));
    fields.insert("phase".to_owned(), json!(next.phase));
    fields.insert("missing".to_owned(), json!(missing));
    if let Some(stop) = next.stop {
        fields.insert("stop".to_owned(), stop);
    }
    let remedies: Vec<String> = (blocking.iter())
        .filter_map(|check| Some(format!("{}: {}", check.check, check.remedy.as_ref()?)))
        .collect();
    Err(PluginError {
        code: "github::merge::gate".to_owned(),
        message: format!(
            "the change at {path} cannot merge yet: {why}; run `board changes next --path {path}` \
             for the next step"
        ),
        fields,
        hint: (!remedies.is_empty()).then(|| remedies.join("; ")),
    })
}

/// The pull request to merge: `number` when given, which while the owner's
/// file binds must be one that `change`'s `pulls` names, else the change's
/// one pull request of origin's repository ([`only_pull`]).
fn chosen_pull(
    host: &dyn Host,
    board: &dyn Host,
    (change, pulls): (Option<&str>, Option<&[String]>),
    number: Option<u64>,
    place: &Origin<'_>,
) -> Result<u64, PluginError> {
    match (number, change) {
        (Some(number), Some(change)) => {
            let named = || change_pulls(board, pulls, &place.owner, &place.repo);
            crate::signed_rounds::merge_names_its_pull(host, change, number, named)?;
            Ok(number)
        }
        (Some(number), None) => Ok(number),
        (None, _) => only_pull(board, pulls, &place.owner, &place.repo),
    }
}

/// The numbers, sorted and without repeats, of the pull requests of
/// `owner`/`repo` that the readable github/pull/v2 records `pulls` names.
fn change_pulls(
    host: &dyn Host,
    pulls: Option<&[String]>,
    owner: &str,
    repo: &str,
) -> Result<Vec<u64>, PluginError> {
    let paths: Vec<LogicalPath> = (pulls.unwrap_or_default().iter())
        .filter_map(|pull| pull.parse().ok())
        .collect();
    let records = (host.get_each(&paths))
        .map_err(|error| PluginError::board_refused("github", "get", &error.refusal("get")))?
        .into_iter();
    let mut numbers: Vec<u64> = (records.filter_map(|answer| answer.ok()?.record.ok()))
        .filter_map(|record| Named::of(&record).ok())
        .filter(|named| named.pull)
        .filter(|named| named.owner.eq_ignore_ascii_case(owner))
        .filter(|named| named.repo.eq_ignore_ascii_case(repo))
        .map(|named| named.number)
        .collect();
    numbers.sort_unstable();
    numbers.dedup();
    Ok(numbers)
}

/// The number of the one pull request of `owner`/`repo` among the
/// `github/pull/v2` records `pulls` names in `host`, or
/// `github::merge::number` saying why there is none: no change was named
/// (`pulls` is `None`), the change records no readable one of this
/// repository, or several. The land gate already refuses a change with no
/// pull request, or one whose recorded pull request is missing. A record
/// keeps owner and repository in lower case, and GitHub matches them
/// without case, so they compare so here.
fn only_pull(
    host: &dyn Host,
    pulls: Option<&[String]>,
    owner: &str,
    repo: &str,
) -> Result<u64, PluginError> {
    let numbers = change_pulls(host, pulls, owner, repo)?;
    if let [number] = numbers[..] {
        return Ok(number);
    }
    let message = match pulls {
        None => "merge needs the pull request to merge; pass --change /changes/<name> or \
                 --number <n>"
            .to_owned(),
        Some(_) if numbers.is_empty() => format!(
            "the change records no readable github/pull/v2 record of {owner}/{repo}; migrate a \
             github/pull/v1 record with `board github migrate --apply`, or pass --number <n>"
        ),
        Some(_) => {
            let list: Vec<String> = numbers.iter().map(|number| format!("#{number}")).collect();
            format!(
                "the change records several pull requests of {owner}/{repo}, {}; pass --number \
                 <n> for the one to merge",
                list.join(", ")
            )
        }
    };
    let mut fields = Map::new();
    fields.insert("pulls".to_owned(), json!(numbers));
    Err(PluginError {
        code: "github::merge::number".to_owned(),
        message,
        fields,
        hint: Some("pass --number <n>, the pull request's number".to_owned()),
    })
}

/// The change at `path` once the repository its mount checks out is the
/// checkout's and its land gate passes. The repository check comes first,
/// so a change of another repository is refused as such; a change `board`
/// does not hold is left to the gate, whose refusal says where to look.
fn gated_change(
    host: &dyn Host,
    board: &dyn Host,
    place: &Origin<'_>,
    path: &str,
    aim: Aim<'_>,
) -> Result<Recorded, PluginError> {
    let recorded = match recorded_change(board, path) {
        Ok(found) => found,
        Err(error) => {
            gate(board, &*place.personal, path)?;
            return Err(error);
        }
    };
    aimed::of_change(host, board, "merge", aim, &recorded.2, &place.repository())?;
    gate(board, &*place.personal, path)?;
    Ok(recorded)
}

/// What a change records that merge and ci read: its head commit, if any,
/// its pull requests, its mount in the board that holds it, and its suite,
/// if any.
type Recorded = (Option<String>, Vec<String>, Mount, Option<String>);

/// What the change at `path` records.
pub(crate) fn recorded_change(host: &dyn Host, path: &str) -> Result<Recorded, PluginError> {
    let refused =
        |refusal: &board_model::Refusal| PluginError::board_refused("github", "get", refusal);
    let logical: LogicalPath = path.parse().map_err(|_| {
        head_refused(format!(
            "{path} is not a logical path; name the change as /changes/<name>"
        ))
    })?;
    let mut answers = (host.get_each(&[logical]))
        .map_err(|error| refused(&error.refusal("get")))?
        .into_iter();
    let report = answers
        .next()
        .expect("get_each answers each path asked")
        .map_err(|error| refused(&error.refusal("get")))?;
    let record = report.record.map_err(|refusal| refused(&refusal))?;
    let text = |key| record.get(key).and_then(Value::as_str).map(str::to_owned);
    let pulls = (record.get("pulls").and_then(Value::as_array).into_iter())
        .flatten()
        .filter_map(|pull| pull.as_str().map(str::to_owned));
    let mount = Mount::of_change(text("mount"), &report.location.board.repository);
    Ok((text("head"), pulls.collect(), mount, text("suite")))
}

/// Moves the change at `path` to its next phase after its pull request at
/// `url` merged, and returns that phase.
fn advance(host: &dyn Host, path: &str, url: &str) -> Result<String, PluginError> {
    let lead = format!(
        "pull request {url} was already merged, so do not merge it again; run `board changes \
         advance --path {path}` {SAME_BOARD}"
    );
    let moved = changes(host, "advance", path).map_err(|refusal| {
        let mut error = PluginError::board_refused("github", "call", &refusal);
        "github::merge::advance".clone_into(&mut error.code);
        after_sent(&lead, url, error)
    })?;
    Ok((moved.get("to").and_then(Value::as_str))
        .unwrap_or_default()
        .to_owned())
}

/// `github::merge::change`: `path` is not under /changes/, so it names no
/// change of the board the command runs in.
fn not_a_change(path: &str) -> PluginError {
    let mut fields = Map::new();
    fields.insert("path".to_owned(), json!(path));
    PluginError {
        code: "github::merge::change".to_owned(),
        message: format!(
            "{path} is not a change of this board; a board's own changes are at \
             /changes/<name>, and a change is merged in the board that holds it"
        ),
        fields,
        hint: Some(
            "run `board -C <that board's directory> github merge ... --change /changes/<name>`"
                .to_owned(),
        ),
    }
}

/// `github::merge::head`, saying `message`.
fn head_refused(message: String) -> PluginError {
    PluginError {
        code: "github::merge::head".to_owned(),
        message,
        fields: Map::new(),
        hint: None,
    }
}
