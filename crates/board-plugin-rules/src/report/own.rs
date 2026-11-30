//! The rules a mounted repository holds itself, each measured over the
//! repository's files as an imposed rule is.

use std::collections::BTreeMap;

use board_model::parse_json;
use board_ops::{Host, PluginError, literal};
use serde::Deserialize;
use serde_json::Value;

use super::findings::{self, Home};
use super::place::Place;
use super::{Compared, Outcome, Refused, Row, Severity, Source, Target, names_files, zero_row};
use crate::check;
use crate::index::{self, Control, from_mount};
use crate::records::{Checker, RULE_TYPES};
use crate::{version, zero};

/// The rules the mounted repository holds itself, with the fields drift
/// compares, each measured as an imposed rule is over the repository's
/// files: its `paths` are read from the mount, and every one applies, so a
/// budget or version rule that reaches no file is `within`. A rule Board
/// marks degraded is `unreadable` with its code, and one whose version
/// capture is invalid is `unreadable` with one refusal.
pub(crate) fn own_rows(
    host: &dyn Host,
    place: &Place,
    home: &Home,
    refused: &mut Vec<Refused>,
) -> Result<Vec<(Row, Option<Compared>)>, PluginError> {
    let Some((mount, _)) = &place.mount else {
        return Ok(Vec::new());
    };
    let beneath = literal(&format!("{}/", mount.as_str()));
    let sql = format!(
        "SELECT logical, body, status, code FROM records WHERE type IN {RULE_TYPES} \
         AND source != 'worktree' AND substr(logical, 1, length({beneath})) = {beneath} \
         ORDER BY logical"
    );
    let mut compared = BTreeMap::new();
    let mut measured = BTreeMap::new();
    let mut rows = BTreeMap::new();
    for row in index::rows(host, &sql)?.rows {
        let [Value::String(logical), body, status, code] = &row[..] else {
            continue;
        };
        let control = (body.as_str())
            .and_then(|body| parse_json(body.as_bytes()).ok())
            .and_then(|record| Control::deserialize(&record).ok());
        compared.insert(logical.clone(), control.as_ref().map(Compared::of));
        let id = place.relative(logical);
        let capture = match control.as_ref().map(|control| &control.checker) {
            Some(Some(Checker::Version(rule))) => version::compile(&id, rule).err(),
            _ => None,
        };
        match (control, status == "ok", capture) {
            (Some(control), true, None) => {
                measured.insert(logical.clone(), from_mount(control, mount));
            }
            (control, _, capture) => {
                let mut out = Row::of(&id, Source::Repository, control.as_ref());
                out.result = Outcome::Unreadable;
                out.code = Some(code.as_str().unwrap_or("rules::rule::degraded").to_owned());
                if let (true, Some(error)) = (status == "ok", capture) {
                    out.code = Some(error.code.clone());
                    refused.push(Refused {
                        code: error.code,
                        severity: Severity::Refusal,
                        rules: vec![id],
                        message: error.message,
                    });
                }
                rows.insert(
                    logical.clone(),
                    (out, control.as_ref().is_some_and(names_files)),
                );
            }
        }
    }
    let reached = check::reach(host, mount, &measured)?;
    let mounts = check::trees::mounts(host, &measured)?;
    let applying: Vec<&String> = measured.keys().collect();
    let measured_rows = findings::measured(host, &applying, &measured, &reached, mount, &mounts)?;
    let source = Source::Repository;
    for (logical, row) in
        findings::file_rows(place, home, &measured, measured_rows, source, refused)
    {
        let files = names_files(&measured[&logical]);
        rows.insert(logical, (row, files));
    }
    for zeroed in zero::zeroed(host, &applying, &measured) {
        let (rule, control) = (zeroed.rule.clone(), &measured[&zeroed.rule]);
        let row = zero_row(place, control, &zeroed, source, refused);
        rows.insert(rule, (row, names_files(control)));
    }
    for (logical, control) in &measured {
        if !rows.contains_key(logical) {
            let row = Row::of(&place.relative(logical), source, Some(control));
            rows.insert(logical.clone(), (row, names_files(control)));
        }
    }
    Ok((rows.into_iter())
        .map(|(logical, (mut row, files))| {
            if files {
                row.targets.push(Target::File);
            }
            (row, compared.remove(&logical).flatten())
        })
        .collect())
}
