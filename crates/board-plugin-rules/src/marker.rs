//! Owed markers: comments of the form `owed: <rule path> - <next step>`
//! that a file of a mounted repository carries on or above a shortcut an
//! obligation records. A marker counts only inside a comment, so prose and
//! code that merely quote the words are left alone.

use std::collections::BTreeMap;

use board_model::LogicalPath;
use board_ops::{Host, PluginError};
use serde::{Deserialize, Serialize};

use crate::check::{self, under};
use crate::index;

/// How a file writes its comments, which decides where a marker counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Syntax {
    /// A marker counts after a line comment or block comment opener:
    /// `//`, `#`, `/*`, `*`, `--` or `;`.
    Code,
    /// A marker counts only inside `<!-- -->`, as in Markdown and HTML.
    Markup,
}

/// One marker: the line it is on, counted from 1, the rule path it names,
/// and the next step it gives, none when it gives none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Marker {
    pub(crate) line: usize,
    pub(crate) rule: String,
    pub(crate) next: Option<String>,
}

// Deliberately short: the extensions and file names of the languages the
// mounted repositories use, each with the one comment style it needs. A
// file this table does not know, such as `.json`, `.lock` or `.txt`, is
// never scanned and never needs a marker. A language that a repository
// starts to use, and whose obligations need markers, gets its line here.
const CODE: &[&str] = &[
    "rs", "py", "pyi", "rb", "rake", "go", "js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx",
    "swift", "kt", "kts", "java", "scala", "c", "h", "cc", "cpp", "hpp", "m", "mm", "cs", "sh",
    "bash", "zsh", "fish", "toml", "yaml", "yml", "sql", "lua", "hs", "el", "clj", "ex", "exs",
    "erl", "css", "scss", "sass", "less", "php", "pl", "tf", "nix", "proto", "gradle", "ini",
    "cfg", "conf", "erb",
];
const CODE_NAMES: &[&str] = &[
    "Dockerfile",
    "Makefile",
    "Justfile",
    "justfile",
    "Rakefile",
    "Gemfile",
    "Procfile",
    "Brewfile",
];
const MARKUP: &[&str] = &["md", "markdown", "html", "htm", "xml", "svg"];

/// The comment syntax of the file at `path`, by its name or extension, or
/// none for a file that has no comments, such as JSON.
pub(crate) fn syntax(path: &str) -> Option<Syntax> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if CODE_NAMES.contains(&name) || name.starts_with("Dockerfile.") {
        return Some(Syntax::Code);
    }
    let (stem, extension) = name.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    if CODE.contains(&extension) {
        Some(Syntax::Code)
    } else if MARKUP.contains(&extension) {
        Some(Syntax::Markup)
    } else {
        None
    }
}

/// The word a marker starts with.
const WORD: &str = "owed:";

/// What may stand before [`WORD`] on a line of code, after any spaces.
const OPENERS: &[&str] = &["//", "//!", "#", "/*", "*", "--", ";"];

/// Each marker in `text`, in line order.
pub(crate) fn markers(text: &str, syntax: Syntax) -> Vec<Marker> {
    let mut found = Vec::new();
    // Whether an HTML comment opened on an earlier line is still open.
    let mut open = false;
    for (index, line) in text.lines().enumerate() {
        for (at, _) in line.match_indices(WORD) {
            let before = &line[..at];
            let counts = match syntax {
                Syntax::Code => {
                    let before = before.trim_end();
                    OPENERS.iter().any(|opener| before.ends_with(opener))
                }
                Syntax::Markup => inside_comment(before, open),
            };
            if counts && let Some((rule, next)) = parsed(&line[at + WORD.len()..], syntax) {
                found.push(Marker {
                    line: index + 1,
                    rule,
                    next,
                });
            }
        }
        if syntax == Syntax::Markup {
            open = still_open(line, open);
        }
    }
    found
}

/// Whether text that ends with `before` lies just inside an HTML comment,
/// with nothing but spaces between the comment's opener and its end:
/// opened on this line, or on an earlier one when `open` and not closed
/// since.
fn inside_comment(before: &str, open: bool) -> bool {
    let opened = before.rfind("<!--");
    let closed = before.rfind("-->");
    match (opened, closed) {
        (Some(opened), closed) if closed.is_none_or(|closed| closed < opened) => {
            before[opened + "<!--".len()..].trim().is_empty()
        }
        (None, None) => open && before.trim().is_empty(),
        _ => false,
    }
}

/// Whether an HTML comment is open at the end of `line`, given whether one
/// was open at its start.
fn still_open(line: &str, open: bool) -> bool {
    match (line.rfind("<!--"), line.rfind("-->")) {
        (Some(opened), Some(closed)) => opened > closed,
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => open,
    }
}

/// The rule path and next step of the text after [`WORD`], or none when it
/// names no path from the root. The next step follows ` - ` and ends
/// before a comment's closer.
fn parsed(rest: &str, syntax: Syntax) -> Option<(String, Option<String>)> {
    let rest = rest.trim_start();
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let (rule, rest) = rest.split_at(end);
    let rule = (rule.strip_suffix("-->").or_else(|| rule.strip_suffix("*/"))).unwrap_or(rule);
    if !rule.starts_with('/') || rule.len() < 2 {
        return None;
    }
    let rest = match syntax {
        Syntax::Markup => rest.split("-->").next().unwrap_or(rest),
        Syntax::Code => rest.trim_end().strip_suffix("*/").unwrap_or(rest),
    };
    let next = (rest.trim().strip_prefix('-'))
        .map(str::trim)
        .filter(|next| !next.is_empty())
        .map(str::to_owned);
    Some((rule.to_owned(), next))
}

/// Where the markers of each blob are cached.
const PLACE: &str = "board-rules/markers";

/// The cache key of the markers in `blob`. The version leads it, so a
/// change to what counts as a marker reads every blob again.
fn key(blob: &str) -> Vec<u8> {
    format!("markers-v1:{blob}").into_bytes()
}

/// A file to scan: its display path, the id of the blob it holds, and its
/// comment syntax.
pub(crate) struct Scanned<'a> {
    pub(crate) path: &'a LogicalPath,
    pub(crate) blob: &'a str,
    pub(crate) syntax: Syntax,
}

/// The markers in each of `files`, or Board's code for why it cannot be
/// read. A blob's markers are read from the cache when it holds them, so
/// only the files whose blobs changed are read, all through one
/// `get_each`. A cache that cannot be written only means the blob is read
/// again next time.
pub(crate) fn scan(
    host: &dyn Host,
    files: &[Scanned<'_>],
) -> Result<BTreeMap<LogicalPath, Result<Vec<Marker>, String>>, PluginError> {
    let mut found = BTreeMap::new();
    let mut missing = Vec::new();
    for file in files {
        let kept = (host.cached(PLACE, &key(file.blob)))
            .and_then(|bytes| serde_json::from_slice::<Vec<Marker>>(&bytes).ok());
        match kept {
            Some(markers) => {
                found.insert(file.path.clone(), Ok(markers));
            }
            None => missing.push(file),
        }
    }
    let read = check::read(host, missing.iter().map(|file| file.path).collect())?;
    for file in missing {
        let answer = match &read[file.path] {
            Ok(bytes) => {
                let markers = markers(&String::from_utf8_lossy(bytes), file.syntax);
                let kept = serde_json::to_vec(&markers).expect("markers are strings and numbers");
                // Soft limit: an uncached blob is scanned again next time.
                let _ = host.cache(PLACE, &key(file.blob), &kept);
                Ok(markers)
            }
            Err(code) => Err(code.clone()),
        };
        found.insert(file.path.clone(), answer);
    }
    Ok(found)
}

/// A file of a mounted repository: its display path, its blob, and the
/// repository it lies in, the deepest mount that holds it.
pub(crate) struct Held {
    pub(crate) path: LogicalPath,
    pub(crate) blob: String,
    pub(crate) repository: LogicalPath,
}

/// Each file of each mounted repository that holds `scope` or lies under
/// it, with its blob and its repository, in one query, which also lists
/// every mount so each file is given the deepest one that holds it.
pub(crate) fn held(host: &dyn Host, scope: &LogicalPath) -> Result<Vec<Held>, PluginError> {
    let near = if *scope == LogicalPath::root() {
        "1".to_owned()
    } else {
        let exact = board_ops::literal(scope.as_str());
        let beneath = index::starting("path", &format!("{scope}/"));
        format!("path = {exact} OR {beneath} OR substr({exact}, 1, length(path) + 1) = path || '/'")
    };
    let sql = format!(
        "WITH m(path) AS (SELECT e.logical FROM mounts m JOIN entries e \
         ON e.source = m.source AND e.path = m.path \
         WHERE m.target IS NOT NULL AND e.logical IS NOT NULL), \
         s(path) AS (SELECT path FROM m WHERE {near}) \
         SELECT path, NULL FROM m UNION ALL \
         SELECT f.logical, f.blob FROM s JOIN entries f \
         ON f.logical > s.path || '/' AND f.logical < s.path || '0' \
         WHERE f.kind != 'pointer' AND f.source != 'worktree' AND f.blob IS NOT NULL"
    );
    let mut mounts: Vec<LogicalPath> = Vec::new();
    let mut files: BTreeMap<LogicalPath, String> = BTreeMap::new();
    for row in index::rows(host, &sql)?.rows {
        let [serde_json::Value::String(path), blob] = &row[..] else {
            continue;
        };
        let Ok(path) = path.parse::<LogicalPath>() else {
            continue;
        };
        match blob.as_str() {
            Some(blob) => {
                files.insert(path, blob.to_owned());
            }
            None => mounts.push(path),
        }
    }
    Ok((files.into_iter())
        .filter_map(|(path, blob)| {
            let repository = (mounts.iter())
                .filter(|mount| under(&path, mount))
                .max_by_key(|mount| mount.segments().count())?
                .clone();
            Some(Held {
                path,
                blob,
                repository,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests;
