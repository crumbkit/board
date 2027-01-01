//! `board search`: a query in Board's search syntax ([`syntax`]),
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
//! or heading holds it (`Board::narrowed`). A shorter word,
//! which a trigram index cannot answer, and every word against a path, a
//! title or a body, match with SQLite's `LIKE`, which folds ASCII case as it
//! compares, so no lower-case copy of a body is made. `type:` takes
//! the short names of [`fields::TYPES`], each matching every
//! version of its type, and `type:doc` the entries with no `$type`.
//! `from:` matches `by.person`, `by.agent` or `by.program`, and `from:me`
//! the owner the known boards file names. `path:` matches the start of the
//! logical path. A leading minus wraps its part in `NOT`.
//!
//! No text from the query reaches the statement as text. Every value goes
//! in as a blob literal of its UTF-8 bytes in hex, cast to text, so the
//! statement holds only hex digits where the query had words.

use std::path::Path;

use serde_json::Value;

use board_index::{Deadline, View};

use crate::board::Board;
use crate::query::{QueryError as IndexQueryError, TYPED_QUERY_TIME, retried};
use sql::type_range;
use syntax::fields::short_type;

pub mod syntax;

pub use syntax::{
    ErrorCode, Field, MAX_CHARS, Part, Query, QueryError, Span, Term, Value as SyntaxValue, fields,
    parse,
};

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
    ) -> Result<SearchReport, IndexQueryError> {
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
    ) -> Result<Statement, IndexQueryError> {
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
        let mut paired: Vec<(&String, i64)> = (statement.candidates.iter().zip(each))
            .filter(|(_, found)| found.saturating_mul(4) <= *all)
            .map(|(word, found)| (word, *found))
            .collect();
        paired.sort_by_key(|(_, found)| *found);
        let narrowed = paired.into_iter().map(|(word, _)| word.clone()).collect();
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
    /// The candidates the entries are narrowed by, rarest first.
    narrowed: Vec<String>,
    /// Whether a part filters by path, or else each file shows once, by its shortest path.
    scoped: bool,
    /// Whether `type:` filters rule out untyped (`doc`) entries, so `heading`
    /// scans in `main.texts` can be skipped.
    excludes_doc: bool,
    /// Positive `type:` prefixes that every matching entry must satisfy, when
    /// at least one non-negated `type:` filter excludes `doc`. `Some(vec![])`
    /// means contradictory or unknown types that match nothing.
    type_prefixes: Option<Vec<&'static str>>,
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
pub fn compile(query: &Query, owner: Option<&str>) -> Result<Statement, Vec<QueryError>> {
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
    let excludes_doc = query.parts().iter().any(|part| match &part.term {
        Term::Filter {
            field: Field::Type,
            values,
        } => {
            let has_doc = values
                .iter()
                .filter_map(|value| short_type(&value.text))
                .any(|short| short.prefix.is_none());
            if part.negated { has_doc } else { !has_doc }
        }
        _ => false,
    });
    let mut type_prefixes: Option<Vec<&'static str>> = None;
    for part in query.parts() {
        if !part.negated
            && let Term::Filter {
                field: Field::Type,
                values,
            } = &part.term
        {
            let mut has_doc = false;
            let mut part_prefixes = Vec::new();
            for short in values.iter().filter_map(|v| short_type(&v.text)) {
                match short.prefix {
                    Some(prefix) => {
                        if !part_prefixes.contains(&prefix) {
                            part_prefixes.push(prefix);
                        }
                    }
                    None => has_doc = true,
                }
            }
            if !has_doc {
                type_prefixes = Some(match type_prefixes {
                    None => part_prefixes,
                    Some(existing) => existing
                        .into_iter()
                        .filter(|p| part_prefixes.contains(p))
                        .collect(),
                });
            }
        }
    }
    Ok(Statement {
        condition,
        ranked,
        trigrams,
        scans,
        candidates,
        narrowed: Vec::new(),
        scoped: (query.parts().iter())
            .any(|part| matches!(&part.term, Term::Filter { field, .. } if *field == Field::Path)),
        excludes_doc,
        type_prefixes,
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

/// The SQL condition of one part, with the words of `trigrams` read from
/// their sets, or the `from:me` values that name nobody because `owner` is
/// `None`. A `type:` value that names no short type matches nothing, and
/// [`fields::read`] takes such a value out first. A `path:` value that does
/// not start with `/` matches nothing, and [`fields::check`] reports it.
fn condition(
    part: &Part,
    owner: Option<&str>,
    trigrams: &[String],
) -> Result<String, Vec<QueryError>> {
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
                    Some(prefix) => type_range("k", prefix),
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

mod sql;
#[cfg(test)]
mod tests;
