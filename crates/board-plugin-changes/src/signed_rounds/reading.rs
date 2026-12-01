//! Whether a board is on: its `/settings/signed-rounds` record says on, or
//! the newest approval of the owner's for `changes.signed-rounds` on the
//! board's root, by its signed `set`, says on. The reading is made on each
//! run and never cached.
//!
//! Rewriting, removing or replaying the record therefore leaves an
//! approved `on` in force; only a newer approved `off` turns the board off.
//! An `off` whose `set` is more than [`AHEAD`] after the reading clock is
//! ignored, so an approval dated in the future cannot win every later
//! comparison. Anything Board cannot read or confirm reads as on.

use std::path::Path;
use std::time::{Duration, SystemTime};

use board_model::{Code, Effect, Refusal};
use board_ops::{Elsewhere, Host, Shown};
use board_plugin::shape::Record;
use serde_json::Value;

use super::newest::{Newest, newest};
use super::{CAPABILITY, UNREADABLE};
use crate::PLUGIN;
use crate::board::{body, readable, rows, text};
use crate::records::{SIGNED_ROUNDS_PATH, SignedRoundsRecord, Switch};
use crate::round::{self, root_of};

/// How far after the reading clock an approved `off` may be dated and still
/// count: a clock a little fast on another Mac is allowed, a date far
/// ahead is not.
pub(crate) const AHEAD: Duration = Duration::from_mins(10);

/// Every pending or answered `changes.signed-rounds` effect in the personal
/// board, degraded or not, with Board's code for a degraded one.
const ASKED: &str = "SELECT logical, body, code FROM records \
     WHERE type = 'board/effect/v1' \
     AND (logical LIKE '/effects/answered/%' OR logical LIKE '/effects/pending/%') \
     AND json_extract(CASE WHEN json_valid(body) THEN body END, '$.op') \
     = 'changes.signed-rounds'";

/// Every answered effect file in the personal board that Board cannot read
/// as a record, such as one that is not valid JSON or holds merge conflict
/// markers, or that is degraded, with Board's code for it.
const BROKEN: &str = "SELECT logical, code FROM entries \
     WHERE logical LIKE '/effects/answered/%' AND path LIKE '%.json' \
     AND (type IS NULL OR status = 'degraded')";

/// Whether the board's owner checks need signed rounds, why, and, when it
/// reads on because Board could not read or confirm something, what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reading {
    pub(crate) state: Switch,
    pub(crate) why: String,
    pub(crate) unread: Option<String>,
}

impl Reading {
    /// Whether the board is on.
    pub(crate) fn on(&self) -> bool {
        self.state == Switch::On
    }
}

/// What the board holds at `/settings/signed-rounds`.
#[derive(Clone, Debug)]
pub(crate) enum Held {
    Absent,
    /// A readable record: its state and its `set`.
    Holds(Switch, String),
    /// Anything that is not a readable `changes/signed-rounds/v1`, and why.
    Unreadable(String),
}

/// One `changes.signed-rounds` effect for the board's root: its id, the
/// record it shows, the state and time that record gives, and whether the
/// owner has answered it.
#[derive(Clone, Debug)]
pub(crate) struct Asked {
    pub(crate) id: String,
    pub(crate) record: Value,
    pub(crate) state: Switch,
    pub(crate) set: String,
    /// When Board first asked the owner, as the effect records it.
    pub(crate) requested: Option<String>,
    pub(crate) answered: bool,
    /// Why Board cannot read this answered effect, when it is degraded or
    /// does not parse; it may be the owner's approval of `on`.
    pub(crate) unreadable: Option<String>,
}

/// What `Host::decided` found of one answered effect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Approved,
    /// Not answered, or answered without a signature Board accepts as one.
    Unanswered,
    Refused,
    /// Board could not confirm it, and why.
    Unconfirmed(String),
}

/// Whether the board `host` reads, whose root is `root`, is on at `now`.
pub(crate) fn read(host: &dyn Host, root: &str, now: SystemTime) -> Reading {
    let record = held(host);
    let approvals = asked(host, root).map(|found| {
        (found.into_iter())
            .filter(|each| each.answered)
            .map(|each| {
                let verdict = verdict(host, &each);
                (each, verdict)
            })
            .collect::<Vec<_>>()
    });
    judge(&record, approvals.as_deref(), now)
}

/// What the board holds at `/settings/signed-rounds`, as `wip_limit` reads
/// `/settings/changes`.
pub(crate) fn held(host: &dyn Host) -> Held {
    let sql = format!(
        "SELECT e.kind, e.type, e.code, b.body FROM entries AS e \
         LEFT JOIN bodies AS b ON b.blob = e.blob WHERE e.logical = {} ORDER BY e.path LIMIT 1",
        board_ops::literal(SIGNED_ROUNDS_PATH)
    );
    let found = match rows(host, &sql) {
        Ok(found) => found,
        Err(error) => return Held::Unreadable(format!("{} {}", error.code, error.message)),
    };
    let Some(row) = found.first() else {
        return Held::Absent;
    };
    let (kind, record_type, code) = (text(row.first()), text(row.get(1)), row.get(2));
    let why = if kind != Some("record") {
        format!("is a {} file, not a record", kind.unwrap_or("unknown"))
    } else if record_type != Some(SignedRoundsRecord::TYPE) {
        format!(
            "holds a {} record, not a {}",
            record_type.unwrap_or("typeless"),
            SignedRoundsRecord::TYPE
        )
    } else if !readable(code) {
        format!("is degraded with {}", text(code).unwrap_or_default())
    } else {
        let parsed = serde_json::from_value::<SignedRoundsRecord>(Value::Object(body(row.get(3))));
        match parsed {
            Ok(record) => return Held::Holds(record.state, record.set),
            Err(error) => format!("does not parse: {error}"),
        }
    };
    Held::Unreadable(format!("{SIGNED_ROUNDS_PATH} {why}"))
}

/// Every pending or answered `changes.signed-rounds` effect in the personal
/// board for the board whose root is `root`. The personal board is read
/// only when it is the one the known boards file in the owner's passwd
/// home names, which `HOME` and the XDG variables do not move, as the
/// allowed signers file is found; `Host::decided` confirms each approval
/// in the same board. `Err` says why Board could not read them: no
/// personal board is named there or for this run, it cannot be opened, or
/// the two differ. The board then reads on, so a caller cannot hide the
/// owner's approvals by pointing Board at another known boards file.
pub(crate) fn asked(host: &dyn Host, root: &str) -> Result<Vec<Asked>, String> {
    let owners = host.owners_personal().map_err(|refusal| {
        format!(
            "Board found no personal board in the owner's known boards file, in the home \
             the passwd entry names: {}",
            said(&refusal)
        )
    })?;
    let personal = host
        .board(&Elsewhere::Personal)
        .map_err(|refusal| said(&refusal))?;
    let named = round::host_root(personal.as_ref()).map_err(|error| error.message)?;
    if named != root_of(&owners) {
        return Err(format!(
            "the personal board this run names, {named}, is not {}, the one the known boards \
             file in the owner's passwd home names",
            root_of(&owners)
        ));
    }
    let found = rows(personal.as_ref(), ASKED).map_err(|error| error.message)?;
    let mut all = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for row in &found {
        let (Some(logical), Some(body)) = (text(row.first()), text(row.get(1))) else {
            continue;
        };
        seen.insert(logical);
        let read = readable(row.get(2))
            .then(|| parsed(logical, body))
            .flatten();
        match read {
            Some((each, named)) => match same_directory(&named, root) {
                Same::Yes => all.push(each),
                // The board it names cannot be found, so it may be this
                // one: an answered `on` is read as one Board cannot confirm.
                Same::Unknown if each.answered && each.state == Switch::On => all.push(Asked {
                    unreadable: Some(format!(
                        "the board it names, {named}, cannot be found, so Board cannot tell \
                         whether it is this board"
                    )),
                    ..each
                }),
                Same::No | Same::Unknown => {}
            },
            None => all.extend(unparsed(logical, body, row.get(2), root)),
        }
    }
    // A file Board cannot read, and the query of `ASKED` therefore did not
    // judge, may be the owner's approval of `on` for any board, so every
    // board read through this personal board reads on until it is fixed.
    let broken = rows(personal.as_ref(), BROKEN).map_err(|error| error.message)?;
    for row in &broken {
        let Some(logical) = text(row.first()).filter(|logical| !seen.contains(logical)) else {
            continue;
        };
        let Some((_, id)) = logical.rsplit_once('/') else {
            continue;
        };
        let code = text(row.get(1)).unwrap_or("no type");
        all.push(Asked {
            id: id.to_owned(),
            record: Value::Null,
            state: Switch::On,
            set: String::new(),
            requested: None,
            answered: true,
            unreadable: Some(format!("its file is not a record Board can read ({code})")),
        });
    }
    Ok(all)
}

/// Whether an effect's board and this board are the same directory.
#[derive(Debug, PartialEq, Eq)]
enum Same {
    Yes,
    No,
    /// Board cannot read one of them, so it cannot tell.
    Unknown,
}

/// Whether the board root `named` is the directory `root`, by its device
/// and inode, so the same directory reached by another path, such as
/// macOS's `/System/Volumes/Data` firmlink, which canonicalizing keeps,
/// still matches. When either cannot be read, equal canonical paths match
/// and anything else is unknown.
fn same_directory(named: &str, root: &str) -> Same {
    use std::os::unix::fs::MetadataExt as _;
    let identity = |path: &str| {
        std::fs::metadata(path)
            .ok()
            .map(|meta| (meta.dev(), meta.ino()))
    };
    match (identity(named), identity(root)) {
        (Some(named), Some(root)) if named == root => Same::Yes,
        (Some(_), Some(_)) => Same::No,
        _ if root_of(Path::new(named)) == root => Same::Yes,
        _ => Same::Unknown,
    }
}

/// An answered effect at `logical` whose body is `body` that Board cannot
/// read, degraded with `code` or not parsing as this plugin's effect, when
/// the board it names is the one at `root` or it names none: it may be the
/// owner's approval of `on`, so it is read as one Board cannot confirm.
fn unparsed(logical: &str, body: &str, code: Option<&Value>, root: &str) -> Option<Asked> {
    let (folder, id) = logical.rsplit_once('/')?;
    if folder != "/effects/answered" {
        return None;
    }
    let value: Value = serde_json::from_str(body).ok()?;
    let board = value.get("board").and_then(Value::as_str);
    if board.is_some_and(|board| same_directory(board, root) == Same::No) {
        return None;
    }
    let why = if readable(code) {
        "it does not parse as a changes.signed-rounds effect kept under its own id".to_owned()
    } else {
        format!("it is degraded with {}", text(code).unwrap_or_default())
    };
    Some(Asked {
        id: id.to_owned(),
        record: Value::Null,
        state: Switch::On,
        set: String::new(),
        requested: None,
        answered: true,
        unreadable: Some(why),
    })
}

/// The effect at `logical` whose body is `body`, with the root of the board
/// it names, when it is this plugin's `changes.signed-rounds` kept under
/// its own id and shows a `changes/signed-rounds/v1`.
fn parsed(logical: &str, body: &str) -> Option<(Asked, String)> {
    let effect = Effect::from_value(&serde_json::from_str(body).ok()?).ok()?;
    let (folder, id) = logical.rsplit_once('/')?;
    if effect.op != CAPABILITY || effect.plugin.as_str() != PLUGIN || effect.id() != id {
        return None;
    }
    let record = effect.record?;
    let shown: SignedRoundsRecord = serde_json::from_value(record.clone()).ok()?;
    let asked = Asked {
        id: id.to_owned(),
        record,
        state: shown.state,
        set: shown.set,
        requested: effect.asked.clone(),
        answered: folder == "/effects/answered",
        unreadable: None,
    };
    Some((asked, root_of(Path::new(&effect.board))))
}

/// The owner's answer to `asked`, confirmed with `Host::decided` on the
/// board `host` reads, which checks the owner's signature and that the
/// effect names this board's root.
pub(crate) fn verdict(host: &dyn Host, asked: &Asked) -> Verdict {
    if let Some(why) = &asked.unreadable {
        return Verdict::Unconfirmed(format!("Board cannot read it: {why}"));
    }
    let Ok(at) = SIGNED_ROUNDS_PATH.parse() else {
        return Verdict::Unanswered;
    };
    let bytes = serde_json::to_vec(&asked.record).expect("a parsed record serializes");
    match host.decided(CAPABILITY, &at, Some(&Shown::Record(bytes))) {
        Ok(Some(_)) => Verdict::Approved,
        Ok(None) => Verdict::Unanswered,
        Err(refusal) if refusal.code.as_str() == Code::SettingsRefused.as_str() => Verdict::Refused,
        Err(refusal) => Verdict::Unconfirmed(said(&refusal)),
    }
}

/// Board's refusal as one line.
fn said(refusal: &Refusal) -> String {
    format!("{} {}", refusal.code.as_str(), refusal.message)
}

/// Whether the board is on, from what it holds at `/settings/signed-rounds`
/// and the owner's answered approvals, or why Board could not read them.
pub(crate) fn judge(
    record: &Held,
    approvals: Result<&[(Asked, Verdict)], &String>,
    now: SystemTime,
) -> Reading {
    let mut unread: Vec<String> = Vec::new();
    let said_record = match record {
        Held::Absent => None,
        Held::Holds(state, _) => Some(*state),
        Held::Unreadable(why) => {
            unread.push(why.clone());
            None
        }
    };
    let Newest {
        approved,
        skipped,
        doubted,
    } = match approvals {
        Ok(approvals) => newest(approvals, now),
        Err(why) => {
            unread.push(format!("Board could not read the owner's approvals: {why}"));
            Newest::default()
        }
    };
    unread.extend(doubted);
    let mut reasons: Vec<String> = Vec::new();
    match said_record {
        Some(state) => reasons.push(format!("{SIGNED_ROUNDS_PATH} says {}", state.word())),
        None if unread.is_empty() => reasons.push(format!("no record is at {SIGNED_ROUNDS_PATH}")),
        None => {}
    }
    match approved {
        Some(each) => reasons.push(format!(
            "the owner's newest approval, {}, set {}, says {}",
            each.id,
            each.set,
            each.state.word()
        )),
        None => reasons.push("the owner has approved no state for this board".to_owned()),
    }
    reasons.extend(skipped);
    let on = !unread.is_empty()
        || said_record == Some(Switch::On)
        || approved.is_some_and(|each| each.state == Switch::On);
    let unread = (!unread.is_empty()).then(|| format!("{UNREADABLE}: {}", unread.join("; ")));
    reasons.extend(unread.clone());
    Reading {
        state: if on { Switch::On } else { Switch::Off },
        why: reasons.join("; "),
        unread,
    }
}
