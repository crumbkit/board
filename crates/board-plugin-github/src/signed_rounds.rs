//! What the owner's signed-rounds file asks of the sending effects while it
//! lists any board or Board cannot trust it
//! (docs/architecture/writes/signed-rounds/README.md): `merge` merges only a
//! named change, whose land gate then holds the signed-approval check, and
//! `push` and `pr-create` push no default branch, so no Board command sends
//! code to GitHub's default branch without the owner's signature. With no
//! board listed, all three behave as before. merge.rs is already over 400
//! lines, so these checks live here.

use board_ops::{Host, PluginError};
use serde_json::{Value, json};

use crate::gh;
use crate::git::error;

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

/// Refuses with [`DEFAULT_BRANCH`] while the owner's file lists any board
/// or cannot be trusted, before git pushes, when `branch` is the default
/// branch of `repository` on GitHub or gh cannot say which branch that is.
pub(crate) fn push_off_default(
    host: &dyn Host,
    repository: &str,
    branch: &str,
) -> Result<(), PluginError> {
    let Some(why) = host.signed_rounds_file().binding() else {
        return Ok(());
    };
    let endpoint = format!("repos/{repository}");
    let fields = json!({"branch": branch, "repository": repository});
    let default = match gh::api(host, &endpoint) {
        Ok(about) => (about.as_ref())
            .and_then(|about| about.get("default_branch"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("`gh api {endpoint}` named no default branch")),
        Err(failed) => Err(failed.message),
    };
    match default {
        Ok(default) if default != branch => Ok(()),
        Ok(default) => Err(error(
            DEFAULT_BRANCH,
            format!(
                "{default} is the default branch of {repository} on GitHub, and {why}, so Board \
                 pushes no default branch; nothing was pushed, so push a change branch and land \
                 it with `board github merge --change /changes/<name>`"
            ),
            fields,
        )),
        Err(unknown) => Err(error(
            DEFAULT_BRANCH,
            format!(
                "Board cannot learn the default branch of {repository} on GitHub ({unknown}), \
                 and {why}, so it cannot tell whether {branch} is that branch; nothing was \
                 pushed, so check `gh auth status` and run the command again"
            ),
            fields,
        )),
    }
}
