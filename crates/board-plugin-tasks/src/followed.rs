//! What each task that stands for a far task reads of it, live, through
//! the foreign plugin's `foreign.resolve`.

use std::collections::BTreeMap;

use board_model::{Code, LogicalPath, Object, Refusal};
use board_ops::Host;
use serde_json::{Value, json};

use crate::listing::{Standing, Task};
use crate::records::FOREIGN_TYPE;
use crate::task::{Through, Unavailable, status_through};

/// What [`followed`] read of each far task, by the path of the task that
/// stands for it.
pub(crate) type Throughs = BTreeMap<String, Through>;

/// The most foreign references one `foreign.resolve` call takes: the
/// foreign plugin's `MOST_PATHS`, in crates/board-plugin-foreign/src/resolve.rs.
/// This crate does not depend on that one, so the value is copied, and
/// `followed`'s tests read `MOST_PATHS` from that source and fail when the
/// two differ.
pub(crate) const RESOLVED_AT_ONCE: usize = 200;

/// One stand-in that a call reads for: the task's path and the board path
/// of the foreign reference it names.
type Asked<'a> = (&'a String, &'a String);

/// Reads, through `foreign.resolve`, the far task that each task of
/// `standing` stands for, and sets that task's `status` in `tasks` to the
/// one [`status_through`] shows. It makes one call for every 200 such
/// tasks, and none when no task stands for anything.
///
/// `foreign.resolve` refuses a whole call for one path that is no foreign
/// reference, so the references are read first, and one that names
/// nothing or holds another type is `{unavailable: <code>}` alone, with the
/// code the foreign plugin gives it. A call refused for a path it names
/// marks the stand-ins for that path unavailable and runs again without
/// it; any other failure leaves each stand-in of its call unavailable. An
/// unavailable stand-in keeps its own status.
pub(crate) fn followed(host: &dyn Host, tasks: &mut [Task], standing: &Standing) -> Throughs {
    let asked: Vec<Asked> = standing.iter().collect();
    let mut throughs = Throughs::new();
    for chunk in asked.chunks(RESOLVED_AT_ONCE) {
        let mut left: Vec<Asked> = Vec::new();
        for (asked, refused) in chunk.iter().zip(unreadable(host, chunk)) {
            match refused {
                Some(code) => unavailable(&mut throughs, asked.0, code),
                None => left.push(*asked),
            }
        }
        // Each pass resolves every stand-in left or takes one reference
        // out, so it ends.
        while !left.is_empty() {
            match resolved(host, &left) {
                Ok(rows) => {
                    for ((path, _), row) in left.iter().zip(rows) {
                        throughs.insert((*path).clone(), row.checked());
                    }
                    break;
                }
                Err((code, Some(named))) if left.iter().any(|(_, at)| **at == named) => {
                    for (path, _) in left.iter().filter(|(_, at)| **at == named) {
                        unavailable(&mut throughs, path, &code);
                    }
                    left.retain(|(_, at)| **at != named);
                }
                Err((code, _)) => {
                    for (path, _) in &left {
                        unavailable(&mut throughs, path, &code);
                    }
                    break;
                }
            }
        }
    }
    for task in tasks.iter_mut() {
        if let Some(through) = throughs.get(&task.path) {
            task.status = status_through(&task.status, through);
        }
    }
    throughs
}

/// Marks the stand-in at `path` unavailable with `code`.
fn unavailable(throughs: &mut Throughs, path: &str, code: &str) {
    let through = Through::Unavailable(Unavailable {
        unavailable: code.to_owned(),
    });
    throughs.insert(path.to_owned(), through);
}

/// The code `foreign.resolve` would refuse each reference of `asked` with,
/// read in one `get_each`: `foreign::ref::not_found` for one that names
/// nothing and `foreign::ref::wrong_type` for one that holds no
/// foreign/ref/v1, else none. A read Board refuses leaves the reference to
/// `foreign.resolve`.
fn unreadable(host: &dyn Host, asked: &[Asked]) -> Vec<Option<&'static str>> {
    let parsed: Vec<Option<LogicalPath>> = (asked.iter())
        .map(|(_, reference)| reference.parse().ok())
        .collect();
    let paths: Vec<LogicalPath> = parsed.iter().flatten().cloned().collect();
    let mut answers = host.get_each(&paths).ok().map(Vec::into_iter);
    (parsed.iter())
        .map(|parsed| {
            if parsed.is_none() {
                return Some("foreign::ref::not_found");
            }
            match answers.as_mut()?.next()? {
                Ok(report) => {
                    let typed = matches!(report.location.object, Object::Blob(_))
                        && (report.record.as_ref().ok())
                            .and_then(|record| record.get("$type"))
                            .and_then(Value::as_str)
                            == Some(FOREIGN_TYPE);
                    (!typed).then_some("foreign::ref::wrong_type")
                }
                Err(error) if error.code() == Code::PathNotFound => Some("foreign::ref::not_found"),
                Err(_) => None,
            }
        })
        .collect()
}

/// `foreign.resolve`'s row for each of `asked`, in order, or the code it
/// failed with and the path its refusal names in `fields.path`.
fn resolved(host: &dyn Host, asked: &[Asked]) -> Result<Vec<Through>, (String, Option<String>)> {
    let target: board_plugin::Target = "foreign.resolve"
        .parse()
        .expect("foreign.resolve is <plugin>.<capability>");
    let paths: Vec<&String> = asked.iter().map(|(_, reference)| *reference).collect();
    let report =
        (host.call(&target, &json!({"paths": paths}))).map_err(|refusal| failed(&refusal))?;
    Through::rows(&report.output, asked.len()).map_err(|code| (code, None))
}

/// The code of `refusal` and the path it names.
fn failed(refusal: &Refusal) -> (String, Option<String>) {
    let named = (refusal.fields.get("path").and_then(Value::as_str)).map(str::to_owned);
    (refusal.code.as_str().to_owned(), named)
}

#[cfg(test)]
mod tests;
