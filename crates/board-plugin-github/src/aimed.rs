//! Which repository a route reaches. `pr-edit`, `comment`, `merge` and `ci`
//! name a pull request or commit by number or head alone and send it to the
//! repository of the checkout Board started in. Each is told which
//! repository it means, by a change whose mount checks one out or by
//! `--repo`, and a checkout of any other repository is refused before the
//! boundary check and before anything reaches GitHub.

use std::path::{Path, PathBuf};

use board_model::{LogicalPath, PluginCode, PluginName, Refusal};
use board_ops::{Absent, Host, PluginError};
use serde_json::{Map, json};

use crate::hook::quoted;
use crate::merge::{own, recorded_change};
use crate::remote;
use crate::repin::Mount;

/// The refusal when nothing names the repository a route means.
const UNNAMED: &str = "github::repository::unnamed";
/// The refusal when the repository named is not the checkout's.
const DIFFERS: &str = "github::repository::differs";
/// The warning when the change's repository cannot be read here.
const UNCHECKED: &str = "github::repository::unchecked";

/// What a route was told about the repository it means: the change it
/// works for, and the `<owner>/<name>` that `--repo` gives.
#[derive(Clone, Copy)]
pub(crate) struct Aim<'a> {
    pub(crate) change: Option<&'a str>,
    pub(crate) repo: Option<&'a str>,
}

impl<'a> Aim<'a> {
    /// What `--change` and `--repo` gave.
    pub(crate) fn new(change: Option<&'a str>, repo: Option<&'a str>) -> Self {
        Self { change, repo }
    }
}

/// Whether a change on no mount, given no `--repo`, is refused. `ci` takes
/// no `--repo`, so it lets such a change through.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Unnamed {
    Refuse,
    Pass,
}

/// The repository the change's mount checks out, as far as it is known.
enum Mounted {
    /// The change records no mount, or `/`, so it names no repository.
    None,
    /// The mount could not be read here; the warning has been given.
    Unchecked,
    /// The mount at `path` checks out `repository` in `directory`.
    Known {
        path: String,
        directory: PathBuf,
        repository: String,
    },
}

/// For `pr-edit`, `comment` and a `merge` with no change: refuses with
/// [`UNNAMED`] when `aim` gives neither a change nor a repository, before
/// anything is read, then as [`same`] does, with the change read from the
/// board the command runs in.
pub(crate) fn guard(
    host: &dyn Host,
    capability: &str,
    aim: Aim<'_>,
    checkout: &str,
) -> Result<(), PluginError> {
    if aim.change.is_none() && aim.repo.is_none() {
        return Err(unnamed(
            capability,
            aim,
            &format!(
                "{capability} names a pull request by number alone and was given neither \
                 --change nor --repo, so Board cannot tell which repository it means"
            ),
        ));
    }
    let Some(change) = aim.change else {
        return same(host, host, capability, aim, None, checkout, Unnamed::Refuse);
    };
    let board = own(host)?;
    let (_, _, mount, _) = recorded_change(&*board, change)?;
    of_change(host, &*board, capability, aim, &mount, checkout)
}

/// [`same`] for a route that has read the change in `aim`, and its
/// `mount`, from `board`.
pub(crate) fn of_change(
    host: &dyn Host,
    board: &dyn Host,
    capability: &str,
    aim: Aim<'_>,
    mount: &Mount,
    checkout: &str,
) -> Result<(), PluginError> {
    let mounted = Some(mount);
    same(
        host,
        board,
        capability,
        aim,
        mounted,
        checkout,
        Unnamed::Refuse,
    )
}

/// [`same`] for `ci`, which takes no `--repo`, so a change on no mount
/// passes.
pub(crate) fn for_ci(
    host: &dyn Host,
    board: &dyn Host,
    change: &str,
    mount: &Mount,
    checkout: &str,
) -> Result<(), PluginError> {
    let aim = Aim::new(Some(change), None);
    same(host, board, "ci", aim, Some(mount), checkout, Unnamed::Pass)
}

/// Refuses with [`DIFFERS`] when the repository `aim` names is not
/// `checkout`, the `<owner>/<name>` of the checkout the command runs in.
/// `mount` is the mount the change in `aim` records in `board`. A change and
/// a `--repo` naming different repositories are refused the same way. A
/// change on no mount, or on `/`, names no repository; given no `--repo`,
/// it is refused with [`UNNAMED`] when `unnamed` says so. When the mount
/// cannot be read here, or its origin is not on GitHub, it warns with
/// [`UNCHECKED`] and goes on with `--repo` alone.
fn same(
    host: &dyn Host,
    board: &dyn Host,
    capability: &str,
    aim: Aim<'_>,
    mount: Option<&Mount>,
    checkout: &str,
    on_unnamed: Unnamed,
) -> Result<(), PluginError> {
    let mounted = match (aim.change, mount) {
        (Some(change), Some(mount)) => mounted(host, board, change, mount),
        _ => Mounted::None,
    };
    let (path, directory, from_change) = match &mounted {
        Mounted::Known {
            path,
            directory,
            repository,
        } => (
            Some(path.as_str()),
            Some(directory.as_path()),
            Some(repository.as_str()),
        ),
        Mounted::None | Mounted::Unchecked => (None, None, None),
    };
    let refuse =
        |expected: &str, why: String| differs(aim, path, directory, checkout, expected, &why);
    let change = aim.change.unwrap_or_default();
    if let (Some(from_change), Some(repo)) = (from_change, aim.repo)
        && !from_change.eq_ignore_ascii_case(repo)
    {
        return Err(refuse(
            from_change,
            format!("the change at {change} is a change of {from_change}, but --repo names {repo}"),
        ));
    }
    let Some(expected) = from_change.or(aim.repo) else {
        if matches!(mounted, Mounted::None) && on_unnamed == Unnamed::Refuse {
            return Err(unnamed(
                capability,
                aim,
                &format!(
                    "the change at {change} records no mount, so it names no repository, and \
                     {capability} was given no --repo"
                ),
            ));
        }
        return Ok(());
    };
    if expected.eq_ignore_ascii_case(checkout) {
        return Ok(());
    }
    let named = match path {
        Some(path) => format!("the change at {change} is on {path}, a checkout of {expected}"),
        None => format!("--repo names {expected}"),
    };
    Err(refuse(
        expected,
        format!("{named}, but this checkout is of {checkout}"),
    ))
}

/// [`DIFFERS`]: the route was told `aim`, whose repository is `expected`,
/// and runs in a checkout of `checkout`, as `why` says. `path` and
/// `directory` are the change's mount and its checkout, when known.
fn differs(
    aim: Aim<'_>,
    path: Option<&str>,
    directory: Option<&Path>,
    checkout: &str,
    expected: &str,
    why: &str,
) -> PluginError {
    let mut fields = Map::new();
    fields.insert("change".to_owned(), json!(aim.change));
    fields.insert("repo".to_owned(), json!(aim.repo));
    fields.insert("mount".to_owned(), json!(path));
    fields.insert("checkout".to_owned(), json!(checkout));
    fields.insert("expected".to_owned(), json!(expected));
    let example = directory.map_or_else(String::new, |directory| {
        format!(", such as `cd {}`", quoted(&directory.display()))
    });
    PluginError {
        code: DIFFERS.to_owned(),
        message: format!("{why}, so nothing reached GitHub"),
        fields,
        hint: Some(format!(
            "run the command again from a checkout of {expected}{example}"
        )),
    }
}

/// [`UNNAMED`] for `capability`, told `aim`, saying `why`.
fn unnamed(capability: &str, aim: Aim<'_>, why: &str) -> PluginError {
    let mut fields = Map::new();
    fields.insert("capability".to_owned(), json!(capability));
    fields.insert("change".to_owned(), json!(aim.change));
    PluginError {
        code: UNNAMED.to_owned(),
        message: format!("{why}; nothing reached GitHub"),
        fields,
        hint: Some(
            "pass `--change /changes/<name>` or `--repo <owner>/<name>`, naming the repository \
             the pull request is in"
                .to_owned(),
        ),
    }
}

/// What the mount `mount` of the change at `change`, recorded in `board`,
/// checks out. When it cannot be read here, it warns with [`UNCHECKED`].
fn mounted(host: &dyn Host, board: &dyn Host, change: &str, mount: &Mount) -> Mounted {
    let Some(path) = mount.path().filter(|path| *path != "/") else {
        return Mounted::None;
    };
    match checked_out(host, board, path) {
        Ok((directory, (owner, name))) => Mounted::Known {
            path: path.to_owned(),
            directory,
            repository: format!("{owner}/{name}"),
        },
        Err(why) => {
            host.warn(&unchecked(change, mount, path, &why));
            Mounted::Unchecked
        }
    }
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
         {why}; the command went on in this checkout's repository unchecked"
    );
    let mut refusal = Refusal::plugin(code, message, fields);
    refusal.hint = Some(format!(
        "check the mount with `{} ls {}`, then run the command again, or pass `--repo \
         <owner>/<name>`",
        mount.board(),
        quoted(&path)
    ));
    refusal
}
