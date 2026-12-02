//! `report`: one `rules/report/v3` document of every rule, group and
//! compliance suite that reaches a repository, what each found, where the
//! repository's own rules differ from the imposed set, and every refusal.
//! It writes nothing; a repository's CI uploads what it prints.

use std::collections::{BTreeMap, BTreeSet};

use board_model::{LogicalPath, parse_json};
use board_ops::{Host, PluginError};
use board_plugin::shape::Tag;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use crate::check::{self, under};
use crate::glob::glob;
use crate::index::{self, Control};
use crate::records::{Checker, GroupRecord, Kind, ShowAt};
use crate::version;
use crate::zero;

/// The most items a row's `files`, `over`, `behind` and `pins` list;
/// `omitted` counts the rest.
pub(crate) const LISTED: usize = 20;

/// The imposed set's root when `--imposed` is left out.
const IMPOSED: &str = "/rules";

/// The variables a GitHub Actions run sets, which `source_run` reads.
pub(crate) const CI_VARIABLES: [&str; 4] = [
    "GITHUB_REPOSITORY",
    "GITHUB_RUN_ID",
    "GITHUB_RUN_NUMBER",
    "GITHUB_SHA",
];

/// One report of the rules, groups and compliance suites reaching a
/// repository.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ReportInput")]
pub(crate) struct Input {
    /// The repository to report on, by its logical path, such as /repos/app, or / when the repository is the board itself; / when left out.
    #[schemars(regex(pattern = "^/"), extend("format" = "board-path"))]
    path: Option<String>,
    /// The repository's name, such as owner/app, for a clone with no origin remote; left out, the clone's origin names it.
    repository: Option<String>,
    /// The root of the imposed rule set, such as /rules/imposed; /rules when left out.
    #[schemars(regex(pattern = "^/"), extend("format" = "board-path"))]
    imposed: Option<String>,
}

/// The report on the repository at `path`, `/` when left out.
pub(crate) fn report(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input {
        path,
        repository,
        imposed,
    } = PluginError::read_input("rules", "report", input)?;
    let scope = check::scope(host, path.as_deref().unwrap_or("/"))?;
    let imposed = imposed.as_deref().unwrap_or(IMPOSED);
    let imposed: LogicalPath = crate::logical(imposed)?;
    let place = Place::of(host, &scope)?;
    let name = place.name(host, repository.as_deref())?;
    let mut refused = Vec::new();
    let source_run = source_run(host, &mut refused);
    let board = place.board_read(host);
    let commit = place.commit(host);
    let repository = RepositoryRead {
        name,
        committed: commit
            .as_ref()
            .and_then(|commit| place.committed(host, commit)),
        uncommitted: place.uncommitted(host),
        commit,
    };
    let bodies = links::bodies(host, &place, &repository.name, &mut refused)?;
    let home = findings::Home::of(&place, &repository.name);
    let reading = Reading {
        scope: &scope,
        place: &place,
        root: &imposed,
        bodies: &bodies,
        home: &home,
    };
    let (mut rules, imposed_set) = imposed_rows(host, &reading, &mut refused)?;
    let own = own_rows(host, &place, &home, &mut refused)?;
    let drift = drift(&imposed_set, &imposed, &own);
    rules.extend(own.into_iter().map(|(row, _)| row));
    links::linked(host, &place, &mut rules, &mut refused)?;
    let mut suites = suites(host, &place, &repository, &mut refused)?;
    let groups = groups(host, &mut rules, &mut suites, &imposed_set, &mut refused)?;
    let report = ReportRecord {
        tag: Tag::default(),
        generated: board_model::utc_seconds(host.settings().now),
        repository,
        board,
        source_run,
        imposed: Imposed {
            root: imposed.to_string(),
        },
        rules,
        groups,
        suites,
        drift,
        refused,
    };
    Ok(serde_json::to_value(report).expect("a report holds only strings, numbers and lists"))
}

/// The GitHub Actions run named by its four variables, or null when
/// `GITHUB_RUN_ID` is unset. With it set and another missing or malformed,
/// null and a `rules::report::ci_env_invalid` refusal.
fn source_run(host: &dyn Host, refused: &mut Vec<Refused>) -> Option<SourceRun> {
    let environment = &host.settings().environment;
    let read = |name: &str| (environment.get(name)).map(|value| value.to_string_lossy());
    read("GITHUB_RUN_ID")?;
    let [repository, run_id, run_number, commit] = CI_VARIABLES.map(read);
    let number = |text: Option<&str>| text.and_then(|text| text.parse::<u64>().ok());
    let repository = repository.filter(|text| is_repository(text));
    let commit = commit.filter(|text| {
        board_model::ObjectId::from_hex(text).is_some() && *text == text.to_lowercase()
    });
    let found = (
        repository,
        number(run_id.as_deref()),
        number(run_number.as_deref()),
        commit,
    );
    if let (Some(repository), Some(run_id), Some(run_number), Some(commit)) = found {
        return Some(SourceRun {
            repository: repository.into_owned(),
            run_id,
            run_number,
            commit: commit.into_owned(),
        });
    }
    refused.push(Refused {
        code: "rules::report::ci_env_invalid".to_owned(),
        severity: Severity::Warning,
        rules: Vec::new(),
        message: "GITHUB_RUN_ID is set, but GITHUB_REPOSITORY (owner/name), GITHUB_RUN_ID or \
                  GITHUB_RUN_NUMBER (whole numbers) or GITHUB_SHA (a full commit id) is missing \
                  or malformed, so source_run is null"
            .to_owned(),
    });
    None
}

/// Whether `text` is a repository as GitHub names it, `owner/name`.
fn is_repository(text: &str) -> bool {
    let Some((owner, name)) = text.split_once('/') else {
        return false;
    };
    let owner_ok = !owner.is_empty()
        && (owner.bytes()).all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    let name_ok = !name.is_empty()
        && (name.bytes())
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
    owner_ok && name_ok
}

/// An imposed rule's facts drift compares, by its path below the imposed
/// root, and whether it reaches a file in the repository.
pub(crate) struct ImposedRule {
    id: String,
    fields: Option<Compared>,
    reached: bool,
}

/// The rule fields drift compares.
#[derive(PartialEq)]
struct Compared {
    requirement: String,
    purpose: String,
    summary: Option<String>,
    checker: Option<Value>,
    kind: Kind,
    show: ShowAt,
}

impl Compared {
    fn of(control: &Control) -> Self {
        Self {
            requirement: control.requirement.clone(),
            purpose: control.purpose.clone(),
            summary: control.summary.clone(),
            checker: (control.checker.as_ref())
                .map(|checker| serde_json::to_value(checker).expect("a checker serializes")),
            kind: control.kind(),
            show: control.show(),
        }
    }

    /// The fields whose values differ from `other`'s.
    fn differ(&self, other: &Self) -> Vec<Field> {
        [
            (self.requirement != other.requirement, Field::Requirement),
            (self.purpose != other.purpose, Field::Purpose),
            (self.summary != other.summary, Field::Summary),
            (self.checker != other.checker, Field::Checker),
            (self.kind != other.kind, Field::Kind),
            (self.show != other.show, Field::Show),
        ]
        .into_iter()
        .filter_map(|(differs, field)| differs.then_some(field))
        .collect()
    }
}

/// What [`imposed_rows`] reads by: the path reported on, where the
/// repository lies, the imposed set's root, and the rules a boundary
/// reaching the repository checks.
struct Reading<'a> {
    scope: &'a LogicalPath,
    place: &'a Place,
    root: &'a LogicalPath,
    bodies: &'a BTreeSet<String>,
    home: &'a findings::Home<'a>,
}

/// The imposed rules' rows, each that reaches the repository measured as
/// `check` measures it, and the imposed set by path below its root. A rule
/// reaches the repository when it reaches a file there or a boundary that
/// reaches the repository checks it; one that only a boundary reaches is
/// `written`.
fn imposed_rows(
    host: &dyn Host,
    reading: &Reading,
    refused: &mut Vec<Refused>,
) -> Result<(Vec<Row>, BTreeMap<String, ImposedRule>), PluginError> {
    let Reading {
        scope,
        place,
        root,
        bodies,
        home,
    } = *reading;
    let in_set = |logical: &str| logical.parse().is_ok_and(|path| under(&path, root));
    let mut measured = index::controls(host)?;
    measured.retain(|logical, _| in_set(logical));
    let unreadable = unreadable_rules(host, &measured, &in_set)?;
    let mut kept = BTreeMap::new();
    for logical in unreadable.keys() {
        if let Some(control) = measured.remove(logical) {
            kept.insert(logical.clone(), control);
        }
    }
    let reached = check::reach(host, scope, &measured)?;
    let mounts = check::trees::mounts(host, &measured)?;
    // An exists or contains rule that names the repository reaches it, whether or not it holds a file.
    let exists = home.holding_rules(&measured, &mounts);
    let touches_a_file = |logical: &str| {
        !reached.files[logical].is_empty()
            || reached.unnamed.contains_key(logical)
            || exists.iter().any(|rule| rule == logical)
    };
    let checked_by_a_boundary = |logical: &str| bodies.contains(logical);
    // Under the root `check` lists every rule; the report lists only those that reach a file.
    let applying: Vec<&String> = (measured.keys())
        .filter(|logical| touches_a_file(logical))
        .collect();
    let measured_rows = findings::measured(host, &applying, &measured, &reached, scope, &mounts)?;
    let mut rows: Vec<Row> = (findings::file_rows(
        place,
        home,
        &measured,
        measured_rows,
        Source::Imposed,
        refused,
    )
    .into_iter())
    .map(|(_, row)| row)
    .collect();
    for zeroed in zero::zeroed(host, &applying, &measured) {
        let control = &measured[&zeroed.rule];
        rows.push(zero_row(place, control, &zeroed, Source::Imposed, refused));
    }
    let shown: BTreeSet<String> = rows.iter().map(|row| row.id.clone()).collect();
    let bodied = (measured.keys()).filter(|logical| checked_by_a_boundary(logical));
    let listed: BTreeSet<&String> = applying.into_iter().chain(bodied).collect();
    for logical in listed {
        if !shown.contains(logical) {
            rows.push(Row::of(logical, Source::Imposed, Some(&measured[logical])));
        }
    }
    for row in &mut rows {
        if touches_a_file(&row.id) {
            row.targets.push(Target::File);
        }
    }
    for (logical, (code, message)) in &unreadable {
        let mut row = Row::of(logical, Source::Imposed, kept.get(logical));
        if kept.get(logical).is_some_and(names_files) {
            row.targets.push(Target::File);
        }
        row.result = Outcome::Unreadable;
        row.code = Some(code.clone());
        refused.push(Refused {
            code: code.clone(),
            severity: Severity::Refusal,
            rules: vec![logical.clone()],
            message: message.clone(),
        });
        rows.push(row);
    }
    for row in &mut rows {
        if checked_by_a_boundary(&row.id) {
            row.targets.push(Target::Body);
        }
    }
    rows.sort_by(|one, other| one.id.cmp(&other.id));
    let in_reach = |logical: &str| touches_a_file(logical) || checked_by_a_boundary(logical);
    let set = imposed_set(root, &measured, &kept, unreadable.keys(), &in_reach);
    Ok((rows, set))
}

/// The imposed set by path below `root`: each rule `measured`, which
/// `reaches` says whether it reaches the repository, and each rule
/// `unreadable`, which counts as reaching it, with its fields when `kept`
/// holds them.
fn imposed_set<'a>(
    root: &LogicalPath,
    measured: &BTreeMap<String, Control>,
    kept: &BTreeMap<String, Control>,
    unreadable: impl Iterator<Item = &'a String>,
    reaches: &dyn Fn(&str) -> bool,
) -> BTreeMap<String, ImposedRule> {
    let key = |logical: &str| below(logical, root.as_str());
    let mut set = BTreeMap::new();
    for (logical, control) in measured {
        let rule = ImposedRule {
            id: logical.clone(),
            fields: Some(Compared::of(control)),
            reached: reaches(logical),
        };
        set.insert(key(logical), rule);
    }
    for logical in unreadable {
        let rule = ImposedRule {
            id: logical.clone(),
            fields: kept.get(logical).map(Compared::of),
            reached: true,
        };
        set.insert(key(logical), rule);
    }
    set
}

/// The imposed rules `report` cannot measure, each with its code and why:
/// those Board marks degraded, and those whose version capture is invalid.
/// A rule Board marks degraded only because its `judged_by` or `owed_by`
/// reaches nothing or the wrong type is measured, and its row carries the
/// one warning [`links::linked`] gives.
fn unreadable_rules(
    host: &dyn Host,
    controls: &BTreeMap<String, Control>,
    in_set: &dyn Fn(&str) -> bool,
) -> Result<BTreeMap<String, (String, String)>, PluginError> {
    let degraded: Vec<(String, Value)> = (index::degraded(host)?.into_iter())
        .filter(|(logical, _)| in_set(logical))
        .collect();
    let only_links = links::only_links_degraded(host, controls, &degraded)?;
    let mut unreadable: BTreeMap<String, (String, String)> = (degraded.into_iter())
        .filter(|(logical, _)| !only_links.contains(logical))
        .map(|(logical, code)| {
            let code = code.as_str().unwrap_or("rules::rule::degraded").to_owned();
            let message = format!(
                "Board marks the rule {logical} degraded with {code}; run `board check {logical}` for why"
            );
            (logical, (code, message))
        })
        .collect();
    for (logical, control) in controls {
        if let Some(Checker::Version(rule)) = &control.checker
            && let Err(error) = version::compile(logical, rule)
        {
            unreadable.insert(logical.clone(), (error.code, error.message));
        }
    }
    Ok(unreadable)
}

/// A budget's row: `within` or `over`, or `unreadable` when a file it
/// reaches cannot be read.
fn budget_row(
    place: &Place,
    control: &Control,
    budget: &check::Checked,
    source: Source,
    refused: &mut Vec<Refused>,
) -> Row {
    let mut row = Row::of(&place.id(&budget.rule, source), source, Some(control));
    row.used = Some(budget.used);
    row.max = Some(budget.max);
    row.result = if budget.used > budget.max {
        Outcome::Over
    } else {
        Outcome::Within
    };
    let over: Vec<FileOver> = (budget.each.iter())
        .flat_map(|each| &each.over)
        .map(|file| FileOver {
            file: place.relative(&file.file),
            used: file.used,
        })
        .collect();
    (row.over, row.omitted.over) = cut(over);
    (row.files, row.omitted.files) = cut(place.all_relative(&budget.files));
    unreadable_row(&mut row, &budget.unreadable, refused);
    row
}

/// A version rule's row: `within` or `behind`, or `unreadable` when a file
/// it reaches cannot be read.
fn version_row(
    place: &Place,
    control: &Control,
    pinned: &check::Pinned,
    source: Source,
    refused: &mut Vec<Refused>,
) -> Row {
    let mut row = Row::of(&place.id(&pinned.rule, source), source, Some(control));
    row.result = if pinned.behind.is_empty() {
        Outcome::Within
    } else {
        Outcome::Behind
    };
    let at = |pin: &check::FileBehind| Pin {
        file: place.relative(&pin.file),
        line: u64::try_from(pin.line).expect("a line number fits in u64"),
        found: pin.found.clone(),
    };
    (row.behind, row.omitted.behind) = cut(pinned.behind.iter().map(at).collect());
    (row.pins, row.omitted.pins) = cut(pinned.pins.iter().map(at).collect());
    (row.files, row.omitted.files) = cut(place.all_relative(&pinned.files));
    unreadable_row(&mut row, &pinned.unreadable, refused);
    row
}

/// A zero rule's row: its state, and what its suite's latest run reported.
fn zero_row(
    place: &Place,
    control: &Control,
    zeroed: &zero::Zeroed,
    source: Source,
    refused: &mut Vec<Refused>,
) -> Row {
    let id = place.id(&zeroed.rule, source);
    let mut row = Row::of(&id, source, Some(control));
    row.result = match zeroed.state {
        zero::State::Zero => Outcome::Zero,
        zero::State::NotZero => Outcome::NotZero,
        zero::State::NoRun => Outcome::NoRun,
        zero::State::Stale => Outcome::Stale,
        zero::State::MissingMeasure => Outcome::MissingMeasure,
        zero::State::Unreadable => Outcome::Unreadable,
    };
    row.code.clone_from(&zeroed.code);
    if let Some(code) = &zeroed.code {
        refused.push(Refused {
            code: code.clone(),
            severity: Severity::Refusal,
            rules: vec![id.clone()],
            message: format!(
                "the zero rule {id} could not read the latest run of {}",
                zeroed.suite
            ),
        });
    }
    row.zero = Some(ZeroRead {
        measures: (zeroed.measures.iter())
            .map(|each| {
                (
                    each.name.clone(),
                    (each.value.clone()).filter(|value| !value.is_null()),
                )
            })
            .collect(),
        suite: place.id(&zeroed.suite, source),
        run: (zeroed.run.as_deref()).map(|run| place.id(run, source)),
        age_s: zeroed.age_s,
    });
    row
}

/// A row that read a file it could not: `unreadable` with the first file's
/// code, and a refusal naming each.
pub(crate) fn unreadable_row(
    row: &mut Row,
    files: &[check::Unreadable],
    refused: &mut Vec<Refused>,
) {
    let Some(first) = files.first() else {
        return;
    };
    let code = (first.code.clone()).unwrap_or_else(|| "rules::report::file_unreadable".to_owned());
    row.result = Outcome::Unreadable;
    row.code = Some(code.clone());
    let named: Vec<&str> = files.iter().map(|file| file.file.as_str()).collect();
    refused.push(Refused {
        code,
        severity: Severity::Refusal,
        rules: vec![row.id.clone()],
        message: format!(
            "Board cannot read {}, which {} reaches",
            named.join(", "),
            row.id
        ),
    });
}

/// `items` cut to the first [`LISTED`], and how many were left out.
pub(crate) fn cut<T>(mut items: Vec<T>) -> (Vec<T>, u64) {
    let left = items.len().saturating_sub(LISTED);
    items.truncate(LISTED);
    (items, u64::try_from(left).expect("a count fits in u64"))
}

/// `logical` below `root`, such as `rust/version` for `/rules/rust/version`
/// below `/rules`; `logical` itself when it is not below `root`.
fn below(logical: &str, root: &str) -> String {
    let root = root.trim_end_matches('/');
    match logical.strip_prefix(root) {
        Some(rest) if rest.starts_with('/') => rest[1..].to_owned(),
        _ => logical.to_owned(),
    }
}

impl Row {
    /// A row for the rule at `id` with `control`'s fields, when it was
    /// read, and no facts yet.
    fn of(id: &str, source: Source, control: Option<&Control>) -> Self {
        Self {
            id: id.to_owned(),
            source,
            groups: Vec::new(),
            requirement: control.map(|control| control.requirement.clone()),
            purpose: control.map(|control| control.purpose.clone()),
            kind: control.map_or_default(Control::kind),
            show: control.map_or(ShowAt::Edit, Control::show),
            checker: (control.and_then(|control| control.checker.clone()))
                .filter(|checker| !matches!(checker, Checker::Other(_))),
            targets: Vec::new(),
            judged_by: control.and_then(|control| control.judged_by.clone()),
            owed_by: (control.and_then(Control::owed)).map(|path| OwedByRead {
                path,
                kind: None,
                number: None,
                url: None,
            }),
            result: Outcome::Written,
            code: None,
            used: None,
            max: None,
            files: Vec::new(),
            over: Vec::new(),
            behind: Vec::new(),
            pins: Vec::new(),
            findings: Vec::new(),
            over_level: Vec::new(),
            too_deep: Vec::new(),
            unreached: Vec::new(),
            broken_links: Vec::new(),
            missing: Vec::new(),
            lacking: Vec::new(),
            omitted: Omitted::default(),
            zero: None,
        }
    }
}

/// Whether `control` names files through `paths` or `applies_to`, which
/// stands for reaching a file where the report does not measure reach.
pub(crate) fn names_files(control: &Control) -> bool {
    let named = |list: &Option<Vec<String>>| list.as_ref().is_some_and(|list| !list.is_empty());
    named(&control.paths) || named(&control.applies_to)
}

/// Where the repository's own rules differ from the imposed set.
fn drift(
    set: &BTreeMap<String, ImposedRule>,
    root: &LogicalPath,
    own: &[(Row, Option<Compared>)],
) -> Drift {
    let mut drift = Drift::default();
    for (row, fields) in own {
        let key = below(&row.id, root.as_str());
        match set.get(&key) {
            Some(imposed) if key != row.id => {
                if let (Some(theirs), Some(ours)) = (&imposed.fields, fields) {
                    let differ = theirs.differ(ours);
                    if !differ.is_empty() {
                        drift.differs.push(Differs {
                            id: imposed.id.clone(),
                            fields: differ,
                        });
                    }
                }
            }
            _ => drift.extra.push(row.id.clone()),
        }
    }
    drift.not_reached = (set.values())
        .filter(|rule| !rule.reached)
        .map(|rule| rule.id.clone())
        .collect();
    drift.differs.sort_by(|one, other| one.id.cmp(&other.id));
    drift
}

/// Each group in the board's own tree.
const GROUPS: &str = "SELECT logical, body FROM records WHERE type = 'rules/group/v1' \
    AND source = 'worktree' AND status = 'ok' ORDER BY logical";

/// Each group Board marks invalid in the board's own tree, with its code.
const INVALID_GROUPS: &str = "SELECT logical, COALESCE(code, '') FROM records \
    WHERE type = 'rules/group/v1' AND source = 'worktree' AND status != 'ok' \
    AND logical IS NOT NULL ORDER BY logical";

/// The refusal for the group at `logical` that Board marks invalid with
/// `code`.
fn group_unreadable(logical: String, code: &str) -> Refused {
    Refused {
        code: "rules::report::group_unreadable".to_owned(),
        severity: Severity::Refusal,
        message: format!(
            "Board marks the group {logical} invalid with {code}; run `board check {logical}` for why"
        ),
        rules: vec![logical],
    }
}

/// Each group's rolled-up state, with each row and each suite given the
/// groups it is in. A member pattern that matches no rule the report
/// knows, reaching or not, and no suite is a
/// `rules::report::member_unmatched` warning, and a group that
/// Board marks invalid is a `rules::report::group_unreadable` refusal.
/// Board marks a group ok only once its body passes the group schema,
/// which [`GroupRecord`] derives, so every group `GROUPS` gives reads
/// while the board holds the group schema this plugin ships.
fn groups(
    host: &dyn Host,
    rows: &mut [Row],
    suites: &mut [SuiteRow],
    set: &BTreeMap<String, ImposedRule>,
    refused: &mut Vec<Refused>,
) -> Result<Vec<GroupRow>, PluginError> {
    let known: BTreeSet<&str> = (set.values().map(|rule| rule.id.as_str()))
        .chain(rows.iter().map(|row| row.id.as_str()))
        .chain(suites.iter().map(|suite| suite.id.as_str()))
        .collect();
    let known: Vec<String> = known.into_iter().map(str::to_owned).collect();
    let mut out = Vec::new();
    for (logical, code) in index::string_pairs::<Vec<(String, String)>>(host, INVALID_GROUPS)? {
        refused.push(group_unreadable(logical, &code));
    }
    let read = (index::string_pairs::<Vec<(String, String)>>(host, GROUPS)?.into_iter())
        .filter_map(|(logical, body)| {
            let record = parse_json(body.as_bytes()).ok()?;
            Some((logical, GroupRecord::deserialize(&record).ok()?))
        });
    for (logical, group) in read {
        for pattern in &group.members {
            if !known.iter().any(|id| glob(pattern, id)) {
                refused.push(Refused {
                    code: "rules::report::member_unmatched".to_owned(),
                    severity: Severity::Warning,
                    rules: vec![logical.clone()],
                    message: format!(
                        "the group {logical}'s member pattern {pattern} matches no rule and no \
                         suite"
                    ),
                });
            }
        }
        let member = |id: &str| group.members.iter().any(|pattern| glob(pattern, id));
        let mut counts = Counts::default();
        let mut results = Vec::new();
        for row in rows.iter_mut() {
            if member(&row.id) {
                row.groups.push(logical.clone());
                counts.add(row.result);
                results.push(row.result);
            }
        }
        let mut ran = SuiteCounts::default();
        for suite in suites.iter_mut() {
            if member(&suite.id) {
                suite.groups.push(logical.clone());
                ran.add(suite.run.as_ref().map(|run| run.outcome));
            }
        }
        out.push(GroupRow {
            id: logical,
            title: group.title,
            state: rolled_up(&results, &ran),
            counts,
            suites: ran,
        });
    }
    Ok(out)
}

/// The state a group's members roll up to, from `results`, its member
/// rules' results, and `suites`, its member suites' newest runs: failing
/// when a rule fails or a suite's run failed, then stale when a suite has
/// no run, then as the rules give.
pub(crate) fn rolled_up(results: &[Outcome], suites: &SuiteCounts) -> GroupState {
    if results.is_empty() && suites.is_empty() {
        GroupState::NotReached
    } else if results.iter().any(|result| result.fails()) || suites.fail > 0 {
        GroupState::Failing
    } else if suites.no_run > 0 {
        GroupState::Stale
    } else if results.contains(&Outcome::Unreadable) {
        GroupState::Unreadable
    } else if results.iter().any(|result| result.passes()) || suites.pass > 0 {
        GroupState::Passing
    } else {
        GroupState::Written
    }
}

mod document;
mod findings;
mod links;
mod own;
mod place;
mod suites;

pub(crate) use document::*;
use own::own_rows;
use place::Place;
#[cfg(test)]
use suites::run_commit;
use suites::suites;

#[cfg(test)]
mod tests;
