//! `board search`: a query in Board's search syntax ([`board_search`]),
//! compiled to one SQL statement over the `entries` view and run through
//! the same snapshot as `board query` (docs/commands/search.md).
//!
//! A word matches as a substring of the entry's path, its title, its body
//! and its text: the prose of a Markdown file, or the text of a JSON file
//! with no `$type`. A phrase matches as one string. A word of three or more
//! characters matches a text through the trigram index `texts_fts`, which
//! folds Unicode case, so a warm search reads no prose. Before any body is
//! read, each such word that is not rare narrows the entries to those the
//! trigram indexes `bodies_fts` and `texts_fts` find for it, or whose path
//! or heading holds it ([`Board::narrowed`]). A shorter word,
//! which a trigram index cannot answer, and every word against a path, a
//! title or a body, match with SQLite's `LIKE`, which folds ASCII case as it
//! compares, so no lower-case copy of a body is made. `type:` takes
//! the short names of [`board_search::fields::TYPES`], each matching every
//! version of its type, and `type:doc` the entries with no `$type`.
//! `from:` matches `by.person`, `by.agent` or `by.program`, and `from:me`
//! the owner the known boards file names. `path:` matches the start of the
//! logical path. A leading minus wraps its part in `NOT`.
//!
//! No text from the query reaches the statement as text. Every value goes
//! in as a blob literal of its UTF-8 bytes in hex, cast to text, so the
//! statement holds only hex digits where the query had words.

use std::fmt::Write as _;
use std::path::Path;

use board_search::fields::{self, short_type};
use board_search::{Field, Part, Query, QueryError as SyntaxError, Term};
use serde_json::Value;

use board_index::{Deadline, View};

use crate::board::Board;
use crate::query::{QueryError, TYPED_QUERY_TIME, retried};

/// The most results `search` returns unless asked otherwise.
pub const SEARCH_LIMIT: usize = 50;
/// The most results one page holds.
pub const SEARCH_MAX: usize = 1000;
/// The most characters of a title a result carries.
pub const TITLE_CHARS: usize = 300;

/// One entry that matched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// The entry's logical path.
    pub path: String,
    /// The entry's `$type`, when it has one.
    pub kind: Option<String>,
    /// The record's title, or the field that stands for one; for an entry
    /// with no `$type`, its first heading or its file name. Cut to
    /// [`TITLE_CHARS`] characters.
    pub title: Option<String>,
    /// How many of the query's words and phrases its title holds.
    pub title_hits: i64,
    /// How many of the query's words and phrases its body or text holds.
    pub body_hits: i64,
    /// When the working tree last changed the file, in nanoseconds since
    /// the epoch, or [`i64::MIN`] for an entry of a mount.
    pub modified_ns: i64,
}

/// Where a page of results ends: the sort key of its last result. The next
/// page starts after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    title_hits: i64,
    body_hits: i64,
    modified_ns: i64,
    path: String,
}

impl Cursor {
    /// The cursor after `found`.
    pub fn after(found: &Hit) -> Self {
        Self {
            title_hits: found.title_hits,
            body_hits: found.body_hits,
            modified_ns: found.modified_ns,
            path: found.path.clone(),
        }
    }

    /// The cursor as `board search --after` takes it: the two counts, the
    /// modification time and the path in hex, separated by dots, such as
    /// `1.2.1700000000000000000.2f7461736b73`.
    pub fn text(&self) -> String {
        format!(
            "{}.{}.{}.{}",
            self.title_hits,
            self.body_hits,
            self.modified_ns,
            board_index::hex(self.path.as_bytes())
        )
    }

    /// The cursor that `text` spells, or `None` when it is not one that
    /// [`Cursor::text`] printed.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.splitn(4, '.');
        let title_hits = parts.next()?.parse().ok()?;
        let body_hits = parts.next()?.parse().ok()?;
        let modified_ns = parts.next()?.parse().ok()?;
        let path = unhex(parts.next()?)?;
        Some(Self {
            title_hits,
            body_hits,
            modified_ns,
            path,
        })
    }
}

/// What a search returned.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchReport {
    pub results: Vec<Hit>,
    /// Where the next page starts, when more records match.
    pub next: Option<Cursor>,
    pub memory: Option<board_index::Fallback>,
}

impl Board {
    /// Runs `query` over every entry of the board and its mounts, through
    /// the index kept under `cache`, returning at most `limit` results that
    /// come after `after`. The statement is the one [`compile`] gives.
    pub fn search(
        &self,
        statement: &Statement,
        limit: usize,
        after: Option<&Cursor>,
        cache: Option<&Path>,
    ) -> Result<SearchReport, QueryError> {
        let report = retried(|| {
            let (view, memory) = self.decided(cache)?;
            // The count and the page share one deadline, so a search waits
            // at most its 5 seconds in all.
            let deadline = Deadline::start(TYPED_QUERY_TIME);
            let sql = (self.narrowed(&view, statement, &deadline)?).sql(after, Some(limit));
            self.run_until(&view, memory, &sql, limit, None, &deadline)
        })?;
        let results: Vec<Hit> = report.rows.iter().filter_map(|row| found(row)).collect();
        let next = (report.truncated)
            .then(|| results.last().map(Cursor::after))
            .flatten();
        Ok(SearchReport {
            results,
            next,
            memory: report.memory,
        })
    }
}

impl Board {
    /// `statement` narrowed by each word of [`Statement::candidates`] that
    /// the trigram indexes find in at most a quarter of the bodies and
    /// texts the index keeps. Narrowing by a word most entries hold costs
    /// more than it saves: on a board of 66,000 entries it took
    /// `type:task the` from 84 to 148 ms.
    /// The count runs within what is left of `deadline`.
    pub(crate) fn narrowed(
        &self,
        view: &View,
        statement: &Statement,
        deadline: &Deadline,
    ) -> Result<Statement, QueryError> {
        if statement.candidates.is_empty() {
            return Ok(statement.clone());
        }
        let timed = self.timed("search.count");
        let rows = view.query_within(&statement.counts(), 1, None, deadline)?;
        drop(timed);
        let counts: Vec<i64> = (rows.rows.iter().flatten())
            .map(|count| count.as_i64().unwrap_or(i64::MAX))
            .collect();
        let Some((all, each)) = counts.split_first() else {
            return Ok(statement.clone());
        };
        let narrowed = (statement.candidates.iter().zip(each))
            .filter(|(_, found)| found.saturating_mul(4) <= *all)
            .map(|(word, _)| word.clone())
            .collect();
        Ok(Statement {
            narrowed,
            ..statement.clone()
        })
    }
}

/// A result from one row of the statement: path, type, title, the two
/// counts and the modification time.
fn found(row: &[Value]) -> Option<Hit> {
    let text = |at: usize| row.get(at).and_then(Value::as_str).map(str::to_owned);
    let count = |at: usize| row.get(at).and_then(Value::as_i64).unwrap_or(0);
    Some(Hit {
        path: text(0)?,
        kind: text(1),
        title: text(2),
        title_hits: count(3),
        body_hits: count(4),
        modified_ns: row.get(5).and_then(Value::as_i64).unwrap_or(i64::MIN),
    })
}

/// A parsed query ready to run: its filters and the words it ranks by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement {
    /// The `WHERE` condition, or `1` for a query with no parts.
    condition: String,
    /// The words and phrases that are not excluded, which the ranking
    /// counts.
    ranked: Vec<String>,
    /// Each distinct word and phrase the trigram index answers, in order:
    /// the one at `n` is the flag `f<n>` of each text in `h`.
    trigrams: Vec<String>,
    /// Whether a word reads the prose, because it is too short for the
    /// trigram index.
    scans: bool,
    /// Each distinct word and phrase that is not excluded, is one the
    /// trigram indexes answer, and holds no `"`, `\` or control character,
    /// so a body holds it whenever the record's title does: the words the
    /// entries may be narrowed by before any is read.
    candidates: Vec<String>,
    /// The candidates the entries are narrowed by.
    narrowed: Vec<String>,
    /// Whether a part filters by path, or else each file shows once, by its shortest path.
    scoped: bool,
}

/// The statement for `query`, with `from:me` read as `owner`, the owner the
/// known boards file names, or `None` when it names none. `query` is one
/// that [`fields::read`] gave, so each `type:` value is a short type's name;
/// any other value matches nothing.
///
/// # Errors
///
/// Returns every `path:` value that does not start with `/` and every
/// `from:me` when `owner` is `None`, in the order of the text, so nothing
/// runs for a query with an error.
pub fn compile(query: &Query, owner: Option<&str>) -> Result<Statement, Vec<SyntaxError>> {
    let mut errors = fields::check(query);
    let (mut filters, mut words) = (Vec::new(), Vec::new());
    let mut ranked = Vec::new();
    let (mut trigrams, mut candidates): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    for part in query.parts() {
        if let Term::Word { text } | Term::Phrase { text } = &part.term
            && indexed(text)
        {
            if !trigrams.contains(text) {
                trigrams.push(text.clone());
            }
            if !part.negated && in_body(text) && !candidates.contains(text) {
                candidates.push(text.clone());
            }
        }
    }
    for part in query.parts() {
        let texts = matches!(part.term, Term::Word { .. } | Term::Phrase { .. });
        match condition(part, owner, &trigrams) {
            Ok(condition) if texts => words.push(condition),
            Ok(condition) => filters.push(condition),
            Err(mut unknown) => errors.append(&mut unknown),
        }
        if let (false, Term::Word { text } | Term::Phrase { text }) = (part.negated, &part.term) {
            ranked.push(text.clone());
        }
    }
    if !errors.is_empty() {
        errors.sort_by_key(|error| error.span.start);
        return Err(errors);
    }
    // The filters come first, so an entry they rule out is never searched
    // for the words, which read the whole body and text.
    filters.append(&mut words);
    let conditions = filters;
    let condition = if conditions.is_empty() {
        "1".to_owned()
    } else {
        conditions.join(" AND ")
    };
    let scans = query.parts().iter().any(|part| match &part.term {
        Term::Word { text } | Term::Phrase { text } => !indexed(text),
        Term::Filter { .. } => false,
    });
    Ok(Statement {
        condition,
        ranked,
        trigrams,
        scans,
        candidates,
        narrowed: Vec::new(),
        scoped: (query.parts().iter())
            .any(|part| matches!(&part.term, Term::Filter { field, .. } if *field == Field::Path)),
    })
}

/// Whether the trigram index answers `text`: it holds three or more
/// characters, so every match holds one of its trigrams.
fn indexed(text: &str) -> bool {
    text.chars().nth(2).is_some()
}

/// SQL that is 1 when the entry's text holds `text` and 0 when it does not:
/// the text's flag for it in `h`, the texts the trigram index finds, or a
/// `LIKE` scan of the prose when the index cannot answer it.
fn prose(text: &str, trigrams: &[String]) -> String {
    match trigrams.iter().position(|indexed| indexed == text) {
        Some(at) => format!("(f{at})"),
        None => holds("x", text),
    }
}

/// The FTS5 query that finds `text` as one string: a string in double
/// quotes, each quote in it doubled.
fn phrase(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// The SQL condition of one part, with the words of `trigrams` read from
/// their sets, or the `from:me` values that name nobody because `owner` is
/// `None`. A `type:` value that names no short type matches nothing, and
/// [`fields::read`] takes such a value out first. A `path:` value that does
/// not start with `/` matches nothing, and [`fields::check`] reports it.
fn condition(
    part: &Part,
    owner: Option<&str>,
    trigrams: &[String],
) -> Result<String, Vec<SyntaxError>> {
    let matched = match &part.term {
        Term::Word { text } | Term::Phrase { text } => {
            let (body, prose, path) =
                (holds("b", text), prose(text, trigrams), holds("path", text));
            if in_body(text) {
                let heading = holds("hd", text);
                format!("({body} OR {prose} OR {path} OR (k = '' AND {heading}))")
            } else {
                let title = holds("t", text);
                format!("({body} OR {prose} OR {path} OR {title})")
            }
        }
        Term::Filter {
            field: Field::Type,
            values,
        } => {
            let any: Vec<String> = values
                .iter()
                .filter_map(|value| short_type(&value.text))
                .map(|short| match short.prefix {
                    Some(prefix) => {
                        let length = prefix.len();
                        format!("substr(k, 1, {length}) = {}", literal(prefix))
                    }
                    None => "k = ''".to_owned(),
                })
                .collect();
            any_of(&any)
        }
        Term::Filter {
            field: Field::Path,
            values,
        } => {
            let any: Vec<String> = values
                .iter()
                .filter(|value| value.text.starts_with('/'))
                .map(|value| {
                    let length = value.text.chars().count();
                    format!("substr(path, 1, {length}) = {}", literal(&value.text))
                })
                .collect();
            any_of(&any)
        }
        Term::Filter {
            field: Field::From,
            values,
        } => {
            let mut unknown = Vec::new();
            let mut any = Vec::new();
            for value in values {
                let me = value.text.eq_ignore_ascii_case("me");
                let Some(name) = (if me { owner } else { Some(value.text.as_str()) }) else {
                    unknown.push(fields::unknown_person(value));
                    continue;
                };
                let name = literal(&name.to_ascii_lowercase());
                any.push(format!(
                    "person = {name} OR agent = {name} OR program = {name}"
                ));
            }
            if !unknown.is_empty() {
                return Err(unknown);
            }
            any_of(&any)
        }
    };
    Ok(if part.negated {
        format!("NOT {matched}")
    } else {
        matched
    })
}

/// SQL that is 1 when `column` holds `text` in any ASCII case and 0 when it
/// does not: `LIKE`, with each `%`, `_` and `\` in `text` escaped by `\`.
pub(crate) fn holds(column: &str, text: &str) -> String {
    let mut pattern = String::with_capacity(text.len() + 2);
    pattern.push('%');
    for character in text.chars() {
        if matches!(character, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern.push('%');
    format!(
        "({column} LIKE {} ESCAPE {})",
        literal(&pattern),
        literal("\\")
    )
}

/// Whether a record's title that holds `text` always has a body that holds
/// it too, so the title need not be read to decide a match. The body is the
/// record's JSON, which writes a string as it is apart from `"`, `\` and
/// control characters, so a title holds such text only when the body does.
/// An entry with no `$type` has a heading or a file name for a title; its
/// path holds the file name, so only the heading is read.
fn in_body(text: &str) -> bool {
    !text
        .chars()
        .any(|character| matches!(character, '"' | '\\') || character.is_control())
}

/// `conditions` joined by `OR` in parentheses, or `0` when there are none.
fn any_of(conditions: &[String]) -> String {
    if conditions.is_empty() {
        "(0)".to_owned()
    } else {
        format!("({})", conditions.join(" OR "))
    }
}

/// The entries with the columns the conditions read: `path`; `t`, the
/// title; `b`, a record's body; `x`, the text of a Markdown file or of a
/// JSON file with no `$type`, or empty text when `{prose}` is `NULL`;
/// `f0`, `f1` and on, 1 when the trigram index finds that word of
/// [`Statement::trigrams`] in that text and 0 otherwise; `hd`, that
/// text's first heading; `k`, the type; `m`, when the working tree last
/// changed the file, or the smallest integer for an entry of a mount; and
/// `person`, `agent` and `program`, from `by`, in lower case. Each is empty
/// text where the entry has none. A record's title is the first of
/// `title`, `summary`, `decision`, `words` and `question` that it has, so a
/// question or a decision has one. An entry with no `$type` is titled by
/// its first heading, or by its file name when it has none. A word's
/// condition reads the body, the text and the path before the title,
/// because a record's title costs a read of the JSON for each record.
/// Each join's key is `NULL` where the entry's kind, role or source can
/// have no row, so that entry costs no lookup, which took about 40 ms off
/// a three-word search on a board of 91,000 entries. `{found}` is `h`,
/// each text the trigram index finds for some word with a flag for each
/// word, so each word queries the index once, and `n0`, `n1` and on, the
/// blobs that may hold each word the entries are narrowed by.
const ENTRIES: &str = "\
WITH twins AS MATERIALIZED (SELECT a.source, b.source AS other FROM main.sources AS a
    JOIN main.sources AS b USING (repository) WHERE a.source <> b.source), {found}e AS (
    SELECT e.source, e.path AS physical, e.logical AS path, e.blob, e.kind, e.role, o.type
    FROM resolved AS e
    LEFT JOIN main.blobs AS o
        ON o.blob = CASE WHEN e.role IS NOT NULL THEN e.blob END AND o.role = e.role
            AND o.typed = e.typed
    WHERE e.logical IS NOT NULL{narrowed}
        AND ({scoped} OR NOT EXISTS (SELECT 1 FROM twins AS t LEFT JOIN temp.reached AS r ON r.source = t.other
            LEFT JOIN main.decided AS d ON d.key = r.key AND d.path = e.path
            LEFT JOIN temp.fresh AS f ON f.source = t.other AND f.path = e.path
            WHERE t.source = e.source AND length(coalesce(d.logical, f.logical)) < length(e.logical)))
), r AS (
    SELECT e.path, e.type, b.body, {prose} AS prose{flags},
        coalesce(x.heading, '') AS hd,
        CASE WHEN e.type IS NULL
            THEN coalesce(x.heading,
                substr(e.path, length(rtrim(e.path, replace(e.path, '/', ''))) + 1))
            ELSE CAST(coalesce(json_extract(b.body, '$.title'), json_extract(b.body, '$.summary'),
                json_extract(b.body, '$.decision'), json_extract(b.body, '$.words'),
                json_extract(b.body, '$.question')) AS TEXT)
        END AS title,
        coalesce(w.modified_ns, -9223372036854775808) AS m
    FROM e
    LEFT JOIN main.bodies AS b ON
        b.blob = CASE WHEN e.type IS NOT NULL AND e.kind <> 'pointer' THEN e.blob END
    LEFT JOIN main.texts AS x ON x.blob = CASE
        WHEN e.role = 'markdown' OR (e.role = 'json' AND e.type IS NULL) THEN e.blob END{join}
    LEFT JOIN main.worktree AS w
        ON w.path = CASE WHEN e.source = 'worktree' THEN e.physical END
), c AS (
    SELECT path, type, title, m{columns}, hd,
        coalesce(title, '') AS t, coalesce(body, '') AS b, coalesce(prose, '') AS x,
        coalesce(type, '') AS k,
        lower(coalesce(json_extract(body, '$.by.person'), '')) AS person,
        lower(coalesce(json_extract(body, '$.by.agent'), '')) AS agent,
        lower(coalesce(json_extract(body, '$.by.program'), '')) AS program
    FROM r
)";

impl Statement {
    /// SQL whose one row counts the bodies and texts the index keeps, then
    /// for each of [`Statement::candidates`] the bodies and texts the
    /// trigram indexes find for it.
    fn counts(&self) -> String {
        let mut sql =
            "SELECT (SELECT count(*) FROM main.bodies) + (SELECT count(*) FROM main.texts)"
                .to_owned();
        for word in &self.candidates {
            let word = literal(&phrase(word));
            let _ = write!(
                sql,
                ",\n    (SELECT count(*) FROM main.bodies_fts WHERE bodies_fts MATCH {word})\
                 \n    + (SELECT count(*) FROM main.texts_fts WHERE texts_fts MATCH {word})"
            );
        }
        sql
    }

    /// `n0`, `n1` and on, one for each word of [`Statement::narrowed`]:
    /// the blobs of the bodies `bodies_fts` finds for it, of the texts `h`
    /// finds for it, and of the texts whose heading holds it. And the
    /// condition that keeps only the entries whose path holds each word or
    /// whose blob is in its set. A record whose body does not hold a word
    /// has a title that does not either ([`in_body`]), and `LIKE` folds
    /// only ASCII case where the trigram indexes fold Unicode case, so an
    /// entry left out matches no condition of that word.
    fn narrowing(&self) -> (String, String) {
        let (mut sets, mut condition) = (String::new(), String::new());
        for (at, word) in self.narrowed.iter().enumerate() {
            let flag = (self.trigrams.iter().position(|text| text == word))
                .map_or_else(|| "0".to_owned(), |found| format!("h.f{found}"));
            let _ = write!(
                sets,
                "n{at} AS (\n    SELECT blob FROM main.bodies WHERE id IN (\
                 \n        SELECT rowid FROM main.bodies_fts WHERE bodies_fts MATCH {})\
                 \n    UNION SELECT x.blob FROM h JOIN main.texts AS x ON x.id = h.id WHERE {flag}\
                 \n    UNION SELECT blob FROM main.texts WHERE {}\n), ",
                literal(&phrase(word)),
                holds("heading", word),
            );
            let _ = write!(
                condition,
                "\n        AND ({} OR e.blob IN n{at})",
                holds("e.logical", word)
            );
        }
        (sets, condition)
    }

    /// `entries` with `h`, the texts the trigram index finds for the words
    /// of [`Statement::trigrams`], joined to each entry's text, or with no
    /// `h` when there are none.
    fn found(&self, entries: &str) -> String {
        if self.trigrams.is_empty() {
            return ["{found}", "{flags}", "{join}", "{columns}", "{narrowed}"]
                .iter()
                .fold(entries.to_owned(), |sql, slot| sql.replace(slot, ""));
        }
        let (mut flags, mut matched) = (Vec::new(), Vec::new());
        let (mut columns, mut read) = (String::new(), String::new());
        for (at, text) in self.trigrams.iter().enumerate() {
            flags.push(format!("max(n = {at}) AS f{at}"));
            let _ = write!(read, ", coalesce(h.f{at}, 0) AS f{at}");
            matched.push(format!(
                "SELECT rowid AS id, {at} AS n FROM main.texts_fts WHERE texts_fts MATCH {}",
                literal(&phrase(text))
            ));
            let _ = write!(columns, ", f{at}");
        }
        let (sets, narrowed) = self.narrowing();
        let found = format!(
            "h AS (\n    SELECT id, {} FROM (\n        {}\n    ) GROUP BY id\n), {sets}",
            flags.join(", "),
            matched.join("\n        UNION ALL ")
        );
        entries
            .replace("{found}", &found)
            .replace("{narrowed}", &narrowed)
            .replace("{flags}", &read)
            .replace("{join}", "\n    LEFT JOIN h ON h.id = x.id")
            .replace("{columns}", &columns)
    }

    /// The SQL: each matching entry's path, type, title cut to
    /// [`TITLE_CHARS`], how many ranked words its title and its body or text
    /// hold, and when the working tree last changed it: most title words
    /// first, then most body words, then newest, then by path, starting
    /// after `after`. With a `page` size, it returns one row past the page,
    /// which says whether more match, and no more, so `SQLite` keeps only
    /// that many rows as it sorts.
    pub fn sql(&self, after: Option<&Cursor>, page: Option<usize>) -> String {
        let hits = |held: &dyn Fn(&str) -> String| {
            if self.ranked.is_empty() {
                return "0".to_owned();
            }
            let counted: Vec<String> = (self.ranked.iter()).map(|word| held(word)).collect();
            counted.join(" + ")
        };
        let titled = hits(&|word| holds("t", word));
        let bodied =
            hits(&|word| format!("({} OR {})", holds("b", word), prose(word, &self.trigrams)));
        // Only a word too short for the trigram index reads the prose.
        let entries = ENTRIES.replace("{prose}", if self.scans { "x.body" } else { "NULL" });
        let entries = self.found(&entries.replace("{scoped}", if self.scoped { "1" } else { "0" }));
        let mut sql = format!(
            "{entries}, s AS (
    SELECT path, type, substr(title, 1, {TITLE_CHARS}) AS title,
        {titled} AS title_hits, {bodied} AS body_hits, m
    FROM c WHERE {}
)
SELECT path, type, title, title_hits, body_hits, m FROM s",
            self.condition
        );
        if let Some(after) = after {
            let (title, body) = (after.title_hits, after.body_hits);
            let (modified, path) = (after.modified_ns, literal(&after.path));
            let _ = write!(
                sql,
                "\nWHERE title_hits < {title} OR (title_hits = {title} AND (body_hits < {body} \
                 OR (body_hits = {body} AND (m < {modified} \
                 OR (m = {modified} AND path > {path})))))"
            );
        }
        sql.push_str("\nORDER BY title_hits DESC, body_hits DESC, m DESC, path");
        if let Some(page) = page {
            let _ = write!(sql, "\nLIMIT {}", page.saturating_add(1));
        }
        sql
    }
}

/// `text` as SQL that reads back as the same text: a blob literal of its
/// UTF-8 bytes, cast to text. It holds only hex digits, so no character of
/// `text` reaches the statement.
pub(crate) fn literal(text: &str) -> String {
    format!("CAST(X'{}' AS TEXT)", board_index::hex(text.as_bytes()))
}

/// The text that the lower-case or upper-case hex `text` spells, or `None`
/// when it is not hex of UTF-8.
fn unhex(text: &str) -> Option<String> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect();
    String::from_utf8(bytes?).ok()
}

#[cfg(test)]
mod tests;
