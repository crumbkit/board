//! Owed markers: comments of the form `owed: <rule path> - <next step>`
//! that a file of a mounted repository carries on or above a shortcut an
//! obligation records. A marker counts only inside a comment, so prose and
//! code that merely quote the words are left alone.

use std::collections::BTreeMap;

use board_model::LogicalPath;
use board_ops::{Host, PluginError};
use serde::{Deserialize, Serialize};

use crate::check;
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

/// The word the adoption line gives in place of a rule path. A repository
/// whose files hold it has adopted markers for good, so removing its last
/// marker while an obligation remains still fails.
const ADOPTED: &str = "adopted";

impl Marker {
    /// Whether this is the adoption line rather than a marker naming a
    /// rule. No rule path is a bare word, so the two never meet.
    pub(crate) fn adopts(&self) -> bool {
        self.rule == ADOPTED
    }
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
    "css", "scss", "sass", "less", "php", "pl", "tf", "nix", "proto", "gradle", "ini", "cfg",
    "conf", "erb",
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

/// Each marker in `text`, in line order. In markup, a fenced code block
/// and inline code are skipped, so a doc that quotes a marker's HTML form
/// gives none.
pub(crate) fn markers(text: &str, syntax: Syntax) -> Vec<Marker> {
    let mut found = Vec::new();
    // Whether an HTML comment opened on an earlier line is still open.
    let mut open = false;
    // Whether a Markdown fenced code block is open.
    let mut fenced = false;
    for (index, line) in text.lines().enumerate() {
        let original = line;
        let blanked;
        let line = match syntax {
            Syntax::Code => line,
            Syntax::Markup if fence(line) => {
                fenced = !fenced;
                continue;
            }
            Syntax::Markup if fenced => continue,
            Syntax::Markup => {
                blanked = without_code(line);
                blanked.as_str()
            }
        };
        for (at, _) in line.match_indices(WORD) {
            let before = &line[..at];
            let counts = match syntax {
                Syntax::Code => {
                    let before = before.trim_end();
                    OPENERS.iter().any(|opener| before.ends_with(opener))
                }
                Syntax::Markup => inside_comment(before, open),
            };
            // The next step is read from the line as written, so inline
            // code in it is kept.
            let rest = &original[at + WORD.len()..];
            if counts && let Some((rule, next)) = parsed(rest, syntax) {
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

// Deliberately short: CommonMark closes a fence only with a run of the
// opener's character at least as long as the opener, but this toggles on
// any line of three backticks or three tildes, whatever opened the block,
// so a `~~~` line inside a ``` block, or a ``` line inside a ```` block,
// flips the state. A quoted marker then counts and fails as an orphan, or
// a real one is skipped and fails as unmarked, so the miss is loud. A
// Markdown parser would replace this if a doc needs nested fences.
/// Whether `line` opens or closes a Markdown fenced code block: three or
/// more backticks or tildes after at most three spaces.
fn fence(line: &str) -> bool {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[indent..];
    indent <= 3 && (rest.starts_with("```") || rest.starts_with("~~~"))
}

// Deliberately short: a code span is a run of backticks closed by the next
// run of the same length on the same line, as CommonMark has it, but a span
// that continues onto the next line is not followed and stays text. A
// Markdown parser would replace this if a doc needs more.
/// `line` with each inline code span, backticks included, replaced by
/// spaces of the same byte length, so offsets into it are offsets into
/// `line`.
fn without_code(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = bytes.to_vec();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'`' {
            at += 1;
            continue;
        }
        let run = bytes[at..].iter().take_while(|byte| **byte == b'`').count();
        let mut close = at + run;
        let end = loop {
            let Some(next) = bytes[close..].iter().position(|byte| *byte == b'`') else {
                break None;
            };
            let start = close + next;
            let length = bytes[start..]
                .iter()
                .take_while(|byte| **byte == b'`')
                .count();
            if length == run {
                break Some(start + length);
            }
            close = start + length;
        };
        match end {
            Some(end) => {
                out[at..end].fill(b' ');
                at = end;
            }
            None => at += run,
        }
    }
    String::from_utf8(out)
        .expect("only whole code spans, which start and end at ASCII, are blanked")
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
/// before a comment's closer. The adoption line gives [`ADOPTED`] in place
/// of the path and has no next step.
fn parsed(rest: &str, syntax: Syntax) -> Option<(String, Option<String>)> {
    let rest = rest.trim_start();
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let (rule, rest) = rest.split_at(end);
    let rule = (rule.strip_suffix("-->").or_else(|| rule.strip_suffix("*/"))).unwrap_or(rule);
    if rule == ADOPTED {
        return Some((ADOPTED.to_owned(), None));
    }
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

/// Where the markers of each blob, and of each commit, are cached.
const PLACE: &str = "board-rules/markers";

/// The cache key of the markers in `blob`. The version leads it, so a
/// change to what counts as a marker reads every blob again. It is v2
/// because Markdown code is skipped and the adoption line is read.
fn key(blob: &str) -> Vec<u8> {
    format!("markers-v2:{blob}").into_bytes()
}

/// The cache key of what a commit's files with comment syntax hold, by
/// their paths there. One entry per commit keeps a warm check of a board
/// that mounts tens of thousands of files from reading a cache file for
/// each of them. The version is v3 because v1 entries could hold files
/// Board could not read and v2 entries lack the adoption line.
///
/// AGENTS.md rule 2 keys derived data by blob or tree hash, never by
/// commit. A commit id is sound here because it fixes its tree, so the
/// entry cannot go stale for the commit it names, and `held` lists no
/// worktree file. `entries.source`, which the scan already reads, gives the
/// commit id; keying by the tree in `sources` instead would only let two
/// commits with one tree share an entry.
fn commit_key(source: &str) -> Vec<u8> {
    format!("markers-commit-v3:{source}").into_bytes()
}

/// What a commit's files hold: the markers of each file that holds one, by
/// path in the commit. A commit with a file Board could not read is never
/// kept, so the next check reads that file again.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Kept {
    markers: BTreeMap<String, Vec<Marker>>,
}

/// A file to scan: its display path, the commit it is read from and its
/// path there, the id of the blob it holds, and its comment syntax.
pub(crate) struct Scanned<'a> {
    pub(crate) path: &'a LogicalPath,
    pub(crate) source: &'a str,
    pub(crate) inner: &'a str,
    pub(crate) blob: &'a str,
    pub(crate) syntax: Syntax,
}

/// The markers in each of `files`, or Board's code for why it cannot be
/// read. A commit's are read from one cache entry when it holds them;
/// otherwise each blob's are, so only the files whose blobs changed are
/// read, all through one `get_each`, and the commit's entry is written
/// when every file of the commit was read. A cache that cannot be written
/// only means the work is done again next time.
pub(crate) fn scan(
    host: &dyn Host,
    files: &[Scanned<'_>],
) -> Result<BTreeMap<LogicalPath, Result<Vec<Marker>, String>>, PluginError> {
    let mut by_source: BTreeMap<&str, Vec<&Scanned<'_>>> = BTreeMap::new();
    for file in files {
        by_source.entry(file.source).or_default().push(file);
    }
    let mut found = BTreeMap::new();
    let mut missing = Vec::new();
    let mut unkept: Vec<(&str, Vec<&Scanned<'_>>)> = Vec::new();
    for (source, files) in by_source {
        let kept = (host.cached(PLACE, &commit_key(source)))
            .and_then(|bytes| serde_json::from_slice::<Kept>(&bytes).ok());
        if let Some(kept) = kept {
            for file in files {
                let markers = kept.markers.get(file.inner).cloned().unwrap_or_default();
                found.insert(file.path.clone(), Ok(markers));
            }
            continue;
        }
        for file in &files {
            let kept = (host.cached(PLACE, &key(file.blob)))
                .and_then(|bytes| serde_json::from_slice::<Vec<Marker>>(&bytes).ok());
            match kept {
                Some(markers) => {
                    found.insert(file.path.clone(), Ok(markers));
                }
                None => missing.push(*file),
            }
        }
        unkept.push((source, files));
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
    'commits: for (source, files) in unkept {
        let mut kept = Kept::default();
        for file in files {
            match &found[file.path] {
                Ok(markers) if markers.is_empty() => {}
                Ok(markers) => {
                    kept.markers.insert(file.inner.to_owned(), markers.clone());
                }
                Err(_) => continue 'commits,
            }
        }
        let bytes = serde_json::to_vec(&kept).expect("markers are strings and numbers");
        // Soft limit: an uncached commit is read blob by blob next time.
        let _ = host.cache(PLACE, &commit_key(source), &bytes);
    }
    Ok(found)
}

/// A file of a mounted repository: its display path, the commit it is
/// read from and its path there, its blob, and the repository it lies in,
/// the deepest mount that holds it.
pub(crate) struct Held {
    pub(crate) path: LogicalPath,
    pub(crate) source: String,
    pub(crate) inner: String,
    pub(crate) blob: String,
    pub(crate) repository: LogicalPath,
}

/// The files of the mounted repositories that hold a path or lie under
/// it, and every mount of the board, the deepest first.
pub(crate) struct Mounted {
    pub(crate) files: Vec<Held>,
    pub(crate) mounts: Vec<LogicalPath>,
}

impl Mounted {
    /// The mounts that hold `path`, the deepest first.
    pub(crate) fn enclosing<'a>(
        &'a self,
        path: &'a LogicalPath,
    ) -> impl Iterator<Item = &'a LogicalPath> {
        (self.mounts.iter()).filter(move |mount| {
            (path.as_str().strip_prefix(mount.as_str())).is_some_and(|rest| rest.starts_with('/'))
        })
    }
}

/// Each file, with or without comment syntax, of each mounted repository
/// that holds `scope` or lies under it, with its blob and its repository,
/// in one query, which also lists every mount so each file is given the
/// deepest one that holds it.
pub(crate) fn held(host: &dyn Host, scope: &LogicalPath) -> Result<Mounted, PluginError> {
    let mounts = "WITH m(path) AS MATERIALIZED (SELECT e.logical FROM mounts m JOIN entries e \
                  ON e.source = m.source AND e.path = m.path \
                  WHERE m.target IS NOT NULL AND e.logical IS NOT NULL)";
    let wanted = "f.kind != 'pointer' AND f.source != 'worktree' AND f.blob IS NOT NULL \
                  AND f.logical IS NOT NULL";
    // Under `/` every mounted file is read, so no join on the mounts is
    // needed, and a nested mount's files are listed once.
    let sql = if *scope == LogicalPath::root() {
        format!(
            "{mounts} SELECT path, NULL, NULL, NULL FROM m UNION ALL \
             SELECT f.logical, f.blob, f.source, f.path FROM entries f WHERE {wanted}"
        )
    } else {
        let exact = board_ops::literal(scope.as_str());
        let beneath = index::starting("path", &format!("{scope}/"));
        format!(
            "{mounts}, s(path) AS MATERIALIZED (SELECT path FROM m WHERE path = {exact} \
             OR {beneath} OR substr({exact}, 1, length(path) + 1) = path || '/') \
             SELECT path, NULL, NULL, NULL FROM m UNION ALL \
             SELECT f.logical, f.blob, f.source, f.path FROM s JOIN entries f \
             ON f.logical > s.path || '/' AND f.logical < s.path || '0' WHERE {wanted}"
        )
    };
    let mut mounts: Vec<LogicalPath> = Vec::new();
    let mut files: BTreeMap<LogicalPath, (String, String, String)> = BTreeMap::new();
    for row in index::rows(host, &sql)?.rows {
        let [serde_json::Value::String(path), blob, source, inner] = &row[..] else {
            continue;
        };
        let Ok(path) = path.parse::<LogicalPath>() else {
            continue;
        };
        match (blob.as_str(), source.as_str(), inner.as_str()) {
            (Some(blob), Some(source), Some(inner)) => {
                let read = (blob.to_owned(), source.to_owned(), inner.to_owned());
                files.insert(path, read);
            }
            _ => mounts.push(path),
        }
    }
    // The deepest mount first, each with a trailing slash, so the first
    // that starts a file's path is the repository it lies in.
    mounts.sort_by_key(|mount| std::cmp::Reverse(mount.as_str().len()));
    let prefixes: Vec<(String, &LogicalPath)> = (mounts.iter())
        .map(|mount| (format!("{mount}/"), mount))
        .collect();
    let files = (files.into_iter())
        .filter_map(|(path, (blob, source, inner))| {
            let (_, repository) =
                (prefixes.iter()).find(|(prefix, _)| path.as_str().starts_with(prefix.as_str()))?;
            let repository = (*repository).clone();
            Some(Held {
                path,
                source,
                inner,
                blob,
                repository,
            })
        })
        .collect();
    Ok(Mounted { files, mounts })
}

#[cfg(test)]
mod tests;
