//! SQL statement generation and CTE planning for [`Statement`].

use std::fmt::Write as _;

use super::{Cursor, Statement, TITLE_CHARS, holds, literal, prose};

/// The FTS5 query that finds `text` as one string: a string in double
/// quotes, each quote in it doubled.
fn phrase(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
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
    JOIN main.sources AS b USING (repository) WHERE a.source <> b.source), {found}{entries_cte}, r AS (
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

/// SQL that matches `column` starting with `prefix`, using a B-tree range
/// when `prefix` ends in `/` (as every non-`doc` short type does).
pub(super) fn type_range(column: &str, prefix: &str) -> String {
    if let Some(stem) = prefix.strip_suffix('/') {
        let upper = format!("{stem}0");
        format!(
            "({column} >= {} AND {column} < {})",
            literal(prefix),
            literal(&upper)
        )
    } else {
        let length = prefix.len();
        format!("substr({column}, 1, {length}) = {}", literal(prefix))
    }
}

/// The `twins` deduplication filter on an entry CTE aliased `alias` whose
/// physical path is `physical` and logical path is `path`.
fn twins_filter(scoped: bool, alias: &str) -> String {
    if scoped {
        "1".to_owned()
    } else {
        format!(
            "NOT EXISTS (SELECT 1 FROM twins AS t LEFT JOIN temp.reached AS r ON r.source = t.other \
             LEFT JOIN main.decided AS d ON d.key = r.key AND d.path = {alias}.physical \
             LEFT JOIN temp.fresh AS f ON f.source = t.other AND f.path = {alias}.physical \
             WHERE t.source = {alias}.source AND length(coalesce(d.logical, f.logical)) < length({alias}.path))"
        )
    }
}

impl Statement {
    /// SQL whose one row counts the bodies and texts the index keeps, then
    /// for each of [`Statement::candidates`] the bodies and texts the
    /// trigram indexes find for it.
    pub(super) fn counts(&self) -> String {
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
    /// finds for it, and (unless `type:` excludes `doc`) of the texts whose
    /// heading holds it.
    fn narrowing_sets(&self) -> String {
        let mut sets = String::new();
        for (at, word) in self.narrowed.iter().enumerate() {
            let flag = (self.trigrams.iter().position(|text| text == word))
                .map_or_else(|| "0".to_owned(), |found| format!("h.f{found}"));
            let _ = write!(
                sets,
                "n{at} AS MATERIALIZED (\n    SELECT blob FROM main.bodies WHERE id IN (\
                 \n        SELECT rowid FROM main.bodies_fts WHERE bodies_fts MATCH {})\
                 \n    UNION SELECT x.blob FROM h JOIN main.texts AS x ON x.id = h.id WHERE {flag}",
                literal(&phrase(word)),
            );
            if !self.excludes_doc {
                let _ = write!(
                    sets,
                    "\n    UNION SELECT blob FROM main.texts WHERE {}",
                    holds("heading", word),
                );
            }
            sets.push_str("\n), ");
        }
        sets
    }

    /// `AND (<logical> LIKE ... OR <blob> IN n{at})` for each narrowed word
    /// starting at `from`.
    fn narrowed_filter(&self, logical_col: &str, blob_col: &str, from: usize) -> String {
        let mut filter = String::new();
        for (at, word) in self.narrowed.iter().enumerate().skip(from) {
            let _ = write!(
                filter,
                "\n        AND ({} OR {blob_col} IN n{at})",
                holds(logical_col, word)
            );
        }
        filter
    }

    /// The `e` CTE (and any helper CTEs `tb` / `raw_e`), driven from
    /// `blobs_type` when `type:` constrains typed records, from `n0` +
    /// `decided_logical` when narrowed by a word, or else from `resolved`.
    fn entries_cte(&self) -> String {
        let twins = twins_filter(self.scoped, "raw_e");
        if let Some(prefixes) = &self.type_prefixes {
            let tb = if prefixes.is_empty() {
                "SELECT blob, role, typed, type FROM main.blobs WHERE 0".to_owned()
            } else {
                prefixes
                    .iter()
                    .map(|prefix| {
                        format!(
                            "SELECT blob, role, typed, type FROM main.blobs WHERE {}",
                            type_range("type", prefix)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n    UNION ALL ")
            };
            let filter_d = self.narrowed_filter("d.logical", "d.blob", 0);
            let filter_f = self.narrowed_filter("f.logical", "f.blob", 0);
            return format!(
                "tb AS (\n    {tb}\n), raw_e AS (\n\
                 SELECT r.source, d.path AS physical, d.logical AS path, d.blob, d.kind, d.role, o.type\n\
                 FROM tb AS o\n\
                 CROSS JOIN main.decided AS d ON d.blob = o.blob AND d.role = o.role AND d.typed = o.typed\n\
                 CROSS JOIN temp.reached AS r ON r.key = d.key\n\
                 WHERE d.logical IS NOT NULL{filter_d}\n\
                 UNION ALL\n\
                 SELECT f.source, f.path AS physical, f.logical AS path, f.blob, f.kind, f.role, o.type\n\
                 FROM tb AS o\n\
                 CROSS JOIN temp.fresh AS f ON f.blob = o.blob AND f.role = o.role AND f.typed = o.typed\n\
                 WHERE f.logical IS NOT NULL{filter_f}\n\
                 ), e AS (\n\
                 SELECT source, physical, path, blob, kind, role, type FROM raw_e WHERE {twins}\n)"
            );
        }
        if let Some(first) = self.narrowed.first() {
            let rest_d = self.narrowed_filter("d.logical", "d.blob", 1);
            let rest_f = self.narrowed_filter("f.logical", "f.blob", 1);
            let like_d = holds("d.logical", first);
            let like_f = holds("f.logical", first);
            return format!(
                "raw_e AS (\n\
                 SELECT r.source, d.path AS physical, d.logical AS path, d.blob, d.kind, d.role, d.typed\n\
                 FROM n0\n\
                 CROSS JOIN main.decided AS d ON d.blob = n0.blob\n\
                 CROSS JOIN temp.reached AS r ON r.key = d.key\n\
                 WHERE d.logical IS NOT NULL{rest_d}\n\
                 UNION ALL\n\
                 SELECT r.source, d.path AS physical, d.logical AS path, d.blob, d.kind, d.role, d.typed\n\
                 FROM temp.reached AS r\n\
                 CROSS JOIN main.decided AS d ON d.key = r.key\n\
                 WHERE d.logical IS NOT NULL AND {like_d}\n\
                 AND (d.blob IS NULL OR d.blob NOT IN n0){rest_d}\n\
                 UNION ALL\n\
                 SELECT f.source, f.path AS physical, f.logical AS path, f.blob, f.kind, f.role, f.typed\n\
                 FROM n0\n\
                 CROSS JOIN temp.fresh AS f ON f.blob = n0.blob\n\
                 WHERE f.logical IS NOT NULL{rest_f}\n\
                 UNION ALL\n\
                 SELECT f.source, f.path AS physical, f.logical AS path, f.blob, f.kind, f.role, f.typed\n\
                 FROM temp.fresh AS f\n\
                 WHERE f.logical IS NOT NULL AND {like_f}\n\
                 AND (f.blob IS NULL OR f.blob NOT IN n0){rest_f}\n\
                 ), e AS (\n\
                 SELECT raw_e.source, raw_e.physical, raw_e.path, raw_e.blob, raw_e.kind, raw_e.role, o.type\n\
                 FROM raw_e\n\
                 LEFT JOIN main.blobs AS o\n\
                 ON o.blob = CASE WHEN raw_e.role IS NOT NULL THEN raw_e.blob END\n\
                 AND o.role = raw_e.role AND o.typed = raw_e.typed\n\
                 WHERE {twins}\n)"
            );
        }
        let scoped = if self.scoped { "1" } else { "0" };
        format!(
            "e AS (\n\
             SELECT e.source, e.path AS physical, e.logical AS path, e.blob, e.kind, e.role, o.type\n\
             FROM resolved AS e\n\
             LEFT JOIN main.blobs AS o\n\
             ON o.blob = CASE WHEN e.role IS NOT NULL THEN e.blob END AND o.role = e.role\n\
             AND o.typed = e.typed\n\
             WHERE e.logical IS NOT NULL\n\
             AND ({scoped} OR NOT EXISTS (SELECT 1 FROM twins AS t LEFT JOIN temp.reached AS r ON r.source = t.other\n\
             LEFT JOIN main.decided AS d ON d.key = r.key AND d.path = e.path\n\
             LEFT JOIN temp.fresh AS f ON f.source = t.other AND f.path = e.path\n\
             WHERE t.source = e.source AND length(coalesce(d.logical, f.logical)) < length(e.logical)))\n)"
        )
    }

    /// `entries` with `h`, the texts the trigram index finds for the words
    /// of [`Statement::trigrams`], joined to each entry's text, or with no
    /// `h` when there are none.
    fn found(&self, entries: &str) -> String {
        let entries_cte = self.entries_cte();
        let entries = entries.replace("{entries_cte}", &entries_cte);
        if self.trigrams.is_empty() {
            return ["{found}", "{flags}", "{join}", "{columns}"]
                .iter()
                .fold(entries, |sql, slot| sql.replace(slot, ""));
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
        let sets = self.narrowing_sets();
        let found = format!(
            "h AS MATERIALIZED (\n    SELECT id, {} FROM (\n        {}\n    ) GROUP BY id\n), {sets}",
            flags.join(", "),
            matched.join("\n        UNION ALL ")
        );
        entries
            .replace("{found}", &found)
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
        let entries = self.found(&entries);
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
