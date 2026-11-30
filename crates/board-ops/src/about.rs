//! `board about`: what is open on one subject, read from the index through
//! one snapshot, as `board search` reads it (docs/commands/about.md). It
//! runs no plugin, so it never computes a change's next step; it names the
//! command that does.

use std::path::Path;

use board_index::{Fallback, View};
use serde_json::Value;

use crate::board::Board;
use crate::query::{MAX_LIMIT, QueryError, retried};
use crate::search::{holds, literal};

/// The most rows a section prints unless asked otherwise.
pub const ABOUT_ROWS: usize = 5;
/// How many nearest paths a subject that resolves to nothing names.
pub const NEAREST: usize = 3;

/// What a subject resolved to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved {
    /// A path the board holds, such as `/projects/board`.
    Path(String),
    /// A mount name such as `board`: the mount `/repos/<name>`, the project
    /// `/projects/<name>` and the topics whose `repos` name the repository.
    Mount {
        mount: String,
        project: String,
        topics: Vec<String>,
    },
    /// A pull request such as `crumbkit/board#12`, with the changes whose
    /// `pulls` name its record.
    Pull { pull: String, changes: Vec<String> },
    /// A topic whose title or alias the subject is, with its title and
    /// aliases.
    Topic {
        path: String,
        title: String,
        aliases: Vec<String>,
    },
    /// Any other text, read as words that must all match.
    Words(Vec<String>),
    /// A path or pull request the board does not hold, with the nearest
    /// paths it does.
    Nothing { tried: String, nearest: Vec<String> },
}

/// One of the six things `about` lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Changes,
    Questions,
    Decisions,
    Tasks,
    Handoffs,
    Research,
}

impl Section {
    /// Every section, in the order `about` prints them.
    pub const ALL: [Self; 6] = [
        Self::Changes,
        Self::Questions,
        Self::Decisions,
        Self::Tasks,
        Self::Handoffs,
        Self::Research,
    ];

    /// The section's name in the JSON report.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Changes => "changes",
            Self::Questions => "questions",
            Self::Decisions => "decisions",
            Self::Tasks => "tasks",
            Self::Handoffs => "handoffs",
            Self::Research => "research",
        }
    }
}

/// One row of a section: a path, its title and one more field, such as a
/// change's phase or a decision's time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: String,
    pub title: Option<String>,
    pub detail: Option<String>,
}

/// The rows a section found, at most the limit asked for, and how many
/// there are in all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionRows {
    pub rows: Vec<Row>,
    pub total: usize,
}

/// What `about` found on a subject.
#[derive(Debug)]
pub struct AboutReport {
    pub resolved: Resolved,
    /// Whether the subject was also a word, which [`Resolved::Mount`]
    /// takes before words.
    pub also_words: bool,
    /// Each section's rows, or why its query failed; none when the subject
    /// resolved to nothing.
    pub sections: Vec<(Section, Result<SectionRows, QueryError>)>,
    pub memory: Option<Fallback>,
}

/// What a resolved subject reaches: the folders its records sit under, the
/// mounts a record names in `mount`, the words a title holds, whether every
/// section matches those words or only tasks do, and its project.
struct Scope {
    folders: Vec<String>,
    mounts: Vec<String>,
    /// Alternatives, each a list of words that must all match.
    terms: Vec<Vec<String>>,
    broad: bool,
    project: Option<String>,
}

impl Scope {
    fn of(resolved: &Resolved) -> Option<Self> {
        let project_of = |path: &str| {
            let rest = path.strip_prefix("/projects/")?;
            let name = rest.split('/').next().filter(|name| !name.is_empty())?;
            Some(format!("/projects/{name}"))
        };
        Some(match resolved {
            Resolved::Path(path) => Self {
                folders: vec![path.clone()],
                mounts: vec![path.clone()],
                terms: Vec::new(),
                broad: false,
                project: project_of(path),
            },
            Resolved::Mount {
                mount,
                project,
                topics,
            } => {
                let name = mount.rsplit('/').next().unwrap_or_default();
                let mut folders = vec![mount.clone(), project.clone()];
                folders.extend(topics.iter().cloned());
                Self {
                    folders,
                    mounts: vec![mount.clone()],
                    terms: vec![vec![name.to_owned()]],
                    broad: false,
                    project: Some(project.clone()),
                }
            }
            Resolved::Pull { changes, .. } => Self {
                folders: changes.clone(),
                mounts: Vec::new(),
                terms: Vec::new(),
                broad: false,
                project: None,
            },
            Resolved::Topic {
                path,
                title,
                aliases,
            } => Self {
                folders: vec![path.clone()],
                mounts: Vec::new(),
                terms: (std::iter::once(title).chain(aliases))
                    .map(|name| vec![name.clone()])
                    .collect(),
                broad: true,
                project: None,
            },
            Resolved::Words(words) => Self {
                folders: Vec::new(),
                mounts: Vec::new(),
                terms: vec![words.clone()],
                broad: true,
                project: None,
            },
            Resolved::Nothing { .. } => return None,
        })
    }

    /// One condition per folder: `column` is the folder or beneath it.
    fn under(&self, column: &str) -> Vec<String> {
        (self.folders.iter())
            .map(|folder| under(column, folder))
            .collect()
    }

    /// One condition per mount: `column` names it.
    fn naming(&self, column: &str) -> Vec<String> {
        (self.mounts.iter())
            .map(|mount| format!("{column} = {}", literal(mount)))
            .collect()
    }

    /// The condition that `column` holds every word of one alternative,
    /// when there are terms.
    fn holding(&self, column: &str) -> Option<String> {
        let alternatives: Vec<String> = (self.terms.iter())
            .filter(|words| !words.is_empty())
            .map(|words| {
                let each: Vec<String> = words.iter().map(|word| holds(column, word)).collect();
                format!("({})", each.join(" AND "))
            })
            .collect();
        (!alternatives.is_empty()).then(|| format!("({})", alternatives.join(" OR ")))
    }

    /// [`Scope::holding`] when every section matches the words.
    fn broadly(&self, column: &str) -> Option<String> {
        self.broad.then(|| self.holding(column)).flatten()
    }
}

/// SQL that is true when `column` is `folder` or a path beneath it.
fn under(column: &str, folder: &str) -> String {
    let prefix = if folder.ends_with('/') {
        folder.to_owned()
    } else {
        format!("{folder}/")
    };
    format!(
        "({column} = {} OR substr({column}, 1, {}) = {})",
        literal(folder),
        prefix.chars().count(),
        literal(&prefix)
    )
}

/// `conditions` joined by `OR`, or `0` when there are none.
fn any(conditions: &[String]) -> String {
    if conditions.is_empty() {
        "0".to_owned()
    } else {
        format!("({})", conditions.join(" OR "))
    }
}

/// SQL for the question `q`'s path in its own board. This and
/// [`ANSWERED`] repeat the plans plugin's `question.rs`, which defines what
/// an answered question is; board-ops cannot depend on a plugin.
macro_rules! own_path {
    () => {
        "'/' || CASE WHEN q.path LIKE '%.json' THEN substr(q.path, 1, length(q.path) - 5) ELSE q.path END"
    };
}

/// Every answer's source and the question it names, read once.
const NAMED: &str = "WITH named AS MATERIALIZED (SELECT a.source AS source, \
    CAST(json_extract(a.body, '$.question') AS TEXT) AS target \
    FROM records a WHERE a.type IN ('plans/answer/v1', 'plans/answer/v2')) ";

/// True when an answer in `named` names the question `q`, read as the
/// plans plugin reads it.
const ANSWERED: &str = concat!(
    "(EXISTS (SELECT 1 FROM named n WHERE n.source = 'worktree' AND n.target = q.logical) \
     OR EXISTS (SELECT 1 FROM named n WHERE n.source = q.source AND n.target = q.logical) \
     OR EXISTS (SELECT 1 FROM named n WHERE n.source = q.source AND n.target = ",
    own_path!(),
    "))"
);

/// The text of the JSON field `field` of `q`'s body.
fn field(field: &str) -> String {
    format!("CAST(json_extract(q.body, '$.{field}') AS TEXT)")
}

impl Board {
    /// What is open on `subject`, each section holding at most `rows` rows,
    /// or every row when `rows` is `None`, all read through one snapshot of
    /// the index kept under `cache`. A section whose query fails, such as
    /// past the one-second limit, holds its error, and the others still
    /// read.
    ///
    /// # Errors
    ///
    /// Fails when the index cannot be read, or the subject's own lookup
    /// fails.
    pub fn about(
        &self,
        subject: &str,
        rows: Option<usize>,
        cache: Option<&Path>,
    ) -> Result<AboutReport, QueryError> {
        let (view, memory, resolved, also_words) = retried(|| {
            let (view, memory) = self.decided(cache)?;
            let (resolved, also_words) = self.resolve(&view, subject)?;
            Ok((view, memory, resolved, also_words))
        })?;
        let limit = rows.unwrap_or(MAX_LIMIT).min(MAX_LIMIT);
        let sections = match Scope::of(&resolved) {
            Some(scope) => (Section::ALL.iter())
                .map(|&section| (section, self.section(&view, &scope, section, limit)))
                .collect(),
            None => Vec::new(),
        };
        Ok(AboutReport {
            resolved,
            also_words,
            sections,
            memory,
        })
    }

    /// The rows of `sql`'s first column as text.
    fn texts(&self, view: &View, sql: &str) -> Result<Vec<String>, QueryError> {
        let report = self.run(view, None, sql, MAX_LIMIT, None)?;
        Ok((report.rows.iter())
            .filter_map(|row| row.first()?.as_str().map(str::to_owned))
            .collect())
    }

    /// What `subject` names, and whether it was a word too.
    fn resolve(&self, view: &View, subject: &str) -> Result<(Resolved, bool), QueryError> {
        let text = subject.trim();
        if text.starts_with('/') {
            let path = match text.trim_end_matches('/') {
                "" => "/",
                path => path,
            };
            let held = format!(
                "SELECT logical FROM entries q WHERE {} LIMIT 1",
                under("q.logical", path)
            );
            let resolved = if path == "/" || !self.texts(view, &held)?.is_empty() {
                Resolved::Path(path.to_owned())
            } else {
                self.nothing(view, path)?
            };
            return Ok((resolved, false));
        }
        if let Some(pull) = pull_path(text) {
            let sql = format!(
                "SELECT logical FROM records WHERE substr(type, 1, 15) = 'changes/change/' \
                 AND EXISTS (SELECT 1 FROM json_each(body, '$.pulls') WHERE value = {}) \
                 ORDER BY logical",
                literal(&pull)
            );
            let changes = self.texts(view, &sql)?;
            let resolved = if changes.is_empty() {
                self.nothing(view, &pull)?
            } else {
                Resolved::Pull { pull, changes }
            };
            return Ok((resolved, false));
        }
        if is_segment(text) {
            let mount = format!("/repos/{text}");
            let sql = format!(
                "SELECT logical FROM entries WHERE logical = {} AND kind = 'pointer' LIMIT 1",
                literal(&mount)
            );
            if !self.texts(view, &sql)?.is_empty() {
                let topics = format!(
                    "SELECT logical FROM records WHERE substr(type, 1, 13) = 'topics/topic/' \
                     AND EXISTS (SELECT 1 FROM json_each(body, '$.repos') \
                     WHERE substr(value, -{}) = {}) ORDER BY logical",
                    text.chars().count() + 1,
                    literal(&format!("/{text}"))
                );
                let topics = self.texts(view, &topics)?;
                let project = format!("/projects/{text}");
                return Ok((
                    Resolved::Mount {
                        mount,
                        project,
                        topics,
                    },
                    true,
                ));
            }
        }
        if let Some(topic) = self.topic(view, text)? {
            return Ok((topic, false));
        }
        let words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
        if words.is_empty() {
            return Ok((
                Resolved::Nothing {
                    tried: String::new(),
                    nearest: Vec::new(),
                },
                false,
            ));
        }
        Ok((Resolved::Words(words), false))
    }

    /// The topic whose title or alias is `text`, in any ASCII case.
    fn topic(&self, view: &View, text: &str) -> Result<Option<Resolved>, QueryError> {
        let named = literal(text);
        let sql = format!(
            "SELECT logical, CAST(json_extract(body, '$.title') AS TEXT), \
             json_extract(body, '$.aliases') FROM records \
             WHERE substr(type, 1, 13) = 'topics/topic/' \
             AND (lower(json_extract(body, '$.title')) = lower({named}) \
             OR EXISTS (SELECT 1 FROM json_each(body, '$.aliases') WHERE lower(value) = lower({named}))) \
             ORDER BY logical LIMIT 1"
        );
        let report = self.run(view, None, &sql, 1, None)?;
        let Some(row) = report.rows.first() else {
            return Ok(None);
        };
        let text_at = |at: usize| row.get(at).and_then(Value::as_str).map(str::to_owned);
        let aliases = (row.get(2).and_then(Value::as_str))
            .and_then(|json| serde_json::from_str::<Vec<String>>(json).ok())
            .unwrap_or_default();
        Ok(text_at(0).map(|path| Resolved::Topic {
            path,
            title: text_at(1).unwrap_or_default(),
            aliases,
        }))
    }

    /// [`Resolved::Nothing`] for `tried`, with the nearest paths.
    fn nothing(&self, view: &View, tried: &str) -> Result<Resolved, QueryError> {
        Ok(Resolved::Nothing {
            tried: tried.to_owned(),
            nearest: self.nearest(view, tried, NEAREST)?,
        })
    }

    /// The `count` paths nearest `tried`: beneath the deepest folder of
    /// `tried` that holds anything, the entries whose names are fewest
    /// edits from the name `tried` has there.
    pub(crate) fn nearest(
        &self,
        view: &View,
        tried: &str,
        count: usize,
    ) -> Result<Vec<String>, QueryError> {
        let segments: Vec<&str> = tried.split('/').filter(|s| !s.is_empty()).collect();
        for depth in (0..segments.len()).rev() {
            let folder = format!("/{}", segments.get(..depth).unwrap_or_default().join("/"));
            let children = self.children(view, &folder)?;
            if children.is_empty() {
                continue;
            }
            let wanted = segments.get(depth).copied().unwrap_or_default();
            return Ok(closest(&folder, children, wanted, count));
        }
        Ok(Vec::new())
    }

    /// The names directly beneath `folder` that hold an entry.
    pub(crate) fn children(&self, view: &View, folder: &str) -> Result<Vec<String>, QueryError> {
        let prefix = if folder == "/" {
            "/".to_owned()
        } else {
            format!("{folder}/")
        };
        let start = prefix.chars().count();
        let sql = format!(
            "SELECT DISTINCT CASE WHEN instr(rest, '/') > 0 \
             THEN substr(rest, 1, instr(rest, '/') - 1) ELSE rest END \
             FROM (SELECT substr(logical, {}) AS rest FROM entries \
             WHERE substr(logical, 1, {start}) = {})",
            start + 1,
            literal(&prefix)
        );
        let names = self.texts(view, &sql)?;
        Ok(names.into_iter().filter(|name| !name.is_empty()).collect())
    }

    /// One section's rows for `scope`, at most `limit`.
    fn section(
        &self,
        view: &View,
        scope: &Scope,
        section: Section,
        limit: usize,
    ) -> Result<SectionRows, QueryError> {
        let (with, select, condition, order) = match section {
            Section::Changes => {
                let mut on = scope.under("q.logical");
                on.extend(scope.naming(&field("mount")));
                on.extend(scope.broadly(&format!("coalesce({}, '')", field("title"))));
                (
                    "",
                    format!("q.logical, {}, {}", field("title"), field("phase")),
                    format!(
                        "substr(q.type, 1, 15) = 'changes/change/' \
                         AND coalesce({}, '') NOT IN ('done', 'dropped') AND {}",
                        field("phase"),
                        any(&on)
                    ),
                    "q.logical".to_owned(),
                )
            }
            Section::Questions => {
                let mut on = scope.under("q.logical");
                on.extend(scope.naming(&field("mount")));
                on.extend(scope.under(&field("blocks")));
                on.extend(scope.broadly(&format!("coalesce({}, '')", field("question"))));
                (
                    NAMED,
                    format!("q.logical, {}, {}", field("question"), field("asked")),
                    format!(
                        "substr(q.type, 1, 15) = 'plans/question/' AND {} = 'open' \
                         AND NOT {ANSWERED} AND {}",
                        field("status"),
                        any(&on)
                    ),
                    format!("{} DESC, q.logical", field("asked")),
                )
            }
            Section::Decisions => {
                let mut on = scope.under("q.logical");
                on.extend(scope.under(&field("decides")));
                on.extend(scope.broadly(&format!("coalesce({}, '')", field("decision"))));
                (
                    "",
                    format!("q.logical, {}, {}", field("decision"), field("decided")),
                    format!("substr(q.type, 1, 15) = 'plans/decision/' AND {}", any(&on)),
                    format!("{} DESC, q.logical DESC", field("decided")),
                )
            }
            Section::Tasks => {
                let mut on: Vec<String> = (scope
                    .holding(&format!("coalesce({}, '')", field("title"))))
                .into_iter()
                .collect();
                on.extend(scope.under("q.logical"));
                on.extend(scope.under(&field("parent")));
                on.extend(scope.under(&field("brief")));
                (
                    "",
                    format!("q.logical, {}, NULL", field("title")),
                    format!(
                        "substr(q.type, 1, 11) = 'tasks/task/' AND {} = 'open' AND {}",
                        field("status"),
                        any(&on)
                    ),
                    "q.logical".to_owned(),
                )
            }
            Section::Handoffs | Section::Research => {
                return self.markdown(view, scope, section, limit);
            }
        };
        let sql = format!(
            "{with}SELECT {select}, count(*) OVER () FROM records q WHERE {condition} \
             ORDER BY {order} LIMIT {limit}"
        );
        let report = self.run(view, None, &sql, limit, None)?;
        let total = (report.rows.first())
            .and_then(|row| row.get(3)?.as_u64())
            .map_or(0, |total| usize::try_from(total).unwrap_or(usize::MAX));
        let rows = (report.rows.iter())
            .filter_map(|row| {
                let text = |at: usize| row.get(at).and_then(Value::as_str).map(str::to_owned);
                Some(Row {
                    path: text(0)?,
                    title: text(1),
                    detail: text(2),
                })
            })
            .collect();
        Ok(SectionRows { rows, total })
    }

    /// The handoff or research files of `scope`, newest first by the date
    /// their names hold, then by path.
    fn markdown(
        &self,
        view: &View,
        scope: &Scope,
        section: Section,
        limit: usize,
    ) -> Result<SectionRows, QueryError> {
        let mut on = Vec::new();
        let condition = if section == Section::Handoffs {
            on.extend(scope.under("q.logical"));
            on.extend(scope.broadly("q.logical"));
            format!("q.logical LIKE '%handoff%' AND {}", any(&on))
        } else {
            on.extend((scope.project.iter()).map(|p| under("q.logical", &format!("{p}/research"))));
            on.extend(
                (scope.broadly("q.logical"))
                    .map(|words| format!("(q.logical LIKE '%/research/%' AND {words})")),
            );
            any(&on)
        };
        let sql = format!(
            "SELECT q.logical FROM entries q WHERE q.kind = 'file' AND q.role = 'markdown' \
             AND {condition}"
        );
        let mut paths = self.texts(view, &sql)?;
        paths.sort_by(|a, b| dated(b).cmp(&dated(a)).then_with(|| a.cmp(b)));
        let total = paths.len();
        let rows = (paths.into_iter().take(limit))
            .map(|path| Row {
                path,
                title: None,
                detail: None,
            })
            .collect();
        Ok(SectionRows { rows, total })
    }
}

/// The record path of the pull request `text` names as `owner/repo#n`.
fn pull_path(text: &str) -> Option<String> {
    let (repository, number) = text.split_once('#')?;
    let (owner, repo) = repository.split_once('/')?;
    let named = |part: &str| {
        !part.is_empty()
            && (part.chars()).all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    let numbered = !number.is_empty() && number.chars().all(|c| c.is_ascii_digit());
    (named(owner) && named(repo) && numbered).then(|| format!("/gh/{owner}/{repo}/pulls/{number}"))
}

/// Whether `text` can be one path segment, as a mount's name is.
fn is_segment(text: &str) -> bool {
    !text.is_empty()
        && text != "."
        && text != ".."
        && (text.chars()).all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// The `count` names of `names` fewest edits from `wanted`, as paths under
/// `folder`. A hidden name, such as `.board`, is one only when `wanted` is
/// hidden too.
fn closest(folder: &str, mut names: Vec<String>, wanted: &str, count: usize) -> Vec<String> {
    names.retain(|name| !name.starts_with('.') || wanted.starts_with('.'));
    names.sort_by_cached_key(|name| (strsim::levenshtein(wanted, name), name.clone()));
    let joined = |name: &String| {
        if folder == "/" {
            format!("/{name}")
        } else {
            format!("{folder}/{name}")
        }
    };
    names.iter().take(count).map(joined).collect()
}

/// The last date the file name of `path` holds, as `yyyymmdd` or
/// `yyyy-mm-dd`, written as eight digits, or empty when it holds none, so a
/// file with no date sorts after every dated one.
fn dated(path: &str) -> String {
    let name: Vec<char> = path
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .chars()
        .collect();
    let mut found = String::new();
    for start in 0..name.len() {
        let digits = |range: std::ops::Range<usize>| {
            name.get(range)
                .filter(|part| part.iter().all(char::is_ascii_digit))
                .map(|part| part.iter().collect::<String>())
        };
        let plain = digits(start..start + 8);
        let dashed = (name.get(start + 4) == Some(&'-') && name.get(start + 7) == Some(&'-'))
            .then(|| {
                Some(format!(
                    "{}{}{}",
                    digits(start..start + 4)?,
                    digits(start + 5..start + 7)?,
                    digits(start + 8..start + 10)?
                ))
            })
            .flatten();
        if let Some(date) = plain.or(dashed).filter(|date| date.starts_with("20")) {
            found = date;
        }
    }
    found
}

#[cfg(test)]
mod tests;
