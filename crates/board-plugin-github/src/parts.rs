//! The parts a push sends, which the boundary checks: the branch, each
//! commit's message, names, emails, headers, diff and binary paths, and
//! each annotated tag a ref peels through. README.md names every part.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

use board_ops::{Host, PluginError};
use regex::Regex;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};

use crate::git::{error, git, git_adding, lossy, outgoing};

/// The short SHA that names a commit's or tag's parts, at a fixed length so
/// part names never change.
pub(crate) const SHORT: usize = 12;
/// The flags of `git show` that give a commit's patch against its first
/// parent with every file's bytes, a rename as a deletion and an addition
/// so each is judged alone: no colour, external diff or textconv.
const DIFF: [&str; 6] = [
    "--no-renames",
    "--format=",
    "--diff-merges=first-parent",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
];
/// The options before `show`: file names unquoted, and no
/// `GIT_LITERAL_PATHSPECS` in the environment, which would turn the
/// exclusions of left-out files into literal paths that match nothing.
const UNQUOTED: [&str; 4] = [
    "-c",
    "core.quotePath=false",
    "--no-literal-pathspecs",
    "show",
];
/// A tag object's tagger line: name, email, then the time and zone.
static TAGGER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^tagger (.*) <([^>]*)> \d+ [+-]\d{4}$").expect("the pattern is a constant")
});

/// Named texts, sorted by name, as the boundary takes them.
pub(crate) type Parts = BTreeMap<String, String>;

/// A binary font or image left out of its commit's diff. No rule scans a
/// skipped file's bytes, so text inside it is not checked; every other
/// binary file, such as a database or an archive, is scanned.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Skipped {
    /// The commit's full SHA.
    pub(crate) commit: String,
    pub(crate) path: String,
}

/// The commits a push of `head` sends past `have`, and the parts that name
/// `branch` and each commit. `github.push` and the pre-push hook both build
/// their parts here, so a push the action makes gives the hook the same
/// content to check.
pub(crate) fn push_parts(
    host: &dyn Host,
    at: &Path,
    branch: &str,
    head: &str,
    have: &[String],
) -> Result<(Vec<String>, Parts, Vec<Skipped>), PluginError> {
    let commits = outgoing(host, at, head, have)?;
    let (mut parts, left_out) = commit_parts(host, at, &commits)?;
    parts.insert("push.branch".to_owned(), branch.to_owned());
    Ok((commits, parts, left_out))
}

/// The parts of a push of object `sha` to the ref `name` past `have`: the
/// tags it peels through, then the commits. An annotated tag's message,
/// tagger name, tagger email and other headers, its own name among them,
/// are parts named `tag.<short sha>.<field>`, for each tag down to the
/// commit. A ref whose object is a tree or a blob is
/// `github::push::not_commit`.
pub(crate) fn ref_parts(
    host: &dyn Host,
    at: &Path,
    name: &str,
    sha: &str,
    have: &[String],
) -> Result<(Parts, Vec<Skipped>), PluginError> {
    let mut parts = Parts::new();
    let mut sha = sha.to_owned();
    let mut kind = git(host, at, &["cat-file", "-t", &sha], "")?
        .trim()
        .to_owned();
    while kind == "tag" {
        let text = git(host, at, &["cat-file", "tag", &sha], "")?;
        let (head, message) = text.split_once("\n\n").unwrap_or((&text, ""));
        let tagger = head.lines().find_map(|line| TAGGER.captures(line));
        let field = |index| tagger.as_ref().map_or("", |found| &found[index]).to_owned();
        let prefix = format!("tag.{}.", &sha[..SHORT.min(sha.len())]);
        parts.insert(format!("{prefix}message"), strip_newline(message));
        parts.insert(format!("{prefix}tagger_name"), field(1));
        parts.insert(format!("{prefix}tagger_email"), field(2));
        parts.insert(
            format!("{prefix}headers"),
            headers(&text, &["object", "type", "tagger"]),
        );
        let object = head.lines().find_map(|line| line.strip_prefix("object "));
        object.unwrap_or_default().trim().clone_into(&mut sha);
        git(host, at, &["cat-file", "-t", &sha], "")?
            .trim()
            .clone_into(&mut kind);
    }
    if kind != "commit" {
        return Err(error(
            "github::push::not_commit",
            format!(
                "{name} names a {kind}, which the boundary cannot check as commits; push a \
                 branch or a tag of a commit"
            ),
            json!({"ref": name, "object": sha}),
        ));
    }
    let branch = name.strip_prefix("refs/heads/").unwrap_or(name);
    let (_, commits, left_out) = push_parts(host, at, branch, &sha, have)?;
    parts.extend(commits);
    Ok((parts, left_out))
}

/// Each commit's message, names, emails, headers, diff, binary paths and
/// skipped paths, as parts named `commit.<short sha>.<field>`. The diff is
/// git's text of every file but the binary fonts and images, with no
/// textconv or external diff and with file names unquoted, so a text file's
/// lines are the bytes sent. The `skipped` part names the files left out. A
/// text file's bytes that are not UTF-8 are `github::git::not_utf8`. A diff
/// larger than Board reads from git is `github::push::too_large`. A commit
/// that changes a file Git LFS stores is `github::push::lfs`.
pub(crate) fn commit_parts(
    host: &dyn Host,
    at: &Path,
    shas: &[String],
) -> Result<(Parts, Vec<Skipped>), PluginError> {
    let mut parts = Parts::new();
    let mut left = Vec::new();
    for sha in shas {
        let numstat: Vec<&str> = (UNQUOTED.iter().chain(&DIFF).copied())
            .chain(["--numstat", "-z", sha])
            .collect();
        let changed = changed(&git(host, at, &numstat, "")?);
        refuse_lfs(host, at, sha, &changed)?;
        let format = "--format=%an%x00%ae%x00%cn%x00%ce%x00%B";
        let shown = git(host, at, &["show", "-s", format, sha], "")?;
        let mut fields = shown.splitn(5, '\0');
        let prefix = format!("commit.{}.", &sha[..SHORT.min(sha.len())]);
        for name in [
            "author_name",
            "author_email",
            "committer_name",
            "committer_email",
        ] {
            let value = fields.next().unwrap_or_default().to_owned();
            parts.insert(format!("{prefix}{name}"), value);
        }
        let message = strip_newline(fields.next().unwrap_or_default());
        parts.insert(format!("{prefix}message"), message);
        let object = git(host, at, &["cat-file", "commit", sha], "")?;
        let skipped = ["tree", "parent", "author", "committer"];
        parts.insert(format!("{prefix}headers"), headers(&object, &skipped));
        let left_out: Vec<&str> = (changed.iter())
            .filter(|(path, binary)| *binary && is_font_or_image(path))
            .map(|(path, _)| path.as_str())
            .collect();
        parts.insert(format!("{prefix}diff"), diff(host, at, sha, &left_out)?);
        let lines = |paths: Vec<&str>| -> String {
            paths.into_iter().flat_map(|path| [path, "\n"]).collect()
        };
        let binary = (changed.iter())
            .filter(|(_, b)| *b)
            .map(|(p, _)| p.as_str());
        parts.insert(format!("{prefix}binary"), lines(binary.collect()));
        left.extend(left_out.iter().map(|path| Skipped {
            commit: sha.clone(),
            path: (*path).to_owned(),
        }));
        parts.insert(format!("{prefix}skipped"), lines(left_out));
    }
    Ok((parts, left))
}

/// The extensions of the binary files left out of a diff: fonts and images,
/// whose compressed bytes match text rules by chance and rarely hold text.
const FONTS_AND_IMAGES: [&str; 9] = [
    "woff2", "woff", "ttf", "otf", "png", "jpg", "gif", "ico", "webp",
];

/// Whether `path`'s extension, compared without regard to ASCII case, is a
/// font's or an image's. Only a file git counts as binary is left out for
/// it. Git's numstat decides that and honours gitattributes, so a text file
/// named like an image is scanned unless an attribute such as `*.png binary`
/// marks it binary.
fn is_font_or_image(path: &str) -> bool {
    (Path::new(path).extension()).is_some_and(|extension| {
        (FONTS_AND_IMAGES.iter()).any(|known| extension.eq_ignore_ascii_case(known))
    })
}

/// The commit's patch, with the bytes of every file but those in
/// `left_out`, or `github::git::not_utf8` when a file git counts as text
/// holds bytes that are not UTF-8, which could not be checked as sent. A
/// binary file other than a font or an image is read whole, each byte that
/// is not UTF-8 replaced, and checked as sent; a font or an image is left
/// out unread, and is in the commit's `binary` and `skipped` parts. A patch
/// longer than the stdout Board reads from git, 16 MiB, is
/// `github::push::too_large`, since the part after the limit is unchecked.
fn diff(host: &dyn Host, at: &Path, sha: &str, left_out: &[&str]) -> Result<String, PluginError> {
    let excluded: Vec<String> = (left_out.iter())
        .map(|path| format!(":(exclude,literal){path}"))
        .collect();
    let arguments = |text: &'static [&'static str]| -> Vec<&str> {
        let mut arguments: Vec<&str> = (UNQUOTED.iter().chain(&DIFF).chain(text).copied())
            .chain([sha])
            .collect();
        if !excluded.is_empty() {
            arguments.push("--");
            arguments.extend(excluded.iter().map(String::as_str));
        }
        arguments
    };
    let short = &sha[..SHORT.min(sha.len())];
    let read = |text| lossy(host, at, &arguments(text), "").map_err(|e| too_large(e, sha, short));
    let (diff, utf8) = read(&["--text"])?;
    if utf8 {
        return Ok(diff);
    }
    // Without `--text`, git shows a binary file as one line, so what is
    // left is the text files.
    let (_, text) = read(&[])?;
    if text {
        return Ok(diff);
    }
    Err(error(
        "github::git::not_utf8",
        format!(
            "commit {short} changes a file git counts as text whose bytes are not UTF-8, so the \
             boundary cannot check the bytes it would send, and nothing was pushed; save the \
             file as UTF-8 and commit again, or mark it binary in .gitattributes"
        ),
        json!({"commit": sha}),
    ))
}

/// `github::push::too_large` in place of `failed` when git printed more of
/// commit `sha`'s diff than Board reads from a process; any other failure
/// as it is. The boundary refuses what it cannot read whole.
fn too_large(failed: PluginError, sha: &str, short: &str) -> PluginError {
    let Some(limit) = failed.fields.get("limit").and_then(Value::as_u64) else {
        return failed;
    };
    let mib = limit / (1024 * 1024);
    error(
        "github::push::too_large",
        format!(
            "commit {short}'s diff is larger than {mib} MiB, the most of it the boundary reads, \
             so the boundary cannot check it and nothing was pushed; split the commit so each \
             diff is under {mib} MiB, counting an edited binary file twice since its diff holds \
             the old and new bytes, or keep the large file out of the repository"
        ),
        json!({"commit": sha, "limit": limit}),
    )
}

/// `text` without one trailing newline.
fn strip_newline(text: &str) -> String {
    text.strip_suffix('\n').unwrap_or(text).to_owned()
}

/// Each path `--numstat -z` names, and whether it counts as binary (`-` for
/// lines added and removed). A rename gives its target.
pub(crate) fn changed(numstat: &str) -> Vec<(String, bool)> {
    let mut paths = Vec::new();
    let mut fields = numstat.split('\0');
    while let Some(field) = fields.next() {
        let field = field.trim_start_matches('\n');
        let (added, rest) = field.split_once('\t').unwrap_or((field, ""));
        let (removed, path) = rest.split_once('\t').unwrap_or((rest, ""));
        let path = if path.is_empty() && !removed.is_empty() {
            fields.next();
            fields.next().unwrap_or_default()
        } else {
            path
        };
        if !path.is_empty() {
            paths.push((path.to_owned(), (added, removed) == ("-", "-")));
        }
    }
    paths
}

/// An object's header lines other than those `skipped` names, with their
/// continuations.
pub(crate) fn headers(text: &str, skipped: &[&str]) -> String {
    let head = text.split_once("\n\n").map_or(text, |(head, _)| head);
    let mut kept = String::new();
    let mut keep = false;
    // Split at line feeds alone, so a carriage return before one is kept,
    // as git sends it.
    for line in head.split_inclusive('\n') {
        let line = line.strip_suffix('\n').unwrap_or(line);
        if !line.starts_with(' ') {
            let name = line.split(' ').next().unwrap_or_default();
            keep = !skipped.contains(&name);
        }
        if keep {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    kept
}

/// `github::push::lfs` when any of the commit's paths is stored by Git LFS,
/// whose hook uploads bytes the boundary cannot check.
fn refuse_lfs(
    host: &dyn Host,
    at: &Path,
    sha: &str,
    changed: &[(String, bool)],
) -> Result<(), PluginError> {
    if changed.is_empty() {
        return Ok(());
    }
    let stdin: String = (changed.iter())
        .flat_map(|(path, _)| [path.as_str(), "\0"])
        .collect();
    // `check-attr --source` needs git 2.40, so the commit's tree is read
    // into an index of the call's own, and `--cached` reads .gitattributes
    // from it alone. The checkout's index, working tree and HEAD are left
    // as they were, and the directory is removed on return.
    let unmade = |why: String| {
        error(
            "github::git::failed",
            format!(
                "Board could not make the temporary index `git check-attr` reads: {why}; check \
                 the system's temporary directory"
            ),
            json!({"command": "git check-attr"}),
        )
    };
    let scratch = tempfile::tempdir().map_err(|cause| unmade(cause.to_string()))?;
    let index = scratch.path().join("index");
    let index =
        (index.to_str()).ok_or_else(|| unmade(format!("{} is not UTF-8", index.display())))?;
    let added = [("GIT_INDEX_FILE", index)];
    git_adding(host, at, &["read-tree", sha], "", &added)?;
    let arguments = ["check-attr", "-z", "--cached", "--stdin", "filter"];
    let answer = git_adding(host, at, &arguments, &stdin, &added)?;
    let fields: Vec<&str> = answer.split('\0').collect();
    let stored: Vec<&str> = (fields.chunks(3))
        .filter(|triple| triple.len() == 3 && triple[2] == "lfs")
        .map(|triple| triple[0])
        .collect();
    if stored.is_empty() {
        return Ok(());
    }
    Err(error(
        "github::push::lfs",
        format!(
            "commit {} changes {}, which Git LFS stores; its hook uploads those files' bytes \
             where the boundary cannot check them, so nothing was pushed; stop tracking them \
             with `git lfs untrack` and commit them as plain files, or ask the owner how to \
             send them",
            &sha[..SHORT.min(sha.len())],
            stored.join(", ")
        ),
        json!({"commit": sha, "paths": stored}),
    ))
}

#[cfg(test)]
mod tests;
