//! Paths given as `board://` URIs, which choose the board a run reads
//! (docs/architecture/paths/uris.md).

use std::path::{Path, PathBuf};

use board_model::{Code, LogicalPath, Refusal, URI_SCHEME};
use board_ops::Board;

use super::history::Logging;
use super::lookup::Refs;
use super::{Cli, Command, Given, plain};
use crate::config::Context;
use crate::render::{self, Printer};
use crate::report::Output;

/// `board uri`: the URI of the record at `path`, by the board's origin, or
/// with `by_id` by its id.
pub(super) fn print(board: &Board, printer: Printer, path: &LogicalPath, by_id: bool) -> Output {
    let uri = if by_id {
        board.uri_by_id(path)
    } else {
        board_ops::uri_of(board.repository(), path)
    };
    match uri {
        Ok(uri) => render::uri(printer, &uri, path),
        Err(refusal) => render::refused(printer, *refusal),
    }
}

/// The root of the board the URIs among the paths `cli`'s command reads
/// name, looked up from the directory the run started in, with each URI
/// replaced by its record's path in that board, or none when no path is a
/// URI. A URI chooses the board, so a run that
/// gives one beside a plain path, -C or --personal is refused, and so are
/// URIs that name two boards and a URI given to a command that writes.
pub(super) fn chosen(cli: &mut Cli, context: &Context) -> Result<Option<PathBuf>, Box<Refusal>> {
    if let Some(refusal) = written_path(&cli.command).and_then(read_only) {
        return Err(Box::new(refusal));
    }
    let (directories, personal) = (&cli.directories, cli.personal);
    let paths = read_paths(&mut cli.command);
    let Some(uri) = paths.iter().find(|given| given.0.starts_with(URI_SCHEME)) else {
        return Ok(None);
    };
    let uri = uri.0.clone();
    let bare = (paths.iter()).find(|given| !given.0.starts_with(URI_SCHEME));
    let beside = match (bare, directories.first(), personal) {
        (Some(given), _, _) => Some(format!("the plain path {}", given.0)),
        (None, Some(directory), _) => Some(format!("-C {}", directory.to_string_lossy())),
        (None, None, true) => Some("--personal".to_owned()),
        (None, None, false) => None,
    };
    if let Some(beside) = beside {
        let message =
            format!("{uri} chooses the board this run reads, so it takes no {beside} beside it");
        let hint = "give every path as a URI, or leave out the URI and name the board with -C";
        return Err(Box::new(plain(Code::CliUsage, &message).with_hint(hint)));
    }
    let mut known = None;
    let mut chosen: Option<(PathBuf, String)> = None;
    for given in paths {
        if !given.0.starts_with(URI_SCHEME) {
            continue;
        }
        let known = match &known {
            Some(known) => known,
            None => known.insert(context.known()?),
        };
        let (home, cache) = (context.home.as_deref(), context.cache.as_deref());
        let (root, path) = known.by_uri_from(&given.0, home, Some(&context.start), cache)?;
        if let Some((first, named)) = &chosen
            && *first != root
        {
            let message = format!(
                "{named} names the board at {} and {} the board at {}; one run reads one board",
                first.display(),
                given.0,
                root.display()
            );
            let hint = "run the command once for each board's URIs";
            return Err(Box::new(plain(Code::CliUsage, &message).with_hint(hint)));
        }
        chosen.get_or_insert((root, given.0.clone()));
        given.0 = path.to_string();
    }
    Ok(chosen.map(|(root, _)| root))
}

/// The paths `command` reads, each of which may be a `board://` URI.
fn read_paths(command: &mut Command) -> Vec<&mut Given> {
    match command {
        Command::Check { path, .. } | Command::Log(Logging { path, .. }) => {
            path.iter_mut().collect()
        }
        Command::Get { paths, .. }
        | Command::Ls { paths, .. }
        | Command::Refs(Refs { paths, .. }) => paths.iter_mut().collect(),
        Command::Uri { path, .. } => vec![path],
        _ => Vec::new(),
    }
}

/// The path `command` writes, and the command's name, if it writes one.
fn written_path(command: &Command) -> Option<(&Given, &'static str)> {
    match command {
        Command::Put(putting) => putting.path.as_ref().map(|path| (path, "put")),
        Command::Rm(removal) => Some((removal.path(), "rm")),
        _ => None,
    }
}

/// `refusal`, and when a URI chose the run's board at `clone` and nothing
/// is at the path, a hint that the clone may be behind its remote.
pub(super) fn behind(refusal: Refusal, clone: Option<&Path>) -> Refusal {
    let Some(clone) = clone.filter(|_| refusal.code.as_str() == Code::PathNotFound.as_str()) else {
        return refusal;
    };
    let hint = refusal.hint.clone().unwrap_or_default();
    let hint = format!(
        "{hint}; the clone at {} may be behind its remote, so run `board -C {} sync --no-push` and try again",
        clone.display(),
        clone.display()
    );
    refusal.with_hint(hint)
}

/// `board::uri::read_only` when `uri`, given to `name`, a command that
/// writes, is a URI.
fn read_only((given, name): (&Given, &str)) -> Option<Refusal> {
    let uri = given.0.as_str();
    if !uri.starts_with(URI_SCHEME) {
        return None;
    }
    let message = format!("{name} writes, and {uri} is a URI, which Board only reads");
    let hint = format!(
        "{name} in the clone of the board the URI names, with -C and the record's path, such as `board -C <dir> {name} /tasks/a`"
    );
    Some(plain(Code::UriReadOnly, &message).with_hint(hint))
}
