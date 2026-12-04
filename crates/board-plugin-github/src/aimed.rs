//! Which repository a route given a change reaches. `pr-edit`, `comment`,
//! `merge` and `ci` name a pull request or commit by number or head alone
//! and take the repository from the checkout Board started in. When the
//! route is given a change, the change's mount names the repository the
//! route should reach, and a checkout of any other repository is refused
//! before anything reaches GitHub.

use std::path::PathBuf;

use board_model::{LogicalPath, PluginCode, PluginName, Refusal};
use board_ops::{Absent, Host, PluginError};
use serde_json::{Map, json};

use crate::hook::quoted;
use crate::merge::{own, recorded_change};
use crate::remote;
use crate::repin::Mount;

/// The refusal when the checkout's repository is not the change's.
const DIFFERS: &str = "github::repository::differs";
/// The warning when the change's repository cannot be read here.
const UNCHECKED: &str = "github::repository::unchecked";

/// [`same`] for `change`, when one is given, read from the board the
/// command runs in.
pub(crate) fn guard(
    host: &dyn Host,
    change: Option<&str>,
    owner: &str,
    repo: &str,
) -> Result<(), PluginError> {
    let Some(change) = change else {
        return Ok(());
    };
    let board = own(host)?;
    let (_, _, mount, _) = recorded_change(&*board, change)?;
    same(host, &*board, change, &mount, owner, repo)
}

/// Refuses with [`DIFFERS`] when `mount`, the mount the change at `change`
/// records in `board`, checks out a GitHub repository other than
/// `owner`/`repo`, the checkout's. A change with no mount, or on `/`, names
/// no repository and passes. When the mount cannot be read here, or its
/// origin is not on GitHub, it warns with [`UNCHECKED`] and passes, so the
/// route behaves as it did before this check.
pub(crate) fn same(
    host: &dyn Host,
    board: &dyn Host,
    change: &str,
    mount: &Mount,
    owner: &str,
    repo: &str,
) -> Result<(), PluginError> {
    let Some(path) = mount.path().filter(|path| *path != "/") else {
        return Ok(());
    };
    let (directory, (expected_owner, expected_repo)) = match checked_out(host, board, path) {
        Ok(found) => found,
        Err(why) => {
            host.warn(&unchecked(change, mount, path, &why));
            return Ok(());
        }
    };
    if expected_owner.eq_ignore_ascii_case(owner) && expected_repo.eq_ignore_ascii_case(repo) {
        return Ok(());
    }
    let expected = format!("{expected_owner}/{expected_repo}");
    let checkout = format!("{owner}/{repo}");
    let mut fields = Map::new();
    fields.insert("change".to_owned(), json!(change));
    fields.insert("mount".to_owned(), json!(path));
    fields.insert("checkout".to_owned(), json!(checkout));
    fields.insert("expected".to_owned(), json!(expected));
    fields.insert(
        "directory".to_owned(),
        json!(directory.display().to_string()),
    );
    Err(PluginError {
        code: DIFFERS.to_owned(),
        message: format!(
            "the change at {change} is on {path}, a checkout of {expected}, but this checkout is \
             of {checkout}, so nothing reached GitHub"
        ),
        fields,
        hint: Some(format!(
            "run the command again from a checkout of {expected}, such as `cd {}`",
            quoted(&directory.display())
        )),
    })
}

/// The directory the mount at `path` in `board` checks out, and the GitHub
/// repository its origin names, or why neither is known.
fn checked_out(
    host: &dyn Host,
    board: &dyn Host,
    path: &str,
) -> Result<(PathBuf, (String, String)), String> {
    let logical: LogicalPath =
        (path.parse()).map_err(|_| format!("{path} is not a logical path"))?;
    let report = (board.refs(std::slice::from_ref(&logical), Absent::Refuse, &[]))
        .and_then(|answers| (answers.into_iter().next()).expect("refs answers each path asked"))
        .map_err(|error| format!("{path} could not be read: {}", error.refusal().message))?;
    let location = &report.location;
    let mounted = (location.pointers.last()).is_some_and(|pointer| pointer.follow.is_some());
    if !mounted {
        return Err(format!("{path} is not a mount"));
    }
    let directory = location.board.repository.clone();
    let repository = remote::repository(host, &directory).map_err(|error| error.message)?;
    Ok((directory, repository))
}

/// The warning that the route could not read the repository of `path`,
/// the path of `mount`, the mount of the change at `change`, because of
/// `why`.
fn unchecked(change: &str, mount: &Mount, path: &str, why: &str) -> Refusal {
    let plugin: PluginName = "github".parse().expect("github is a plugin name");
    let code = PluginCode::parse(&plugin, UNCHECKED.to_owned()).expect("UNCHECKED is github's");
    let mut fields = Map::new();
    fields.insert("change".to_owned(), json!(change));
    fields.insert("mount".to_owned(), json!(path));
    let message = format!(
        "the repository of {path}, the mount of the change at {change}, is not known here: \
         {why}; the command used this checkout's repository unchecked"
    );
    let mut refusal = Refusal::plugin(code, message, fields);
    refusal.hint = Some(format!(
        "check the mount with `{} ls {}`, then run the command again",
        mount.board(),
        quoted(&path)
    ));
    refusal
}
