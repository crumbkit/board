//! The records one row of mxv's document gives, by path: a need record
//! for each need and a provide record for each provide, with a warning for
//! each one that makes no board path.

use std::collections::BTreeMap;

use board_ops::Host;
use board_plugin::shape::Tag;
use serde_json::{Value, json};

use crate::board::{refusal, warn};
use crate::mxv::{NeedRow, ProvideRow, Row};
use crate::paths::{self, Side};
use crate::records::{Kind, Need, Provide, Provider, Socket, Variable};

/// The records `row` gives, by path, or none when its origin key makes no
/// record path. A need or provide whose name makes none is left out with a
/// warning, and so is a second provide of one name.
pub(super) fn records(host: &dyn Host, row: &Row) -> Option<BTreeMap<String, Value>> {
    if paths::record(&row.origin, Side::Needs, "x").is_none() {
        warn(
            host,
            &refusal(
                "service-map::repo::bad_origin",
                format!(
                    "mxv gave {} the origin key {}, which makes no board path, so publish skips it",
                    row.dir, row.origin
                ),
                &[("dir", json!(row.dir)), ("origin", json!(row.origin))],
            ),
        );
        return None;
    }
    let mut wanted = BTreeMap::new();
    for need in &row.needs {
        let provider = match (&need.repo, &need.contract) {
            (Some(repo), _) => Provider::Repo(repo.clone()),
            (None, Some(contract)) => Provider::Contract(contract.clone()),
            (None, None) => {
                warn(
                    host,
                    &refusal(
                        "service-map::repo::no_provider",
                        format!(
                            "mxv names no repo or contract for {}'s need {}, so publish leaves \
                             it out",
                            row.origin, need.name
                        ),
                        &[("origin", json!(row.origin)), ("name", json!(need.name))],
                    ),
                );
                continue;
            }
        };
        if let Some(path) = path_of(host, row, Side::Needs, &need.name) {
            wanted.insert(path, need_record(&row.origin, need, provider));
        }
    }
    let mut kinds: BTreeMap<String, Kind> = BTreeMap::new();
    for provide in &row.provides {
        if let Some(first) = kinds.get(&provide.name) {
            warn(
                host,
                &refusal(
                    "service-map::provides::duplicate",
                    format!(
                        "{} provides both a {} and a {} named {}, so publish keeps the {}",
                        row.origin,
                        first.word(),
                        provide.kind.word(),
                        provide.name,
                        first.word()
                    ),
                    &[("origin", json!(row.origin)), ("name", json!(provide.name))],
                ),
            );
            continue;
        }
        if let Some(path) = path_of(host, row, Side::Provides, &provide.name) {
            kinds.insert(provide.name.clone(), provide.kind);
            wanted.insert(path, provide_record(&row.origin, provide));
        }
    }
    Some(wanted)
}

fn path_of(host: &dyn Host, row: &Row, side: Side, name: &str) -> Option<String> {
    let path = paths::record(&row.origin, side, name);
    if path.is_none() {
        warn(
            host,
            &refusal(
                "service-map::repo::bad_name",
                format!(
                    "{} declares {name}, a name that makes no board path, so publish leaves it out",
                    row.origin
                ),
                &[("origin", json!(row.origin)), ("name", json!(name))],
            ),
        );
    }
    path
}

fn need_record(origin: &str, need: &NeedRow, provider: Provider) -> Value {
    let record = Need {
        tag: Tag::default(),
        consumer: origin.to_owned(),
        file: need.file.clone(),
        line: need.line,
        provider,
        from: need.from.clone(),
        variables: (need.variables.iter())
            .map(|variable| Variable {
                name: variable.name.clone(),
                unit: variable.unit.clone(),
                file: variable.file.clone(),
                required: variable.required,
            })
            .collect(),
    };
    serde_json::to_value(record).expect("a need is plain strings, numbers and lists")
}

fn provide_record(origin: &str, provide: &ProvideRow) -> Value {
    let socket = match (&provide.path, &provide.file, provide.line) {
        (Some(path), Some(file), Some(line)) if provide.kind == Kind::Socket => Some(Socket {
            path: path.clone(),
            file: file.clone(),
            line,
        }),
        _ => None,
    };
    let record = Provide {
        tag: Tag::default(),
        repo: origin.to_owned(),
        kind: provide.kind,
        unit: provide.unit.clone(),
        socket,
    };
    serde_json::to_value(record).expect("a provide is plain strings, numbers and lists")
}
