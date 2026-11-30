//! The docs of a tree rule and the relative links between them: each doc's
//! level, the links pulldown-cmark finds in it, which so never come from a
//! fenced code block, and the docs no chain of links from DOCS.md reaches.
//!
//! A link is relative when it names no scheme, such as `https:`, and does
//! not start with `/` or `#`. Its target drops any `#anchor` or `?query`,
//! decodes `%20` to a space and no other escape, and is resolved from the
//! doc's folder; one that climbs above the repository's root is broken. A
//! target that names a folder reaches the folder's README.md. Anchors are
//! not checked, and a link inside raw HTML is not read.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use board_model::LogicalPath;
use board_ops::{Host, PluginError, literal};
use pulldown_cmark::{Event, Options, Parser, Tag};

use super::{BrokenLink, level, repository_of, under, within};
use crate::glob;
use crate::index;
use crate::records::Tree;

/// A doc of a tree: its display path, its repository, its level, its bytes
/// and the relative links it holds.
pub(crate) struct Doc<'a> {
    pub(crate) path: LogicalPath,
    pub(crate) repository: LogicalPath,
    pub(crate) relative: String,
    pub(crate) level: usize,
    pub(crate) text: &'a [u8],
    links: Vec<Link>,
}

/// A relative link: its line, its target as the doc writes it, and where
/// it leads, none when it climbs above the repository's root.
struct Link {
    line: usize,
    written: String,
    leads: Option<LogicalPath>,
}

/// The docs among `texts` that `tree` counts: each Markdown file but those
/// its `exclude` matches from its repository's root, with its links read
/// when `tree` lists them and it is UTF-8. Any other file, such as an image,
/// is no doc, though a link may still reach it.
pub(crate) fn docs<'a>(
    texts: &[(&LogicalPath, &'a [u8])],
    tree: &Tree,
    mounts: &[LogicalPath],
) -> Vec<Doc<'a>> {
    let excluded = |relative: &str| {
        (tree.exclude.iter().flatten()).any(|pattern| glob::glob(pattern, relative))
    };
    (texts.iter())
        .filter_map(|(path, text)| {
            let repository = repository_of(path, mounts);
            let relative = within(path, &repository);
            if !is_markdown(&relative) || excluded(&relative) {
                return None;
            }
            let links = match (tree.links, std::str::from_utf8(text)) {
                (Some(true), Ok(text)) => links_in(text, &repository, &relative),
                _ => Vec::new(),
            };
            Some(Doc {
                path: (*path).clone(),
                level: level(&relative),
                repository,
                relative,
                text,
                links,
            })
        })
        .collect()
}

/// Whether `relative` names a Markdown file: its extension is `md` in any
/// case.
fn is_markdown(relative: &str) -> bool {
    std::path::Path::new(relative)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
}

/// The relative links in `text`, a doc at `relative` in `repository`.
fn links_in(text: &str, repository: &LogicalPath, relative: &str) -> Vec<Link> {
    let mut found = Vec::new();
    for (event, range) in Parser::new_ext(text, Options::empty()).into_offset_iter() {
        let Event::Start(
            Tag::Link {
                dest_url: target, ..
            }
            | Tag::Image {
                dest_url: target, ..
            },
        ) = event
        else {
            continue;
        };
        if !is_relative(&target) {
            continue;
        }
        let line = text[..range.start].matches('\n').count() + 1;
        found.push(Link {
            line,
            leads: resolve(&target, repository, relative),
            written: target.into_string(),
        });
    }
    found
}

/// Whether `target` is a relative link: no scheme, and no leading `/` or
/// `#`.
fn is_relative(target: &str) -> bool {
    if target.is_empty() || target.starts_with(['/', '#']) {
        return false;
    }
    let scheme = target.split_once(':').is_some_and(|(before, _)| {
        before.starts_with(|c: char| c.is_ascii_alphabetic())
            && (before.chars()).all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
    });
    !scheme
}

/// Where `target`, written in the doc at `relative`, leads: a display path
/// in `repository`, or none when it climbs above its root or names no path.
fn resolve(target: &str, repository: &LogicalPath, relative: &str) -> Option<LogicalPath> {
    let target = target.split(['#', '?']).next().unwrap_or_default();
    let target = target.replace("%20", " ");
    let mut segments: Vec<&str> = relative.split('/').collect();
    segments.pop();
    for segment in target.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop()?;
            }
            name => segments.push(name),
        }
    }
    let base = repository.as_str().trim_end_matches('/');
    format!("{base}/{}", segments.join("/")).parse().ok()
}

/// Each place a link of `docs` leads that is not itself one of `docs`,
/// which [`present`] looks for.
pub(crate) fn outside(docs: &[Doc]) -> BTreeSet<LogicalPath> {
    let held: BTreeSet<&LogicalPath> = docs.iter().map(|doc| &doc.path).collect();
    (docs.iter())
        .flat_map(|doc| &doc.links)
        .filter_map(|link| link.leads.clone())
        .filter(|path| !held.contains(path))
        .collect()
}

/// Which of `wanted` the board holds, as a file or as a folder with a file
/// beneath it, through one query.
pub(crate) fn present(
    host: &dyn Host,
    wanted: &BTreeSet<LogicalPath>,
) -> Result<BTreeSet<LogicalPath>, PluginError> {
    if wanted.is_empty() {
        return Ok(BTreeSet::new());
    }
    let list: Vec<&str> = wanted.iter().map(LogicalPath::as_str).collect();
    let list = literal(&serde_json::to_string(&list).expect("a list of strings serializes"));
    // A folder's files sort between `<folder>/` and `<folder>0`, since `0`
    // follows `/`, so the index on `logical` answers both.
    let sql = format!(
        "SELECT t.value FROM json_each({list}) t WHERE EXISTS (SELECT 1 FROM entries e \
         WHERE e.logical = t.value OR (e.logical >= t.value || '/' AND e.logical < t.value || '0'))"
    );
    let found: Vec<String> = index::first_strings(host, &sql)?;
    Ok(found.iter().filter_map(|path| path.parse().ok()).collect())
}

/// The docs, by display path, that no chain of links from their
/// repository's DOCS.md reaches, for each repository whose root lies under
/// `scope`, and each link whose target is neither a doc nor `present`.
pub(crate) fn walk(
    docs: &[Doc],
    present: &BTreeSet<LogicalPath>,
    scope: &LogicalPath,
) -> (Vec<String>, Vec<BrokenLink>) {
    let at: BTreeMap<&LogicalPath, usize> = (docs.iter().enumerate())
        .map(|(index, doc)| (&doc.path, index))
        .collect();
    let readme = |path: &LogicalPath| -> Option<usize> {
        let inside: LogicalPath = format!("{}/README.md", path.as_str()).parse().ok()?;
        at.get(&inside).copied()
    };
    let leads_to = |path: &LogicalPath| at.get(path).copied().or_else(|| readme(path));
    let mut broken = Vec::new();
    for doc in docs {
        for link in &doc.links {
            let found = (link.leads.as_ref())
                .is_some_and(|path| leads_to(path).is_some() || present.contains(path));
            if !found {
                broken.push(BrokenLink {
                    file: doc.path.to_string(),
                    line: link.line,
                    target: link.written.clone(),
                });
            }
        }
    }
    let mut reached = vec![false; docs.len()];
    let mut queue: VecDeque<usize> = (docs.iter().enumerate())
        .filter(|(_, doc)| doc.relative == "DOCS.md")
        .map(|(index, _)| index)
        .collect();
    while let Some(index) = queue.pop_front() {
        if std::mem::replace(&mut reached[index], true) {
            continue;
        }
        let next =
            (docs[index].links.iter()).filter_map(|link| link.leads.as_ref().and_then(leads_to));
        queue.extend(next);
    }
    let unreached = (docs.iter().zip(&reached))
        .filter(|(doc, reached)| !**reached && under(&doc.repository, scope))
        .map(|(doc, _)| doc.path.to_string())
        .collect();
    broken.sort_by(|one, other| (&one.file, one.line).cmp(&(&other.file, other.line)));
    (unreached, broken)
}
