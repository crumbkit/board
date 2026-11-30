//! `list`: each published need with its status, and each published provide
//! that no need names. It reads the board alone.

use std::collections::{BTreeMap, BTreeSet};

use board_model::repo_identity;
use board_ops::{Host, PluginError};
use board_plugin::shape::{Record, Remote};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::board::{self, refusal, warn};
use crate::paths::{self, Side};
use crate::records::{Kind, Need, Provide, Provider};

/// Which repository to list.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[schemars(rename = "ListInput")]
pub(crate) struct Input {
    /// Only the needs this repository declares or is named by, and its provides, by its remote or origin key, such as example-org/app or github.com/example-org/app; every repository's when left out.
    #[schemars(with = "Option<Remote>")]
    repo: Option<String>,
}

/// The needs and the provides no need names.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ListOutput")]
pub(crate) struct Output {
    needs: Vec<Listed>,
    unclaimed: Vec<Unclaimed>,
}

/// One need.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ListedNeed")]
pub(crate) struct Listed {
    path: String,
    consumer: String,
    name: String,
    provider: Provider,
    from: String,
    status: Status,
}

/// One provide that no need names.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Unclaimed {
    path: String,
    repo: String,
    name: String,
    kind: Kind,
}

/// Whether a need's provider is published and provides its `from`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    /// The provider is published and provides `from`.
    Met,
    /// The provider is published and does not provide `from`.
    UnknownFrom,
    /// No record of the provider, need or provide, is published.
    Unpublished,
    /// A contract names the provider, and no catalogue resolves contracts.
    Contract,
}

/// Reads every need and provide under `/service-map/repos/` and gives
/// each need its status.
pub(crate) fn list(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input { repo } = PluginError::read_input("service-map", "list", input)?;
    // A remote with no identity form names no published repository, so it
    // is kept as given and matches nothing.
    let repo = repo.map(|repo| repo_identity(&repo).map_or(repo, |remote| remote.to_string()));
    let mut published: BTreeSet<String> = BTreeSet::new();
    let mut needs: Vec<(String, String, Need)> = Vec::new();
    let mut offered_by: BTreeMap<String, BTreeMap<String, (String, Kind)>> = BTreeMap::new();
    for held in board::held(host, &[Need::TYPE, Provide::TYPE], paths::ROOT)? {
        let Some((origin, side, name)) = paths::read(&held.path) else {
            continue;
        };
        published.insert(origin.to_owned());
        let read = held.body.as_ref().and_then(|body| match side {
            Side::Needs => Need::deserialize(body).ok().map(Either::Need),
            Side::Provides => Provide::deserialize(body).ok().map(Either::Provide),
        });
        match read {
            Some(Either::Need(need)) => needs.push((held.path.clone(), name.to_owned(), need)),
            Some(Either::Provide(provide)) => {
                (offered_by.entry(origin.to_owned()).or_default())
                    .insert(name.to_owned(), (held.path.clone(), provide.kind));
            }
            None => warn(
                host,
                &refusal(
                    "service-map::record::unreadable",
                    format!(
                        "{} is no record this plugin reads, so list leaves it out; run \
                         `board check {}` and fix it, or publish its repository again",
                        held.path, held.path
                    ),
                    &[("path", json!(held.path))],
                ),
            ),
        }
    }
    let mut named: BTreeSet<(String, String)> = BTreeSet::new();
    let mut listed = Vec::new();
    for (path, name, need) in needs {
        let status = match &need.provider {
            Provider::Contract(_) => Status::Contract,
            Provider::Repo(provider) if !published.contains(provider) => Status::Unpublished,
            Provider::Repo(provider) => match offered_by.get(provider) {
                Some(offered) if offered.contains_key(&need.from) => Status::Met,
                _ => Status::UnknownFrom,
            },
        };
        if let Provider::Repo(provider) = &need.provider {
            named.insert((provider.clone(), need.from.clone()));
        }
        let shown = repo.as_ref().is_none_or(|repo| {
            *repo == need.consumer
                || matches!(&need.provider, Provider::Repo(provider) if provider == repo)
        });
        if shown {
            listed.push(Listed {
                path,
                consumer: need.consumer,
                name,
                provider: need.provider,
                from: need.from,
                status,
            });
        }
    }
    let unclaimed = (offered_by.into_iter())
        .filter(|(origin, _)| repo.as_ref().is_none_or(|repo| repo == origin))
        .flat_map(|(origin, offered)| {
            (offered.into_iter())
                .map(move |(name, (path, kind))| (origin.clone(), name, path, kind))
        })
        .filter(|(origin, name, ..)| !named.contains(&(origin.clone(), name.clone())))
        .map(|(repo, name, path, kind)| Unclaimed {
            path,
            repo,
            name,
            kind,
        })
        .collect();
    let output = Output {
        needs: listed,
        unclaimed,
    };
    Ok(serde_json::to_value(output).expect("the output is plain strings and lists"))
}

/// A record `list` read.
enum Either {
    Need(Need),
    Provide(Provide),
}
