//! What the owner's signed-rounds file asks of the sending effects while it
//! lists any board or Board cannot trust it
//! (docs/architecture/writes/signed-rounds/README.md): `merge` merges only a
//! named change, whose land gate then holds the signed-approval check, and
//! only a pull request that change records, and
//! `push` and `pr-create` push no default branch, so no Board command sends
//! code to GitHub's default branch without the owner's signature. With no
//! board listed, all three behave as before. merge.rs is already over 400
//! lines, so these checks live here.

use std::path::Path;

use board_ops::{Host, PluginError};
use serde_json::{Value, json};

use crate::gh;
use crate::git::{error, git};

/// The code `merge` refuses with when it is given no change.
pub(crate) const NO_CHANGE: &str = "github::merge::no_change";
/// The code `push` and `pr-create` refuse with when they would push the
/// default branch, or Board cannot learn which branch that is.
pub(crate) const DEFAULT_BRANCH: &str = "github::push::default_branch";

/// Refuses with [`NO_CHANGE`] while the owner's file lists any board or
/// cannot be trusted, before gh runs: a merge without `--change` reads no
/// gate, so no owner approval.
pub(crate) fn merge_names_a_change(host: &dyn Host) -> Result<(), PluginError> {
    let Some(why) = host.signed_rounds_file().binding() else {
        return Ok(());
    };
    Err(error(
        NO_CHANGE,
        format!(
            "merge without --change reads no change's gate, and {why}, so Board merges a pull \
             request only for a named change whose current plan the owner signed; nothing was \
             merged, so run the merge again with --change /changes/<name>"
        ),
        json!({}),
    ))
}

/// The code `merge --change` refuses with when `--number` names a pull
/// request the change does not record.
pub(crate) const OTHER_PULL: &str = "github::merge::other_pull";

/// Refuses with [`OTHER_PULL`] while the owner's file lists any board or
/// cannot be trusted, before gh runs, when `number` is not among the pull
/// requests of `change`, which `named` reads: the change's gate judged the
/// change, so the pull request merged must be its own.
pub(crate) fn merge_names_its_pull(
    host: &dyn Host,
    change: &str,
    number: u64,
    named: impl FnOnce() -> Result<Vec<u64>, PluginError>,
) -> Result<(), PluginError> {
    let Some(why) = host.signed_rounds_file().binding() else {
        return Ok(());
    };
    let named = named()?;
    if named.contains(&number) {
        return Ok(());
    }
    let list: Vec<String> = named.iter().map(|each| format!("#{each}")).collect();
    let recorded = if list.is_empty() {
        "records no pull request of this repository".to_owned()
    } else {
        format!("records {}", list.join(", "))
    };
    Err(error(
        OTHER_PULL,
        format!(
            "--number {number} is not a pull request of {change}, which {recorded}, and {why}, \
             so Board merges only the pull request of the change whose gate it judged; nothing \
             was merged, so leave --number out or attach the pull request to the change"
        ),
        json!({"number": number, "change": change, "pulls": named}),
    ))
}

/// Refuses with [`DEFAULT_BRANCH`] while the owner's file lists any board
/// or cannot be trusted, before git pushes, when `branch` is the default
/// branch of `repository` on GitHub, or the `HEAD` that origin reports to
/// `git ls-remote --symref origin HEAD` from the checkout at `top`, or when
/// gh or git cannot say which branch that is. `repository` is origin's URL
/// as configured, and an `insteadOf` rewrite can send the push elsewhere,
/// so origin is asked too, through the same rewrites; `remote::repository`
/// already refuses a push URL that differs from the fetch URL. The lookup
/// and the push are separate git sessions, so a customised transport can
/// answer the lookup from another repository, a stated limit under Board's
/// security model (README Limits).
pub(crate) fn push_off_default(
    host: &dyn Host,
    top: &Path,
    repository: &str,
    branch: &str,
) -> Result<(), PluginError> {
    let Some(why) = host.signed_rounds_file().binding() else {
        return Ok(());
    };
    let endpoint = format!("repos/{repository}");
    let on_github = match gh::api(host, &endpoint) {
        Ok(about) => (about.as_ref())
            .and_then(|about| about.get("default_branch"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("`gh api {endpoint}` named no default branch")),
        Err(failed) => Err(failed.message),
    };
    let pushed_to = remote_default(host, top);
    for (default, of) in [
        (on_github, format!("{repository} on GitHub")),
        (pushed_to, "the repository origin pushes to".to_owned()),
    ] {
        refuse_default(default, &of, branch, &why)?;
    }
    Ok(())
}

/// The branch the remote origin pushes to names as its `HEAD`, the default
/// branch, by `git ls-remote --symref origin HEAD`, or why it is unknown.
fn remote_default(host: &dyn Host, top: &Path) -> Result<String, String> {
    let listed = git(host, top, &["ls-remote", "--symref", "origin", "HEAD"], "")
        .map_err(|failed| failed.message)?;
    (listed.lines())
        .find_map(|line| {
            line.strip_prefix("ref: refs/heads/")?
                .strip_suffix("\tHEAD")
        })
        .map(str::to_owned)
        .ok_or_else(|| "`git ls-remote --symref origin HEAD` named no default branch".to_owned())
}

/// [`DEFAULT_BRANCH`] when `default`, the default branch of `of`, is
/// `branch` or unknown.
fn refuse_default(
    default: Result<String, String>,
    of: &str,
    branch: &str,
    why: &str,
) -> Result<(), PluginError> {
    let fields = json!({"branch": branch, "of": of});
    match default {
        Ok(default) if default != branch => Ok(()),
        Ok(default) => Err(error(
            DEFAULT_BRANCH,
            format!(
                "{default} is the default branch of {of}, and {why}, so Board pushes no default \
                 branch; nothing was pushed, so push a change branch and land it with `board \
                 github merge --change /changes/<name>`"
            ),
            fields,
        )),
        Err(unknown) => Err(error(
            DEFAULT_BRANCH,
            format!(
                "Board cannot learn the default branch of {of} ({unknown}), and {why}, so it \
                 cannot tell whether {branch} is that branch; nothing was pushed, so check `gh \
                 auth status` and origin's URL and run the command again"
            ),
            fields,
        )),
    }
}
