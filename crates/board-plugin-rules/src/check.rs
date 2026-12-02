//! `check`: the controls that apply under a path, each budget, version,
//! pattern and tree rule applied to the files it covers, each exists rule
//! to the repositories it names, and each zero rule against its suite's
//! latest run.

use std::collections::{BTreeMap, BTreeSet};

use board_model::LogicalPath;
use board_ops::{Absent, Host, PluginError, RefsError};
use board_plugin::shape::{self, BoardPath, Prose};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::index::{self, Control};
use crate::logical;
use crate::records::{Kind, Per, ShowAt, Unit, Version};
use crate::version;
use crate::zero;

/// Check the controls that apply to a file at or under `path`, `/` when left out.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    /// The directory or file whose controls to check, by its logical path, such as /docs; / when left out.
    #[schemars(regex(pattern = "^/"), extend("format" = "board-path"))]
    path: Option<String>,
}

/// The controls that apply under the path, by the control's path, each
/// budget and version rule measured over the files under the path.
/// `passed` is false when a budget is over its max, a file pins a version
/// older than a rule's, a pattern matches a file, a tree or exists rule
/// finds anything, a contains rule lacks an expression or reaches no file, a file is unreadable, a zero rule's state is not
/// `zero`, a marker names no obligation that lists its file, or a file an
/// obligation lists holds no marker naming it.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "CheckOutput")]
pub(crate) struct Output {
    passed: bool,
    measured: Vec<Checked>,
    versions: Vec<Pinned>,
    zeros: Vec<zero::Zeroed>,
    /// Each pattern rule with `paths`, its pattern file applied to the
    /// files it covers under the path.
    patterns: Vec<patterns::Patterned>,
    /// Each tree rule with `paths`, its docs under the path measured by
    /// level, and each exists rule that names a repository under the path
    /// or reaches a file there.
    trees: Vec<trees::Treed>,
    /// Each contains rule with `paths`, its pattern file looked for in the
    /// files it covers under the path.
    contains: Vec<contains::Contained>,
    stated: Vec<Stated>,
    read: Vec<Read>,
    /// What Board wrote nothing about but wants read: for now, a standing
    /// control that names `owed_by`.
    warnings: Vec<Warning>,
    /// The checkout Board ran from, when it differs from the commit the
    /// check read; left out when they match, under `board --checkout`, and
    /// when Board did not run from a checkout of a mount the check read.
    #[serde(skip_serializing_if = "Option::is_none")]
    checkout: Option<Unmeasured>,
    /// Each obligation that reaches a file of a mounted repository under
    /// the path, with its owed markers, and each marker no obligation
    /// lists; left out when the path holds neither.
    #[serde(skip_serializing_if = "Option::is_none")]
    owed: Option<owed::Owed>,
}

pub(crate) use crate::index::Warning;

/// A checkout of a mounted repository that Board ran from, whose HEAD is
/// not the commit the check read there or which has uncommitted changes to
/// tracked files, so the check did not measure its files.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Unmeasured {
    /// The mount, by its display path.
    #[schemars(with = "String", regex(pattern = "^/"), extend("format" = "board-path"))]
    mount: LogicalPath,
    /// The commit the check read, which the mount's pointer pins.
    #[serde(serialize_with = "hex_id")]
    #[schemars(with = "shape::ObjectId")]
    read: board_model::ObjectId,
    /// The commit HEAD names in the checkout.
    #[serde(serialize_with = "hex_id")]
    #[schemars(with = "shape::ObjectId")]
    head: board_model::ObjectId,
    /// Whether a file git tracks in the checkout differs from its HEAD;
    /// left out when HEAD is not the commit read, because the check then
    /// measured neither HEAD nor the edits, so it is not looked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    uncommitted: Option<bool>,
    /// The command that measures the checkout's HEAD.
    #[schemars(with = "Prose")]
    run: String,
    /// What the check read and what it did not measure, in prose.
    #[schemars(with = "Prose")]
    note: String,
}

/// `commit` as git writes it, in lowercase hex.
fn hex_id<S: serde::Serializer>(
    commit: &board_model::ObjectId,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_str(commit)
}

/// A source the measured and stated files came from: the board's own tree,
/// `/` with no commit, or a mount by its display path and the commit read,
/// which under `board --checkout` is the checkout's HEAD and otherwise the
/// commit the mount pins.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Read {
    #[schemars(with = "String", regex(pattern = "^/"), extend("format" = "board-path"))]
    mount: LogicalPath,
    #[serde(serialize_with = "hex")]
    #[schemars(with = "Option<shape::ObjectId>")]
    commit: Option<board_model::ObjectId>,
}

/// `commit` as git writes it, in lowercase hex, or null.
#[expect(
    clippy::ref_option,
    reason = "serde's serialize_with passes the field by reference"
)]
fn hex<S: serde::Serializer>(
    commit: &Option<board_model::ObjectId>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match commit {
        Some(commit) => serializer.collect_str(commit),
        None => serializer.serialize_none(),
    }
}

/// A version control, the files it reads under the path, each version
/// they pin that is older than `at_least`, and each file it could not read.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pinned {
    pub(crate) rule: String,
    pub(crate) requirement: String,
    pub(crate) at_least: String,
    pub(crate) files: Vec<String>,
    pub(crate) behind: Vec<FileBehind>,
    /// Every version the files pin, older or not, which `report` lists and
    /// `check` leaves out.
    #[serde(skip)]
    pub(crate) pins: Vec<FileBehind>,
    pub(crate) unreadable: Vec<Unreadable>,
    pub(crate) kind: Kind,
    pub(crate) show: ShowAt,
    /// How to close an obligation; left out for a standing control.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>")]
    pub(crate) close: Option<String>,
    /// What left an obligation owed; left out when it names nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) owed_by: Option<String>,
    /// The repository's rule that this board rule hides, by its path; left
    /// out when it hides none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<BoardPath>")]
    pub(crate) shadows: Option<String>,
}

/// A version a file pins, and its line: in `behind`, one older than the
/// rule's.
#[derive(Clone, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileBehind {
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) found: String,
}

/// A budget control and what its files under the path use: all of them
/// summed, its largest file when `per` is `file`, or its largest directory
/// when `per` is `directory`, which only then carry `per`, `largest` and
/// `over`. `unreadable` lists each file it
/// could not read, which counts nothing toward `used`.
#[derive(Serialize, JsonSchema)]
pub(crate) struct Checked {
    pub(crate) rule: String,
    pub(crate) requirement: String,
    pub(crate) budget: Unit,
    pub(crate) max: u64,
    pub(crate) used: u64,
    pub(crate) files: Vec<String>,
    pub(crate) unreadable: Vec<Unreadable>,
    pub(crate) kind: Kind,
    pub(crate) show: ShowAt,
    /// How to close an obligation; left out for a standing control.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>")]
    pub(crate) close: Option<String>,
    /// What left an obligation owed; left out when it names nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) owed_by: Option<String>,
    /// The repository's rule that this board rule hides, by its path; left
    /// out when it hides none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<BoardPath>")]
    pub(crate) shadows: Option<String>,
    #[serde(flatten)]
    pub(crate) each: Option<EachFile>,
}

/// A file a measured control reaches that Board cannot read, with Board's
/// code for why, null when it gives none.
#[derive(Clone, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Unreadable {
    pub(crate) file: String,
    pub(crate) code: Option<String>,
}

impl Checked {
    /// Whether the budget is met and every file was read.
    fn passed(&self) -> bool {
        self.used <= self.max && self.unreadable.is_empty()
    }
}

/// What a per-file or per-directory budget adds: the file or directory it
/// measured as `used`, null when it has none, and every file or directory
/// over `max`, a directory named in `file`.
#[derive(Serialize, JsonSchema)]
pub(crate) struct EachFile {
    pub(crate) per: Each,
    // `schema_of` takes null out of a field a flattened Option leaves out,
    // so this field states its null in a `oneOf`, which it keeps.
    #[schemars(schema_with = "path_or_null")]
    pub(crate) largest: Option<String>,
    pub(crate) over: Vec<FileUsed>,
}

/// `per` of a budget that limits each file or each directory on its own.
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Each {
    File,
    Directory,
}

/// What one file, or one directory, uses of a per-file or per-directory
/// budget.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileUsed {
    pub(crate) file: String,
    pub(crate) used: u64,
}

/// A control without a budget, its patterns, and how many of its files are
/// at or under the path.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Stated {
    rule: String,
    requirement: String,
    purpose: String,
    paths: Vec<String>,
    files: usize,
    kind: Kind,
    show: ShowAt,
    /// How to close an obligation; left out for a standing control.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>")]
    close: Option<String>,
    /// What left an obligation owed; left out when it names nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    owed_by: Option<String>,
    /// The repository's rule that this board rule hides, by its path; left
    /// out when it hides none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<BoardPath>")]
    shadows: Option<String>,
    /// `described` for a rule with no checker, which only a reader judges;
    /// left out for one with a checker `check` does not measure.
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<State>,
}

// A stated rule's state. No doc comment, which would describe the inlined
// enum in the output schema.
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
enum State {
    Described,
}

fn path_or_null(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"oneOf": [{"type": "string"}, {"type": "null"}]})
}

/// The controls that apply to a file at or under the path asked, `/` when
/// left out.
///
/// Under `/`, every control applies, even one that reaches no file. Under
/// another path, only those reaching a file there do. A control with a
/// budget or version rule, or a pattern rule naming `paths`, is applied to
/// its files under the path alone, so another repository's files never
/// decide one repository's check; any other, such as one with a judged
/// rule, is stated, with its patterns and the number of its files under
/// the path. A zero rule that
/// applies is measured through one `runs.latest` call for its suite. A path that names
/// a link or mount is checked where it leads. A budget over its max, a pin
/// older than a version rule's and a file Board cannot read are reported in
/// the output, and `passed` is false; none fails the call. A control Board
/// marks degraded is `rules::rule::degraded` under any path, since
/// what it applies to is unknown, unless its only fault is
/// `board::ref::unreadable`: that control is still owed, so it is checked,
/// named in a warning under any path, and `passed` is false. A file
/// reached by a reference and a
/// pattern, or through a link, counts once, and each file is read once,
/// however many controls reach it.
pub(crate) fn check(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input { path } = PluginError::read_input("rules", "check", input)?;
    let (unread, broken): (Vec<_>, Vec<_>) =
        (index::degraded(host)?.into_iter()).partition(index::ref_unreadable);
    if !broken.is_empty() {
        return Err(degraded(&broken));
    }
    let scope = scope(host, path.as_deref().unwrap_or("/"))?;
    let root = scope == LogicalPath::root();
    let mut controls = index::controls(host)?;
    let mut mounted = index::own_at(host, &scope, &controls)?;
    let (own_unread, own_broken): (Vec<_>, Vec<_>) =
        (mounted.degraded.drain(..)).partition(index::ref_unreadable);
    if !own_broken.is_empty() {
        return Err(degraded(&own_broken));
    }
    mounted.merge_into(&mut controls);
    let mounts = trees::mounts(host, &controls)?;
    let mut reached = reach(host, &scope, &controls)?;
    contains::widen(host, &scope, &mounts, &controls, &mut reached)?;
    let Reached {
        files,
        unnamed,
        unreadable,
        mut applying,
    } = reached;
    trees::add_holding(&mut applying, &controls, &mounts, &scope);
    let applying: Vec<&String> = applying.iter().collect();
    let within = readings::Reach {
        path: &scope,
        mounts: &mounts,
        files: &files,
        unreadable: &unreadable,
    };
    let FileRows {
        budgets: mut measured_controls,
        mut versions,
        patterns,
        trees: mut treed,
        contains: contained,
    } = file_rows(host, &applying, &controls, &within)?;
    let mut contained = (contained.into_iter())
        .map(|(_, applied)| applied)
        .collect::<Result<Vec<_>, _>>()?;
    let mut patterned = (patterns.into_iter())
        .map(|(_, applied)| applied)
        .collect::<Result<Vec<_>, _>>()?;
    let mut zeros = zero::zeroed(host, &applying, &controls);
    let own = root && (applying.iter()).any(|logical| unnamed.contains_key(*logical));
    let read = sources(
        host,
        applying.iter().flat_map(|logical| &files[*logical]),
        own,
    )?;
    let mut warnings: Vec<Warning> = (applying.iter())
        .filter(|logical| controls[**logical].owed_though_standing())
        .map(|logical| Warning {
            code: "rules::rule::owed_by_standing".to_owned(),
            detail: format!(
                "the control {logical} is standing and names owed_by, which only an obligation \
                 uses; set its kind to obligation or delete owed_by"
            ),
        })
        .collect();
    let owed = owed::scan(host, &scope, &controls)?;
    let unread = unreadable_controls(host, &[unread, own_unread].concat())?;
    // Every control and mount was read, and no owed marker or marked file is missing.
    let clean = unread.is_empty() && mounted.unread.is_empty() && owed.passed;
    warnings.extend(unread.into_iter().chain(mounted.warnings()));
    let stated = stated(
        &applying,
        &controls,
        &files,
        root.then_some(&unnamed),
        &mounted,
    );
    let checkout = unmeasured(host, &scope, &read, path.as_deref().unwrap_or("/"));
    let mut rows = Rows {
        budgets: &mut measured_controls,
        versions: &mut versions,
        zeros: &mut zeros,
        patterns: &mut patterned,
        trees: &mut treed,
        contains: &mut contained,
    };
    rows.name_shadows(&mounted);
    let output = Output {
        passed: clean && rows.passed(),
        measured: measured_controls,
        versions,
        zeros,
        patterns: patterned,
        trees: treed,
        contains: contained,
        stated,
        read,
        warnings,
        checkout,
        owed: owed.owed,
    };
    Ok(serde_json::to_value(output).expect("Output holds only strings, numbers and lists"))
}

/// The rows of the controls among `applying` that `check` does not
/// measure, each with the number of its files under the path; `unnamed`,
/// given only under `/`, adds those with no display path.
fn stated(
    applying: &[&String],
    controls: &BTreeMap<String, Control>,
    files: &BTreeMap<String, BTreeSet<LogicalPath>>,
    unnamed: Option<&BTreeMap<String, usize>>,
    mounted: &index::Own,
) -> Vec<Stated> {
    (applying.iter().copied())
        .filter(|logical| {
            let control = &controls[*logical];
            !control.measured()
                && !patterns::reads(control)
                && !trees::reads(control)
                && !contains::reads(control)
        })
        .map(|logical| {
            let control = &controls[logical];
            Stated {
                state: control.checker.is_none().then_some(State::Described),
                rule: logical.clone(),
                requirement: control.requirement.clone(),
                purpose: control.purpose.clone(),
                kind: control.kind(),
                show: control.show(),
                close: control.kind().close(logical),
                owed_by: control.owed(),
                shadows: mounted.shadowed(logical),
                paths: control.paths.clone().unwrap_or_default(),
                files: files[logical].len()
                    + unnamed.map_or(0, |unnamed| unnamed.get(logical).copied().unwrap_or(0)),
            }
        })
        .collect()
}

/// The display path `path` resolves to, through any link or mount.
pub(crate) fn scope(host: &dyn Host, path: &str) -> Result<LogicalPath, PluginError> {
    if path == "/" {
        return Ok(LogicalPath::root());
    }
    let refused = |error: &RefsError| PluginError::board_refused("rules", "refs", &error.refusal());
    let answers = host
        .refs(&[logical(path)?], Absent::Refuse, &[])
        .map_err(|e| refused(&e))?;
    let [answer] = <[_; 1]>::try_from(answers).expect("refs answers each path it is asked once");
    Ok(answer.map_err(|e| refused(&e))?.display)
}

/// Each of `paths`, read through one `get_each`: its bytes, or Board's code
/// for why it cannot be read.
pub(crate) fn read(
    host: &dyn Host,
    paths: BTreeSet<&LogicalPath>,
) -> Result<BTreeMap<LogicalPath, Result<Vec<u8>, String>>, PluginError> {
    if paths.is_empty() {
        return Ok(BTreeMap::new());
    }
    let asked: Vec<LogicalPath> = paths.into_iter().cloned().collect();
    let answers = (host.get_each(&asked))
        .map_err(|error| PluginError::board_refused("rules", "get", &error.refusal("get")))?;
    Ok((asked.into_iter().zip(answers))
        .map(|(path, answer)| {
            let read = answer
                .map(|report| report.bytes)
                .map_err(|error| error.code().as_str().to_owned());
            (path, read)
        })
        .collect())
}

/// The sources `files` came from: for each, the deepest mount it lies
/// beneath, or the board's own tree, which `own` also adds. A file reached
/// through several paths, such as a commit mounted in two places, is
/// listed at its shortest path, so `read` names only the mount on that
/// path.
fn sources<'a>(
    host: &dyn Host,
    files: impl Iterator<Item = &'a LogicalPath>,
    own: bool,
) -> Result<Vec<Read>, PluginError> {
    let mounts: Vec<(String, String)> = index::string_pairs(host, index::MOUNTS)?;
    let mounts: Vec<(LogicalPath, board_model::ObjectId)> = (mounts.into_iter())
        .filter_map(|(path, commit)| {
            Some((
                path.parse().ok()?,
                board_model::ObjectId::from_hex(&commit)?,
            ))
        })
        .collect();
    let mut read: BTreeMap<LogicalPath, Option<board_model::ObjectId>> = BTreeMap::new();
    if own {
        read.insert(LogicalPath::root(), None);
    }
    // Rules share most of their files, so each file is placed once.
    let files: BTreeSet<&LogicalPath> = files.collect();
    for file in files {
        let deepest = (mounts.iter())
            .filter(|(mount, _)| under(file, mount))
            .max_by_key(|(mount, _)| mount.segments().count());
        match deepest {
            Some((mount, commit)) => read.insert(mount.clone(), Some(*commit)),
            None => read.insert(LogicalPath::root(), None),
        };
    }
    Ok((read.into_iter())
        .map(|(mount, commit)| Read { mount, commit })
        .collect())
}

/// The checkout Board ran from, when the check read its mount, or the path
/// checked lies under it, at a commit other than the checkout's HEAD, or
/// the checkout has uncommitted changes to tracked files. `path` is the
/// path asked, which the command in `run` names again.
fn unmeasured(
    host: &dyn Host,
    scope: &LogicalPath,
    read: &[Read],
    path: &str,
) -> Option<Unmeasured> {
    let started = host.started_in()?;
    let mount = started.mount.clone();
    let commit = (read.iter())
        .find(|source| source.mount == mount)
        .and_then(|source| source.commit);
    let pinned = match commit {
        Some(commit) => commit,
        None if under(scope, &mount) => pin_of(host, &mount)?,
        None => return None,
    };
    // The working tree is scanned only when HEAD is the commit read, since
    // otherwise the entry appears whatever the scan finds.
    let uncommitted = if pinned == started.head {
        if !started.uncommitted()? {
            return None;
        }
        Some(true)
    } else {
        None
    };
    let note = if uncommitted.is_some() {
        format!(
            "This check read {mount} at {pinned}, the commit its pointer pins, which is the checkout's HEAD, so it measured the checkout's last commit. The checkout has uncommitted changes to tracked files, which no check reads; commit them, then run the command in `run`."
        )
    } else {
        format!(
            "This check read {mount} at {pinned}, the commit its pointer pins, but the checkout Board ran from has HEAD at {}, so the checkout's files were not measured. The command in `run` measures the checkout's HEAD; it does not read uncommitted edits.",
            started.head
        )
    };
    Some(Unmeasured {
        run: format!("board --checkout rules check --path {path}"),
        mount,
        read: pinned,
        head: started.head,
        uncommitted,
        note,
    })
}

/// The commit the mount at `mount` is read at.
fn pin_of(host: &dyn Host, mount: &LogicalPath) -> Option<board_model::ObjectId> {
    let mounts: Vec<(String, String)> = index::string_pairs(host, index::MOUNTS).ok()?;
    (mounts.into_iter())
        .find(|(path, _)| path == mount.as_str())
        .and_then(|(_, commit)| board_model::ObjectId::from_hex(&commit))
}

/// Whether `path` is `scope` or lies beneath it.
pub(crate) fn under(path: &LogicalPath, scope: &LogicalPath) -> bool {
    let mut segments = path.segments();
    scope
        .segments()
        .all(|segment| segments.next() == Some(segment))
}

/// The words, bytes or lines in `data`. Words are separated by whitespace
/// as Python's `str.split` finds it: Unicode whitespace and the four ASCII
/// separators U+001C to U+001F, which Rust's `char::is_whitespace` leaves
/// out. Lines are the newlines, and one more for text after the last.
pub(crate) fn measure(data: &[u8], budget: Unit) -> u64 {
    let count = match budget {
        Unit::Bytes => data.len(),
        Unit::Words => String::from_utf8_lossy(data)
            .split(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
            .filter(|word| !word.is_empty())
            .count(),
        // Splitting at each newline gives one piece more than there are
        // newlines; that piece is empty when the text ends with one.
        Unit::Lines => {
            let pieces = data.split(|byte| *byte == b'\n').count();
            pieces - usize::from(data.is_empty() || data.ends_with(b"\n"))
        }
    };
    u64::try_from(count).expect("a count of bytes in memory fits in u64")
}

fn checked(
    logical: &str,
    control: &Control,
    (budget, per): (Unit, Per),
    max: u64,
    texts: &[(&LogicalPath, &[u8])],
    unreadable: Vec<Unreadable>,
) -> Checked {
    let usage: Vec<(String, u64)> = (texts.iter())
        .map(|(path, data)| (path.to_string(), measure(data, budget)))
        .collect();
    let mut checked = Checked {
        rule: logical.to_owned(),
        requirement: control.requirement.clone(),
        budget,
        max,
        used: usage.iter().map(|(_, used)| used).sum(),
        files: listed(texts, &unreadable),
        unreadable,
        kind: control.kind(),
        show: control.show(),
        close: control.kind().close(logical),
        owed_by: control.owed(),
        shadows: None,
        each: None,
    };
    let (usage, each) = match per {
        Per::Total => return checked,
        Per::File => (usage, Each::File),
        Per::Directory => (by_directory(&usage), Each::Directory),
    };
    // The first of the sorted entries with the most usage, so ties name the same one every run.
    let most = usage.iter().map(|(_, used)| *used).max();
    let largest = (usage.iter())
        .find(|(_, used)| Some(*used) == most)
        .map(|(path, _)| path.clone());
    let over = (usage.iter())
        .filter(|(_, used)| *used > max)
        .map(|(path, used)| FileUsed {
            file: path.clone(),
            used: *used,
        })
        .collect();
    checked.used = most.unwrap_or(0);
    checked.each = Some(EachFile {
        per: each,
        largest,
        over,
    });
    checked
}

/// What each directory's files use, summed over the files directly inside
/// it, by the directory's display path, sorted.
fn by_directory(usage: &[(String, u64)]) -> Vec<(String, u64)> {
    let mut directories: BTreeMap<String, u64> = BTreeMap::new();
    for (path, used) in usage {
        let directory = match path.rsplit_once('/') {
            Some(("", _)) | None => "/",
            Some((directory, _)) => directory,
        };
        *directories.entry(directory.to_owned()).or_default() += used;
    }
    directories.into_iter().collect()
}

/// The display paths of the files a control reaches under the path, read
/// or not, sorted; a degraded file with no display path is listed by its
/// path in the tree.
fn listed(texts: &[(&LogicalPath, &[u8])], unreadable: &[Unreadable]) -> Vec<String> {
    let all: BTreeSet<String> = (texts.iter().map(|(path, _)| path.to_string()))
        .chain(unreadable.iter().map(|item| item.file.clone()))
        .collect();
    all.into_iter().collect()
}

/// A version control's verdict on its files: each version they pin that is
/// older than the rule's, in file order and then line order.
fn pinned(
    logical: &str,
    control: &Control,
    rule: &Version,
    texts: &[(&LogicalPath, &[u8])],
    unreadable: Vec<Unreadable>,
) -> Result<Pinned, PluginError> {
    let expression = version::compile(logical, rule)?;
    let mut pins = Vec::new();
    for (path, data) in texts {
        let text = String::from_utf8_lossy(data);
        pins.extend(
            (version::every(&expression, &text).into_iter()).map(|pin| FileBehind {
                file: path.to_string(),
                line: pin.line,
                found: pin.found,
            }),
        );
    }
    let behind = (pins.iter())
        .filter(|pin| version::is_behind(&pin.found, &rule.at_least))
        .cloned()
        .collect();
    Ok(Pinned {
        rule: logical.to_owned(),
        requirement: control.requirement.clone(),
        at_least: rule.at_least.clone(),
        files: listed(texts, &unreadable),
        behind,
        pins,
        unreadable,
        kind: control.kind(),
        show: control.show(),
        close: control.kind().close(logical),
        owed_by: control.owed(),
        shadows: None,
    })
}

fn degraded(broken: &[(String, Value)]) -> PluginError {
    let names: Vec<String> = (broken.iter())
        .map(|(logical, code)| format!("{logical} ({})", code.as_str().unwrap_or("None")))
        .collect();
    let controls: Vec<Value> = (broken.iter())
        .map(|(logical, code)| json!({"rule": logical, "code": code}))
        .collect();
    PluginError {
        code: "rules::rule::degraded".to_owned(),
        message: format!(
            "controls Board cannot use: {}; run `board check` for why",
            names.join(", ")
        ),
        fields: Map::from_iter([("rules".to_owned(), Value::from(controls))]),
        hint: None,
    }
}

pub(crate) mod contains;
pub(crate) mod owed;
pub(crate) mod patterns;
mod reach;
mod readings;
mod referenced;
mod rows;
pub(crate) mod trees;
mod unread;

pub(crate) use reach::{Reached, reach};
pub(crate) use readings::{FileRows, Reach, file_rows};
use referenced::referenced;
use rows::Rows;
use unread::unreadable_controls;
#[cfg(test)]
pub(crate) use unread::{TargetState, target_state, unread_detail};

#[cfg(test)]
pub(crate) mod tests;
