//! A plan kept in a file of the change's repository. Its plan record names
//! the file by logical path and the git blob it held when the plan was
//! written; the record's own text is a two-line note naming both.
//!
//! The gates and `changes pr` read such a plan only at a head that holds
//! that blob at that path, so an edit to the file after the plan was sent
//! is never read as the plan. The owner-approval carry reads each revision
//! from the blob its record names, so an edit to the Outcome in the file
//! lapses an approval as it does for a board plan.

use board_ops::{Host, PluginError};
use board_plugin::shape::{ObjectId, PathKey};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::diff::{DIFF_DEADLINE, Mounted, exited, git, mounted};
use crate::flow::When;
use crate::gates::{Observed, Revision};
use crate::plan::outside_mount;
use crate::records::ChangeRecord;
use crate::refusal;

/// The plan names no head commit, so its file cannot be read.
pub(crate) const NO_HEAD: &str = "changes::plan::no_head";
/// The head holds no file at the plan's path, or git cannot read it.
pub(crate) const FILE_MISSING: &str = "changes::plan::file_missing";
/// The head holds another blob at the plan's path than its record names.
pub(crate) const FILE_DIFFERS: &str = "changes::plan::file_differs";
/// `changes plan-amend` was asked to amend a plan kept in a file.
pub(crate) const IN_FILE: &str = "changes::plan::in_file";

/// The repository file a plan is kept in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlanFile {
    /// The plan file, by logical path under the change's mount.
    #[schemars(with = "PathKey")]
    pub(crate) path: String,
    /// The git blob id of the file when the plan was written.
    #[schemars(with = "ObjectId")]
    pub(crate) blob: String,
}

/// Why a plan file's text was not read: one of this module's codes and a
/// detail that names the next step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unread {
    pub(crate) code: &'static str,
    pub(crate) detail: String,
}

/// The file at `path` at `head` in the repository `at` shows, as a plan
/// record names it, with its text; `change` is the change's path.
pub(crate) fn at_head(
    host: &dyn Host,
    at: &Mounted,
    change: &str,
    head: Option<&str>,
    path: &str,
) -> Result<(PlanFile, String), Unread> {
    let head = head.ok_or_else(|| no_head(change, path))?;
    let blob = blob_at(host, at, head, path)?;
    let text = blob_text(host, at, &blob).ok_or_else(|| Unread {
        code: FILE_MISSING,
        detail: format!(
            "git cannot read the blob {blob} of {path} at {head}; fetch {head} into the mounted \
             repository, then send the plan again"
        ),
    })?;
    let file = PlanFile {
        path: path.to_owned(),
        blob,
    };
    Ok((file, text))
}

/// The text of the plan `file` names, when `head` holds its blob at its
/// path.
pub(crate) fn checked(
    host: &dyn Host,
    at: &Mounted,
    change: &str,
    head: Option<&str>,
    file: &PlanFile,
) -> Result<String, Unread> {
    let head = head.ok_or_else(|| no_head(change, &file.path))?;
    let found = blob_at(host, at, head, &file.path)?;
    if found != file.blob {
        return Err(Unread {
            code: FILE_DIFFERS,
            detail: format!(
                "the plan record names blob {} of {}, but the change's head {head} holds blob \
                 {found} there, so the file changed after the plan was sent; send the plan again \
                 with `board changes plan` and \"file\": \"{}\", which writes a new revision",
                file.blob, file.path, file.path
            ),
        });
    }
    blob_text(host, at, &file.blob).ok_or_else(|| Unread {
        code: FILE_MISSING,
        detail: format!(
            "git cannot read the blob {} of {} at {head}; fetch {head} into the mounted \
             repository",
            file.blob, file.path
        ),
    })
}

/// The text of the blob `blob` in the repository `at` shows, or none when
/// git reads no blob by that id.
pub(crate) fn blob_text(host: &dyn Host, at: &Mounted, blob: &str) -> Option<String> {
    // Only an object id reaches git, so the argument cannot be an option.
    if !object_id(blob) {
        return None;
    }
    let read = git(
        host,
        &at.repository,
        &["cat-file", "blob", blob],
        DIFF_DEADLINE,
    )
    .ok()?;
    Some(read)
}

/// The two-line note a file plan's record holds as its text.
pub(crate) fn note(file: &PlanFile) -> String {
    format!(
        "This change's plan is kept in the repository file {}.\nIt was sent from git blob {}; \
         read that exact text with `git cat-file -p {}` in the mounted repository.\n",
        file.path, file.blob, file.blob
    )
}

/// What a missing plan section asks of a plan kept in `file`: edit the
/// file and send the plan again, since `changes plan-amend` refuses it.
pub(crate) fn remedy(change: &str, file: &str) -> String {
    format!(
        "The plan is kept in {file}: fill the sections the detail names in that file, commit it, \
         record the commit with `board changes attach --path {change} --head <commit>`, and send \
         the plan again with `board changes plan` and \"file\": \"{file}\""
    )
}

/// Why the plan sections `when` reads cannot be read: the reason the plan
/// kept in a file was not read, when `when` reads a section. A check that
/// reads a section of an unread plan is missing with this reason, so it
/// never drops out of the gate as not required.
pub(crate) fn unread_sections<'a>(observed: &'a Observed, when: &When) -> Option<&'a Unread> {
    let reads = when.section.as_ref().is_some_and(|each| !each.is_empty())
        || when
            .section_not
            .as_ref()
            .is_some_and(|each| !each.is_empty());
    (reads && observed.plan.is_none())
        .then_some(observed.plan_unread.as_ref())
        .flatten()
}

/// The text of the blob the plan `record` names in its `file`, read in the
/// repository `mount` names; none when it names no file, the mount names
/// no repository, or git cannot read the blob.
pub(crate) fn record_text(
    host: &dyn Host,
    mount: &str,
    record: &Value,
) -> Result<Option<String>, PluginError> {
    let Some(blob) = (record.get("file"))
        .and_then(|file| file.get("blob"))
        .and_then(Value::as_str)
    else {
        return Ok(None);
    };
    Ok(match mounted(host, mount)? {
        Ok(at) => blob_text(host, &at, blob),
        Err(_) => None,
    })
}

/// The file at `path` that `changes plan` was sent for the change at
/// `change_path`, read at the change's head, with its text; refused with
/// the reader's code, or `changes::plan::outside_mount` for a path
/// outside the change's mount.
pub(crate) fn sent(
    host: &dyn Host,
    change_path: &str,
    change: &ChangeRecord,
    path: &str,
) -> Result<(PlanFile, String), PluginError> {
    outside_mount(change_path, &change.mount, &[path.to_owned()])?;
    let head = change.head.as_deref();
    if head.is_none() {
        return Err(no_head(change_path, path).refusal(change_path));
    }
    let at = match mounted(host, &change.mount)? {
        Ok(at) => at,
        Err(why) => return Err(unmounted(why).refusal(change_path)),
    };
    at_head(host, &at, change_path, head, path).map_err(|unread| unread.refusal(change_path))
}

/// The text of the plan `file` names for `change`, as the gates and
/// `changes pr` read it: at the change's head, from the repository its
/// mount names, or why not.
pub(crate) fn read(
    host: &dyn Host,
    change_path: &str,
    change: &ChangeRecord,
    file: &PlanFile,
) -> Result<Result<String, Unread>, PluginError> {
    let at = match mounted(host, &change.mount)? {
        Ok(at) => at,
        Err(why) => return Ok(Err(unmounted(why))),
    };
    Ok(checked(
        host,
        &at,
        change_path,
        change.head.as_deref(),
        file,
    ))
}

/// Sets the file text of the revisions of the change's plan that name a
/// file, read in the repository `mount` names; each stays none when the
/// mount names no repository.
pub(crate) fn fill_mounted(
    host: &dyn Host,
    mount: &str,
    revisions: &mut [Revision],
) -> Result<(), PluginError> {
    if !revisions
        .iter()
        .any(|each| each.record.contains_key("file"))
    {
        return Ok(());
    }
    if let Ok(at) = mounted(host, mount)? {
        fill(host, &at, revisions);
    }
    Ok(())
}

/// The refusal for `changes plan` input that gives both `text` and `file`,
/// or neither, which its schema refuses first.
pub(crate) fn neither(change_path: &str) -> PluginError {
    refusal(
        "changes::call::bad_input",
        format!(
            "the plan for {change_path} gives both `text` and `file`, or neither; give the plan's \
             text, or the repository file it is kept in"
        ),
        [("path", json!(change_path))],
    )
}

impl Unread {
    /// This reason as a refusal for the change at `change_path`.
    pub(crate) fn refusal(&self, change_path: &str) -> PluginError {
        refusal(
            self.code,
            self.detail.clone(),
            [("path", json!(change_path))],
        )
    }
}

/// `changes::plan::file_missing` for a mount that names no repository,
/// with the diff module's reason.
fn unmounted(why: String) -> Unread {
    Unread {
        code: FILE_MISSING,
        detail: why,
    }
}

/// Sets the file text of each of `revisions` whose record names a file:
/// the text of the blob it names in the repository `at` shows, or none.
pub(crate) fn fill(host: &dyn Host, at: &Mounted, revisions: &mut [Revision]) {
    for revision in revisions {
        let blob = (revision.record.get("file"))
            .and_then(|file| file.get("blob"))
            .and_then(Value::as_str);
        revision.file_text = blob.and_then(|blob| blob_text(host, at, blob));
    }
}

/// Refuses `changes plan-amend` on the change at `change` when its plan is
/// kept in `file`.
pub(crate) fn not_amendable(change: &str, file: Option<&PlanFile>) -> Result<(), PluginError> {
    let Some(file) = file else {
        return Ok(());
    };
    Err(refusal(
        IN_FILE,
        format!(
            "the plan of {change} is kept in {}, so `changes plan-amend` cannot add to it; edit \
             the file, commit it, record the commit with `board changes attach --path {change} \
             --head <commit>`, and send the plan again with `board changes plan` and \"file\": \
             \"{}\"",
            file.path, file.path
        ),
        [("path", json!(change)), ("file", json!(file.path))],
    ))
}

/// `changes::plan::no_head` for the file at `path` of the change at
/// `change`.
fn no_head(change: &str, path: &str) -> Unread {
    Unread {
        code: NO_HEAD,
        detail: format!(
            "the change at {change} records no head commit, so Board cannot read its plan file \
             {path}; commit the file and record the commit with `board changes attach --path \
             {change} --head <commit>`"
        ),
    }
}

/// The id of the blob `head` holds at the logical `path`, or why there is
/// none: the path is outside the directory the mount shows, `head` is not
/// in the repository, or it holds no file there.
fn blob_at(host: &dyn Host, at: &Mounted, head: &str, path: &str) -> Result<String, Unread> {
    let missing = |why: String| Unread {
        code: FILE_MISSING,
        detail: why,
    };
    let Some(inside) = in_repository(at, path) else {
        return Err(missing(format!(
            "{path} is not a plain file path under {}, so it names no file of the change's \
             repository; name the plan file by its logical path, such as {}/docs/plans/<name>.md",
            at.mount, at.mount
        )));
    };
    let repository = at.repository.as_path();
    let commit = format!("{head}^{{commit}}");
    git(
        host,
        repository,
        &["rev-parse", "--verify", "--end-of-options", &commit],
        DIFF_DEADLINE,
    )
    .map_err(|failed| {
        missing(format!(
            "{}; fetch {head} into the mounted repository, then send the plan again",
            failed.why
        ))
    })?;
    let named = format!("{head}:{inside}");
    let (code, found) = exited(
        host,
        repository,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &named,
        ],
        DIFF_DEADLINE,
        &[0, 1],
    )
    .map_err(|failed| missing(failed.why))?;
    let found = found.trim();
    let kind = if code == 0 && object_id(found) {
        git(host, repository, &["cat-file", "-t", found], DIFF_DEADLINE)
            .map_err(|failed| missing(failed.why))?
    } else {
        String::new()
    };
    if kind.trim() != "blob" {
        return Err(missing(format!(
            "the change's head {head} holds no file at {path}; commit the file, or fetch {head} \
             into the mounted clone, then send the plan again"
        )));
    }
    Ok(found.to_owned())
}

/// The path in the repository of the logical `path`, when it is under the
/// directory the mount shows and every segment is a plain name, so git
/// reads it from the repository's root and never from a parent.
fn in_repository(at: &Mounted, path: &str) -> Option<String> {
    let under = path.strip_prefix(&format!("{}/", at.mount))?;
    let plain = under
        .split('/')
        .all(|segment| !matches!(segment, "" | "." | ".."));
    plain.then(|| format!("{}{under}", at.prefix))
}

/// Whether `text` is a git object id: 40 or 64 lowercase hex digits, as
/// [`ObjectId`] says.
fn object_id(text: &str) -> bool {
    matches!(text.len(), 40 | 64)
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests;
