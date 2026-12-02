//! What the plugin reads from the index: its controls and the files their
//! patterns match. `check` matches its patterns in Rust (see [`matched`]);
//! the other capabilities match theirs in `SQLite`, with its GLOB.

use std::collections::{BTreeMap, BTreeSet};

use board_model::{LogicalPath, parse_json};
use board_ops::{Host, Limit, PluginError, QueryReport, literal};
use board_plugin::mounted;
use board_plugin::shape::{Open, Prose};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::glob;
use crate::records::{Checker, Kind, Provides, ShowAt, Slot, rule_types};

/// Each file a pattern can match, with `full`: its display path without the
/// leading `/`, with `.json` put back when the display path dropped it. A
/// file in the own tree whose path is malformed has no display path and
/// keeps its path, so a budget never leaves it out silently. A query names
/// it with `files AS {FILES}`, and adds MATERIALIZED where it compares every
/// file with every pattern, so each row is computed once. Without
/// MATERIALIZED, a lookup of one file uses the index on its source and path.
pub(crate) const FILES: &str = "(SELECT *, COALESCE(substr(logical, 2) \
    || CASE WHEN substr(logical, -length(path) - 1) = '/' || path THEN '' ELSE '.json' END, \
    CASE source WHEN 'worktree' THEN path END) AS full FROM entries WHERE kind != 'pointer')";

/// The first two columns of each row of `sql` that holds a string in both.
pub(crate) fn string_pairs<C: FromIterator<(String, String)>>(
    host: &dyn Host,
    sql: &str,
) -> Result<C, PluginError> {
    Ok((rows(host, sql)?.rows.into_iter())
        .filter_map(|row| match <[Value; 2]>::try_from(row) {
            Ok([Value::String(first), Value::String(second)]) => Some((first, second)),
            _ => None,
        })
        .collect())
}

/// Whether Board reads a record as valid, as an SQL condition: it marks
/// it ok, or degraded only because a reference dangles, could not be read
/// through a mount, reaches the wrong type or reaches through a mount,
/// which Board checks only of a valid record. A macro, so `concat!` builds
/// queries with it.
macro_rules! readable {
    () => {
        "(status = 'ok' OR code IN ('board::ref::dangling', 'board::ref::unreadable', \
         'board::ref::wrong_type', 'board::ref::through_mount'))"
    };
}
pub(crate) use readable;

/// Every valid control in the board's own tree, as [`readable`] reads it.
const CONTROLS: &str = concat!(
    "SELECT logical, body FROM records WHERE type IN ",
    rule_types!(),
    " AND source = 'worktree' AND ",
    readable!()
);

/// Where the imposed set's registrations live in the board asked, as a
/// literal. A macro, so `concat!` builds queries with it.
macro_rules! imposed {
    () => {
        "/rules/imposed"
    };
}

/// Each control in the board's own tree that Board marks degraded, by its
/// logical path, or by its path when it has none. A rule registered against
/// a workflow stage under the imposed set's root is left out when it is
/// [`readable`] and its `provides.file` names no entry, because `for-stage`
/// reports that missing file as one row. Any other degraded stage rule,
/// such as one outside the imposed set or one whose `sources` dangles, is
/// listed.
const DEGRADED: &str = concat!(
    "SELECT COALESCE(logical, path), code FROM records r WHERE type IN ",
    rule_types!(),
    " AND status != 'ok' AND source = 'worktree' AND NOT (",
    readable!(),
    " AND substr(logical, 1, length('",
    imposed!(),
    "/')) = '",
    imposed!(),
    "/' AND CASE WHEN json_valid(body) THEN json_type(body, '$.show') END IS 'object'",
    " AND NOT EXISTS (SELECT 1 FROM entries e WHERE e.logical = ",
    "json_extract(r.body, '$.provides.file')))",
    " ORDER BY logical"
);

/// Every readable rule under the imposed set's root, with its body and,
/// when Board marks it degraded, its code.
const REGISTRATIONS: &str = concat!(
    "SELECT logical, body, CASE WHEN status != 'ok' THEN code END FROM records WHERE type IN ",
    rule_types!(),
    " AND source = 'worktree' AND ",
    readable!(),
    " AND substr(logical, 1, length('",
    imposed!(),
    "/')) = '",
    imposed!(),
    "/'"
);

/// A rule as the board's own copy of the schema admits it, which equals
/// the shipped one, or Board refuses the call. A rule of the type before
/// the rename names its checker `rule`.
#[derive(Deserialize)]
pub(crate) struct Control {
    pub(crate) requirement: String,
    pub(crate) purpose: String,
    pub(crate) summary: Option<String>,
    pub(crate) applies_to: Option<Vec<String>>,
    pub(crate) paths: Option<Vec<String>>,
    #[serde(alias = "rule")]
    pub(crate) checker: Option<Checker>,
    kind: Option<Open<Kind>>,
    show: Option<Open<ShowAt>>,
    owed_by: Option<String>,
    pub(crate) judged_by: Option<String>,
}

impl Control {
    /// The control's kind, `standing` when left out or when it holds a
    /// value this Board does not know, such as one an edited copy of the
    /// schema admits.
    pub(crate) fn kind(&self) -> Kind {
        (self.kind.as_ref().and_then(Open::known).copied()).unwrap_or_default()
    }

    /// When the mod shows this control, its default applied. A value this
    /// Board does not know, such as one an edited copy of the schema
    /// admits, reads as `start`, the first point it is shown.
    pub(crate) fn show(&self) -> ShowAt {
        let show = (self.show.as_ref()).map(|show| show.known().copied().unwrap_or(ShowAt::Start));
        ShowAt::effective(show, self.kind(), self.measured())
    }

    /// What left an obligation owed; none for a standing control, whose
    /// `owed_by` `check` warns of.
    pub(crate) fn owed(&self) -> Option<String> {
        (self.kind() == Kind::Obligation)
            .then(|| self.owed_by.clone())
            .flatten()
    }

    /// Whether the control names what left it owed, standing or not.
    pub(crate) fn names_owed_by(&self) -> bool {
        self.owed_by.is_some()
    }

    /// Whether the control is standing and yet names what left it owed.
    pub(crate) fn owed_though_standing(&self) -> bool {
        self.kind() == Kind::Standing && self.owed_by.is_some()
    }

    /// The files a pattern rule's `except` leaves out, as GLOB patterns
    /// from the board's root; none for any other rule.
    pub(crate) fn except(&self) -> &[String] {
        match &self.checker {
            Some(Checker::Pattern(rule)) => rule.except.as_deref().unwrap_or_default(),
            _ => &[],
        }
    }

    /// Whether `check` measures the control: it has a budget, version or
    /// zero rule this Board can apply.
    pub(crate) fn measured(&self) -> bool {
        self.reads_files() || matches!(self.checker, Some(Checker::Zero(_)))
    }

    /// Whether `check` measures the control's files: it has a budget or a
    /// version rule this Board can apply. A zero rule reads a suite's runs.
    pub(crate) fn reads_files(&self) -> bool {
        (self.checker.as_ref()).is_some_and(|checker| {
            matches!(checker, Checker::Budget(_) | Checker::Version(_)) && checker.applies()
        })
    }
}

/// One file a control's pattern matches, and whether Board can read it.
pub(crate) struct Match {
    pub(crate) control: String,
    pub(crate) file: File,
    pub(crate) health: Health,
}

/// A matched file by its display path, or, for a file in the board's own
/// tree whose path is malformed and which so has none, by its path from the
/// board's root. Board marks such a file degraded.
pub(crate) enum File {
    Named(LogicalPath),
    Unnamed(String),
}

/// Whether Board reads a file whole, or marks it degraded with a code.
pub(crate) enum Health {
    Whole,
    Degraded(Option<String>),
}

/// The rows of `sql`, every one of them.
pub(crate) fn rows(host: &dyn Host, sql: &str) -> Result<QueryReport, PluginError> {
    (host.query(sql, Limit::ALL))
        .map_err(|error| PluginError::board_refused("rules", "query", &error.refusal()))
}

/// The first column of each row of `sql` that holds a string there.
pub(crate) fn first_strings<C: FromIterator<String>>(
    host: &dyn Host,
    sql: &str,
) -> Result<C, PluginError> {
    Ok((rows(host, sql)?.rows.into_iter())
        .filter_map(|row| match row.into_iter().next() {
            Some(Value::String(text)) => Some(text),
            _ => None,
        })
        .collect())
}

/// Every valid control in the board's own tree, by its logical path,
/// except a rule registered against a workflow stage, whose `show` is an
/// object: only `for-stage` gives one, so `check`, `for-path`, the mod and
/// the other capabilities never list it.
pub(crate) fn controls(host: &dyn Host) -> Result<BTreeMap<String, Control>, PluginError> {
    Ok((records(host)?.into_iter())
        .filter(|(_, record)| !staged(record))
        .filter_map(|(logical, record)| Some((logical, Control::deserialize(&record).ok()?)))
        .collect())
}

/// Every valid rule in the board's own tree, by its logical path, as JSON.
fn records(host: &dyn Host) -> Result<Vec<(String, Value)>, PluginError> {
    let report = rows(host, CONTROLS)?;
    Ok((report.rows.into_iter())
        .filter_map(|row| match <[Value; 2]>::try_from(row) {
            Ok([Value::String(logical), Value::String(body)]) => {
                Some((logical, parse_json(body.as_bytes()).ok()?))
            }
            _ => None,
        })
        .collect())
}

/// Whether `record` is registered against a workflow stage: its `show` is
/// an object.
fn staged(record: &Value) -> bool {
    record.get("show").is_some_and(Value::is_object)
}

/// A rule registered against a workflow stage, as `for-stage` reads it,
/// with Board's code when it marks the rule degraded.
#[derive(Deserialize)]
pub(crate) struct Registration {
    pub(crate) requirement: String,
    pub(crate) summary: Option<String>,
    pub(crate) show: Slot,
    pub(crate) provides: Provides,
    #[serde(skip)]
    pub(crate) degraded: Option<String>,
}

/// Each readable rule under the imposed set's root registered against a
/// workflow stage, by its logical path. One that a schema this Board does
/// not ship admits, such as one with an unknown stage or no `provides`, is
/// left out; Board's own schema refuses it, so `check` reports it.
pub(crate) fn registrations(
    host: &dyn Host,
) -> Result<BTreeMap<String, Registration>, PluginError> {
    Ok((rows(host, REGISTRATIONS)?.rows.into_iter())
        .filter_map(|row| {
            let [Value::String(logical), Value::String(body), code] =
                <[Value; 3]>::try_from(row).ok()?
            else {
                return None;
            };
            let record = parse_json(body.as_bytes()).ok()?;
            if !staged(&record) {
                return None;
            }
            let mut registration = Registration::deserialize(&record).ok()?;
            registration.degraded = code.as_str().map(str::to_owned);
            Some((logical, registration))
        })
        .collect())
}

/// Each control in the board's own tree that Board marks degraded, with
/// its code, by path.
pub(crate) fn degraded(host: &dyn Host) -> Result<Vec<(String, Value)>, PluginError> {
    let report = rows(host, DEGRADED)?;
    Ok((report.rows.into_iter())
        .filter_map(|row| match <[Value; 2]>::try_from(row) {
            Ok([Value::String(logical), code]) => Some((logical, code)),
            _ => None,
        })
        .collect())
}

/// Each of `controls` and each file one of its patterns matches, of the
/// files at or under `scope`, ordered by control and then by each file's
/// `full` path and source, with a file that several of a control's
/// patterns match listed once. A pattern matches a file's `full` path (see
/// [`FILES`]) as `SQLite`'s GLOB would, so files in mounted boards match by
/// their display path through the mount. A pointer's file holds where it
/// leads, never what a budget counts, so no pattern matches one. Under `/`
/// every file is listed; under another path only the files there are. A
/// file with no display path lies under `/` alone.
///
/// One query lists the files and Rust compares them with the patterns,
/// because comparing every file with every pattern in `SQLite` passes the
/// query time limit on a board that mounts many repositories. The files are
/// sorted by `full`, so each pattern is compared only with the files that
/// start with its literal prefix.
pub(crate) fn matched(
    host: &dyn Host,
    scope: &LogicalPath,
    controls: &BTreeMap<String, Control>,
) -> Result<Vec<Match>, PluginError> {
    let within = if *scope == LogicalPath::root() {
        String::new()
    } else {
        let exact = literal(scope.as_str());
        let beneath = literal(&format!("{}/", scope.as_str()));
        format!(" AND (logical = {exact} OR substr(logical, 1, length({beneath})) = {beneath})")
    };
    let sql = format!(
        "SELECT COALESCE(logical, full), status, code, full, source FROM {FILES} \
         WHERE full IS NOT NULL{within}"
    );
    let mut files: Vec<Listed> = (rows(host, &sql)?.rows.into_iter())
        .filter_map(|row| match <[Value; 5]>::try_from(row) {
            Ok(
                [
                    Value::String(shown),
                    status,
                    code,
                    Value::String(full),
                    source,
                ],
            ) => Some(Listed {
                shown,
                whole: status == "ok",
                code: code.as_str().map(str::to_owned),
                full,
                source: source.as_str().map(str::to_owned),
            }),
            _ => None,
        })
        .collect();
    files.sort_by(|one, other| (&one.full, &one.source).cmp(&(&other.full, &other.source)));
    let mut found = Vec::new();
    for (logical, control) in controls {
        let mut reached = BTreeSet::new();
        let except = control.except();
        for pattern in control.paths.iter().flatten() {
            let prefix = glob::prefix(pattern);
            let first = files.partition_point(|file| file.full.as_str() < prefix);
            let candidates = (files[first..].iter().enumerate())
                .take_while(|(_, file)| file.full.starts_with(prefix));
            for (at, file) in candidates {
                let left_out = || except.iter().any(|left| glob::glob(left, &file.full));
                if glob::glob(pattern, &file.full) && !left_out() {
                    reached.insert(first + at);
                }
            }
        }
        found.extend(reached.into_iter().map(|at| {
            let file = &files[at];
            Match {
                control: logical.clone(),
                file: match file.shown.parse() {
                    Ok(path) => File::Named(path),
                    Err(_) => File::Unnamed(file.shown.clone()),
                },
                health: if file.whole {
                    Health::Whole
                } else {
                    Health::Degraded(file.code.clone())
                },
            }
        }));
    }
    Ok(found)
}

/// A file as [`matched`] lists it: by its display path or, with none, its
/// `full` path, whether Board reads it whole, its code when not, its
/// `full` path and its source.
struct Listed {
    shown: String,
    whole: bool,
    code: Option<String>,
    full: String,
    source: Option<String>,
}

/// Each mount in the board by its display path, and the commit read there.
pub(crate) const MOUNTS: &str = "SELECT e.logical, m.target FROM mounts m \
    JOIN entries e ON e.source = m.source AND e.path = m.path \
    WHERE m.target IS NOT NULL AND e.logical IS NOT NULL";

/// The rules the mounts in `holding` hold themselves, as `check`,
/// `for-path` and `for-paths` apply them beside the board's: each valid one
/// by its logical path, its patterns read from its mount's root; each one
/// Board marks degraded, with its code; and each board rule that hides a
/// repository's copy of itself, with that copy's path.
#[derive(Default)]
pub(crate) struct Own {
    pub(crate) controls: BTreeMap<String, Control>,
    pub(crate) degraded: Vec<(String, Value)>,
    pub(crate) shadows: BTreeMap<String, String>,
    /// Each mount read whose commit Board cannot read, with Board's code.
    pub(crate) unread: Vec<(String, String)>,
}

impl Own {
    /// The path of the repository's rule that the board rule at `logical`
    /// hides, when it hides one.
    pub(crate) fn shadowed(&self, logical: &str) -> Option<String> {
        self.shadows.get(logical).cloned()
    }

    /// A warning for each mount read whose commit Board cannot read, coded
    /// as Board codes the mount, so a reader knows its rules are missing.
    pub(crate) fn warnings(&self) -> Vec<Warning> {
        (self.unread.iter())
            .map(|(mount, code)| Warning {
                code: code.clone(),
                detail: format!(
                    "Board cannot read the mount at {mount} ({code}), so the rules the \
                     repository there holds itself are not listed; run `board mount update` \
                     on it, then ask again"
                ),
            })
            .collect()
    }

    /// Moves each own control into `controls`, which holds the board's.
    pub(crate) fn merge_into(&mut self, controls: &mut BTreeMap<String, Control>) {
        controls.append(&mut self.controls);
    }
}

/// Something a capability says of the rules it read without failing the
/// call: a code and a sentence on what it means.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Warning {
    pub(crate) code: String,
    #[schemars(with = "Prose")]
    pub(crate) detail: String,
}

/// Which mounts' own rules to read: each mount that holds one of `holding`,
/// display paths, and each mount whose display path starts with one of
/// `beneath`, as text. With `held`, a mount in `beneath` is read only when
/// some mount holds one of `holding`.
pub(crate) struct Mounts<'a> {
    pub(crate) holding: &'a [String],
    pub(crate) beneath: &'a [String],
    pub(crate) held: bool,
}

/// `path` and each path above it, `/` left out: `/a`, `/a/b` and so on.
fn ancestors(path: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut at = String::new();
    for segment in path.split('/').filter(|segment| !segment.is_empty()) {
        at.push('/');
        at.push_str(segment);
        found.push(at.clone());
    }
    found
}

/// The rules the mounts `read` names hold themselves, in one query. A rule
/// belongs to the mount whose content holds it, so a rule a nested mount
/// holds is read only when that mount is read. A rule the mount holds at
/// `<mount>/rules/<rest>` is left out when `board` holds
/// `/rules/<mount name>/<rest>`, which hides it. A rule registered against
/// a workflow stage is left out, as [`controls`] leaves it out. No query is
/// made when `read` names no path.
pub(crate) fn own(
    host: &dyn Host,
    read: &Mounts<'_>,
    board: &BTreeMap<String, Control>,
) -> Result<Own, PluginError> {
    let mut own = Own::default();
    let mut above: Vec<String> = (read.holding.iter())
        .flat_map(|path| ancestors(path))
        .collect();
    above.sort();
    above.dedup();
    if above.is_empty() && read.beneath.is_empty() {
        return Ok(own);
    }
    // Each part names its mounts through an index on `logical`.
    let mount = "SELECT e.logical, m.target, m.code FROM entries e JOIN mounts m \
                 ON e.source = m.source AND e.path = m.path WHERE";
    let holding = if above.is_empty() {
        "0".to_owned()
    } else {
        let listed: Vec<String> = above.iter().map(|path| literal(path)).collect();
        format!("e.logical IN ({})", listed.join(", "))
    };
    let beneath: Vec<String> = (read.beneath.iter())
        .map(|prefix| starting("e.logical", prefix))
        .collect();
    let beneath = if beneath.is_empty() {
        "0".to_owned()
    } else {
        beneath.join(" OR ")
    };
    let guard = if read.held {
        " AND EXISTS (SELECT 1 FROM above)"
    } else {
        ""
    };
    let sql = format!(
        "WITH above(logical, target, code) AS ({mount} {holding}), \
         held(logical, target, code) AS (SELECT * FROM above UNION \
         {mount} ({beneath}){guard}) \
         SELECT r.logical, r.body, r.status, r.code, h.logical FROM held h \
         JOIN records r ON r.source = h.target AND r.logical > h.logical || '/' \
         AND r.logical < h.logical || '0' WHERE r.type IN {} \
         UNION ALL SELECT NULL, NULL, NULL, code, logical FROM held \
         WHERE target IS NULL ORDER BY 5, 1",
        rule_types!(),
    );
    for row in rows(host, &sql)?.rows {
        // A mount Board cannot read holds no row of `records`, so it is named.
        if let [Value::Null, _, _, code, Value::String(mount)] = &row[..] {
            let code = code.as_str().unwrap_or("board::mount::invalid").to_owned();
            own.unread.push((mount.clone(), code));
            continue;
        }
        let [
            Value::String(logical),
            body,
            status,
            code,
            Value::String(mount),
        ] = &row[..]
        else {
            continue;
        };
        let Ok(mount) = mount.parse::<LogicalPath>() else {
            continue;
        };
        if own.controls.contains_key(logical) {
            continue;
        }
        if let Some(board_copy) = board_copy(logical, &mount)
            && board.contains_key(&board_copy)
        {
            own.shadows.insert(board_copy, logical.clone());
            continue;
        }
        let record = (body.as_str()).and_then(|body| parse_json(body.as_bytes()).ok());
        if record.as_ref().is_some_and(staged) {
            continue;
        }
        let readable = status == "ok" || code.as_str().is_some_and(readable_code);
        if status != "ok" {
            own.degraded.push((logical.clone(), code.clone()));
        }
        if !readable {
            continue;
        }
        if let Some(control) = record.and_then(|record| Control::deserialize(&record).ok()) {
            own.controls
                .insert(logical.clone(), from_mount(control, &mount));
        }
    }
    own.degraded.dedup();
    Ok(own)
}

/// The rules the mounts holding `scope` hold themselves, with those of
/// each mount nested beneath `scope`. Under a path that lies in no mount,
/// such as `/`, none, and no query is made for them.
pub(crate) fn own_at(
    host: &dyn Host,
    scope: &LogicalPath,
    board: &BTreeMap<String, Control>,
) -> Result<Own, PluginError> {
    if *scope == LogicalPath::root() {
        return Ok(Own::default());
    }
    let asked = [scope.to_string()];
    let beneath = [format!("{scope}/")];
    let read = Mounts {
        holding: &asked,
        beneath: &beneath,
        held: true,
    };
    own(host, &read, board)
}

/// Whether Board marks a rule degraded only by `board::ref::unreadable`.
pub(crate) fn ref_unreadable((_, code): &(String, Value)) -> bool {
    code.as_str() == Some(board_model::Code::RefUnreadable.as_str())
}

/// An SQL condition that `column` starts with `prefix`, as a range an
/// index can read when the prefix ends in an ASCII character.
pub(crate) fn starting(column: &str, prefix: &str) -> String {
    let lower = literal(prefix);
    match prefix.chars().last() {
        Some(last) if last.is_ascii() && last != '\u{7f}' => {
            let next = char::from(u8::try_from(last).expect("an ASCII character is one byte") + 1);
            let upper = literal(&format!("{}{next}", &prefix[..prefix.len() - 1]));
            format!("({column} >= {lower} AND {column} < {upper})")
        }
        _ => format!("substr({column}, 1, length({lower})) = {lower}"),
    }
}

/// Whether a record Board marks degraded with `code` is still read, as
/// [`readable`] says.
fn readable_code(code: &str) -> bool {
    [
        "board::ref::dangling",
        "board::ref::unreadable",
        "board::ref::wrong_type",
        "board::ref::through_mount",
    ]
    .contains(&code)
}

/// The board's copy of the rule at `logical`, which the mount at `mount`
/// holds: `/rules/<mount name>/<rest>` for a rule at `<mount>/rules/<rest>`,
/// and none for a rule anywhere else.
pub(crate) fn board_copy(logical: &str, mount: &LogicalPath) -> Option<String> {
    let name = mount
        .as_str()
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())?;
    let rest = logical.strip_prefix(&format!("{}/rules/", mount.as_str()))?;
    Some(format!("/rules/{name}/{rest}"))
}

/// `control`, a rule the repository mounted at `mount` holds, with each of
/// its `paths`, a pattern rule's `except`, its `applies_to` and a zero
/// rule's `suite`, which run from
/// the repository's root, run from the board's, so a zero rule reads the
/// repository's own suite as its `judged_by` does.
pub(crate) fn from_mount(mut control: Control, mount: &LogicalPath) -> Control {
    let mount = mount.as_str();
    for pattern in control.paths.iter_mut().flatten() {
        *pattern = mounted::pattern(mount, pattern);
    }
    if let Some(Checker::Pattern(rule)) = &mut control.checker {
        for pattern in rule.except.iter_mut().flatten() {
            *pattern = mounted::pattern(mount, pattern);
        }
    }
    for target in control.applies_to.iter_mut().flatten() {
        *target = mounted::path(mount, target);
    }
    if let Some(Checker::Zero(rule)) = &mut control.checker {
        rule.suite = mounted::path(mount, &rule.suite);
    }
    control
}
