//! Path parsing helpers for CLI commands (`read`, `read_folder`, `file_path`).

use board_model::{Code, LogicalPath, Malformation, Next, PathError, Refusal};
use board_ops::{Prefix, PutError};

use super::{Given, plain};

/// `given` read from `prefix`, which a relative path needs to be a logical
/// path, or a refusal naming `given` as typed. A refused `..` that stays at
/// or below `/` hints the absolute path it meant.
pub(crate) fn read(
    prefix: Option<&Prefix>,
    given: &Given,
    name: &str,
) -> Result<LogicalPath, Box<Refusal>> {
    let text = given.0.as_str();
    let from = match prefix {
        Some(prefix) if !text.starts_with('/') => prefix.clone(),
        _ => Ok(LogicalPath::root()),
    };
    let from = from.map_err(|error| Box::new(plain(error.code(), &error)))?;
    from.join(text)
        .map_err(|PathError::Malformed { reason, .. }| {
            let dots = reason == Malformation::DotSegment;
            let unsupported = dots.then_some(", which Board does not support");
            let unsupported = unsupported.unwrap_or_default();
            let message =
                format!("path {text:?}, read from {from}, is refused: {reason}{unsupported}");
            let meant = dots.then(|| climbed(&from, text)).flatten();
            let step = meant.map_or_else(
                || Next::Help(name.split(' ').map(str::to_owned).collect()),
                |meant| Next::Hint(format!("use {meant} for {text}")),
            );
            Box::new(plain(Code::CliUsage, &message).with_steps(vec![step]))
        })
}

/// The folder `--new` names, read from `prefix` without its trailing `/`,
/// or a refusal when it has none or two.
pub(crate) fn read_folder(
    prefix: Option<&Prefix>,
    given: &Given,
) -> Result<LogicalPath, Box<Refusal>> {
    let folder = read(prefix, given, "put")?;
    if given.0.ends_with('/') {
        Ok(folder)
    } else {
        Err(Box::new(PutError::NotAFolder { folder }.refusal()))
    }
}

/// `text` read from `from` with each `.` and `..` resolved, for a hint only,
/// or `None` when it climbs above `/` or is malformed for another reason.
fn climbed(from: &LogicalPath, text: &str) -> Option<LogicalPath> {
    let mut segments: Vec<&str> = from.segments().collect();
    for segment in text.split('/') {
        match segment {
            "" | "." => {}
            ".." => drop(segments.pop()?),
            segment => segments.push(segment),
        }
    }
    format!("/{}", segments.join("/")).parse().ok()
}

/// The file `given` names for `name`, put or rm, read from `prefix`, or a
/// refusal when it ends in `/`, which names a folder. `rm -r` removes a
/// folder, so with `recursive` a trailing `/` is read as any path's is.
pub(crate) fn file_path(
    prefix: Option<&Prefix>,
    given: &Given,
    name: &str,
    recursive: bool,
) -> Result<LogicalPath, Box<Refusal>> {
    let Some(folder) = given.0.strip_suffix('/').filter(|_| !recursive) else {
        return read(prefix, given, name);
    };
    let message = format!("{name}'s path {} ends in /, which names a folder", given.0);
    let named = if name == "rm" { folder } else { &given.0 };
    let refusal = plain(Code::CliUsage, &message);
    let refusal = match (name, board_model::command::word(named)) {
        ("rm", Some(_)) => refusal.with_steps(vec![
            Next::Hint("leave out the slash to remove a file".to_owned()),
            Next::Run(vec!["rm".to_owned(), "-r".to_owned(), folder.to_owned()]),
        ]),
        ("rm", None) => refusal.with_hint(
            "leave out the slash to remove a file, or run board rm with -r and the folder to remove it",
        ),
        (_, Some(given)) => refusal.with_hint(format!(
            "use `--new {given}` to add a record in it, or leave out the slash to write a file"
        )),
        (_, None) => refusal.with_hint(
            "give the folder to --new to add a record in it, or leave out the slash to write a file",
        ),
    };
    Err(Box::new(refusal))
}
