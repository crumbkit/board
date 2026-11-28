//! The pull request and issue records: their types, where they live, and
//! finding one already written.

use board_model::{LogicalPath, Remote, parse_json, repo_identity};
use board_ops::{Host, Limit, PluginError, literal};
use board_plugin::shape::Record;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::records::{IssueRecord, IssueRecordV1, Named, PullRecord, PullRecordV1, Unnamed};

/// `owner/repo#number`. A repository name may start with a dot, but `.`
/// and `..` are not names.
pub(crate) const REF_PATTERN: &str =
    r"^[A-Za-z0-9][A-Za-z0-9-]*/(\.?[A-Za-z0-9_-][A-Za-z0-9._-]*)#[1-9][0-9]{0,9}$";

/// Which record a pull request or issue has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub(crate) enum Kind {
    #[serde(rename = "github/pull/v2")]
    Pull,
    #[serde(rename = "github/issue/v2")]
    Issue,
}

impl Kind {
    pub(crate) const ALL: [Self; 2] = [Self::Pull, Self::Issue];

    pub(crate) const fn record_type(self) -> &'static str {
        match self {
            Self::Pull => PullRecord::TYPE,
            Self::Issue => IssueRecord::TYPE,
        }
    }

    /// The v1 type the kind's type replaces.
    pub(crate) const fn old_type(self) -> &'static str {
        match self {
            Self::Pull => PullRecordV1::TYPE,
            Self::Issue => IssueRecordV1::TYPE,
        }
    }

    /// The folder under `/gh/<owner>/<repo>/` that holds the kind, as
    /// GitHub names it in its API.
    const fn folder(self) -> &'static str {
        match self {
            Self::Pull => "pulls",
            Self::Issue => "issues",
        }
    }
}

/// A pull request or issue, `owner/repo#number`, with owner and repository
/// in lower case, since GitHub matches them without case, so one object has
/// one path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Object {
    pub(crate) owner: String,
    pub(crate) repo: String,
    pub(crate) number: u64,
}

impl Object {
    /// The object a reference Board has checked against `REF_PATTERN`
    /// names.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let text = text.to_lowercase();
        let (owner, rest) = text.split_once('/')?;
        let (repo, digits) = rest.split_once('#')?;
        Some(Self {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            number: digits.parse().ok()?,
        })
    }

    /// The logical path of its record of `kind`.
    pub(crate) fn path(&self, kind: Kind) -> String {
        let Self {
            owner,
            repo,
            number,
        } = self;
        format!("/gh/{owner}/{repo}/{}/{number}", kind.folder())
    }

    /// Its repository's identity, `owner/repo`.
    pub(crate) fn remote(&self) -> Result<Remote, PluginError> {
        let Self { owner, repo, .. } = self;
        repo_identity(&format!("{owner}/{repo}")).map_err(|error| {
            let mut fields = Map::new();
            fields.insert("code".to_owned(), Value::from(error.code().as_str()));
            PluginError {
                code: "github::repo::unnamed".to_owned(),
                message: format!("{owner}/{repo} names no repository Board can record: {error}"),
                fields,
                hint: None,
            }
        })
    }

    /// Its record of `kind`, which names it.
    pub(crate) fn named(&self, kind: Kind) -> Named {
        Named {
            owner: self.owner.clone(),
            repo: self.repo.clone(),
            number: self.number,
            pull: kind == Kind::Pull,
        }
    }

    /// GitHub's API endpoint for it, which answers for a pull request too.
    pub(crate) fn endpoint(&self) -> String {
        let Self {
            owner,
            repo,
            number,
        } = self;
        format!("repos/{owner}/{repo}/issues/{number}")
    }
}

/// A record already written: its path, kind and body.
pub(crate) struct Held {
    pub(crate) path: String,
    pub(crate) kind: Kind,
    pub(crate) record: Map<String, Value>,
}

/// The pull or issue record already written for `object`, or none. A record
/// Board marks degraded is `github::record::degraded`, since its fields
/// cannot be trusted. A v1 record is `github::record::old_version`, which
/// `github migrate --apply` rewrites, and a v2 record that names another
/// pull request or issue than its path is `github::record::path_mismatch`.
pub(crate) fn held(host: &dyn Host, object: &Object) -> Result<Option<Held>, PluginError> {
    let paths: Vec<String> = (Kind::ALL.into_iter())
        .map(|kind| literal(&object.path(kind)))
        .collect();
    let kinds: Vec<String> = (Kind::ALL.into_iter())
        .flat_map(|kind| [kind.record_type(), kind.old_type()])
        .map(literal)
        .collect();
    let sql = format!(
        "SELECT logical, code, body FROM records WHERE logical IN ({}) AND type IN ({}) \
         ORDER BY logical",
        paths.join(", "),
        kinds.join(", ")
    );
    let report = (host.query(&sql, Limit::ALL))
        .map_err(|error| PluginError::board_refused("github", "query", &error.refusal()))?;
    let Some([Value::String(path), code, body]) = report.rows.first().map(Vec::as_slice) else {
        return Ok(None);
    };
    let refused = |code: &str, why: String, hint: Option<String>| {
        let mut fields = Map::new();
        fields.insert("path".to_owned(), Value::from(path.as_str()));
        PluginError {
            code: code.to_owned(),
            message: format!("the record at {path} {why}"),
            fields,
            hint,
        }
    };
    let degraded = |code: &str, why: String| {
        let mut error = refused(
            "github::record::degraded",
            format!("{why}; run `board check {path}` and fix it"),
            None,
        );
        error.fields.insert("code".to_owned(), Value::from(code));
        error
    };
    if let Value::String(code) = code {
        return Err(degraded(code, format!("is degraded with {code}")));
    }
    // The query matched one of the two paths, so the path names the kind.
    let kind = (Kind::ALL.into_iter()).find(|kind| object.path(*kind) == *path);
    let record = (body.as_str()).and_then(|body| parse_json(body.as_bytes()).ok());
    let (Some(kind), Some(Value::Object(record))) = (kind, record) else {
        return Err(degraded(
            "github::record::unreadable",
            "does not read as a pull or issue record".to_owned(),
        ));
    };
    match Named::of(&Value::Object(record.clone())) {
        Ok(named) if named == object.named(kind) => Ok(Some(Held {
            path: path.clone(),
            kind,
            record,
        })),
        Ok(named) => Err(refused(
            "github::record::path_mismatch",
            format!(
                "names {}/{}#{}, whose record belongs at {}",
                named.owner,
                named.repo,
                named.number,
                named.path()
            ),
            Some(format!(
                "look at it with `board get {path}`, and if it is wrong remove it with `board rm \
                 {path}` and record the pull request or issue again"
            )),
        )),
        Err(Unnamed::OldVersion) => Err(refused(
            "github::record::old_version",
            format!("is a {}, which Board no longer reads", kind.old_type()),
            Some("run `board github migrate --apply` to rewrite it as v2".to_owned()),
        )),
        Err(Unnamed::NotGithub { repository }) => Err(refused(
            "github::record::not_github",
            format!("names {repository}, which is not the record of a GitHub repository"),
            Some(format!("look at it with `board get {path}`")),
        )),
        Err(Unnamed::Unread) => Err(degraded(
            "github::record::unreadable",
            "does not read as a pull or issue record".to_owned(),
        )),
    }
}

/// Writes the record of `kind` for `object` with an expect-none put, in one
/// batch with the record of its repository when the board lacks it, and
/// returns its path and body.
pub(crate) fn write(
    host: &dyn Host,
    object: &Object,
    kind: Kind,
    title: Option<&str>,
) -> Result<(String, Map<String, Value>), PluginError> {
    let remote = object.remote()?;
    let mut record = Map::new();
    record.insert("$type".to_owned(), Value::from(kind.record_type()));
    record.insert("repository".to_owned(), Value::from(remote.path().as_str()));
    record.insert("number".to_owned(), Value::from(object.number));
    if let Some(title) = title {
        record.insert("title".to_owned(), Value::from(title));
    }
    let path = object.path(kind);
    let mut lines = vec![json!({"path": path, "expect": "none", "record": record})];
    lines.extend(ensure(host, &remote)?);
    (host.put(&lines))
        .map_err(|error| PluginError::board_refused("github", "put --batch", &error.refusal()))?;
    Ok((path, record))
}

/// The line that writes the record of `remote` in this board when it lacks
/// one, or none. A file at the record's path that is not the record is
/// `github::repo::occupied`, with Board's code for it,
/// `board::repo::invalid` or `board::repo::path_mismatch`, in
/// `fields.code`.
pub(crate) fn ensure(host: &dyn Host, remote: &Remote) -> Result<Option<Value>, PluginError> {
    let line =
        board_ops::repo::ensure_through(host, &LogicalPath::root(), remote).map_err(|error| {
            match error {
                board_ops::repo::EnsureError::Occupied { ref path, .. } => {
                    let mut fields = Map::new();
                    fields.insert("path".to_owned(), Value::from(path.as_str()));
                    fields.insert("code".to_owned(), Value::from(error.code().as_str()));
                    PluginError {
                        code: "github::repo::occupied".to_owned(),
                        message: error.to_string(),
                        fields,
                        hint: Some(format!(
                            "look at the file with `board get {path}`; if it is not needed, remove \
                         it with `board rm {path}` and run this again"
                        )),
                    }
                }
                error => PluginError::board_refused("github", "get", &error.refusal()),
            }
        })?;
    Ok(line.map(|line| serde_json::to_value(line).expect("a batch line is strings and a record")))
}
