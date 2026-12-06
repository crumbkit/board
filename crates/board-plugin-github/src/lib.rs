//! The github plugin built into Board (plugins/github/README.md). Each
//! capability is listed once in `CAPABILITIES`; every call to GitHub goes
//! through `gh`, and every git command through `git`.

mod aimed;
mod attach;
mod ci;
mod gh;
mod git;
mod merge;
mod migrate;
mod objects;
pub mod records;
mod reference;
mod release;
mod remote;
mod repin;
mod send;
mod tag;

use board_model::{CapabilityName, RecordType};
use board_ops::{Host, Plugin, PluginError};
use board_plugin::Manifest;
use board_plugin::shape::{Record, schema_of};
use schemars::JsonSchema;
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

use records::{IssueRecord, IssueRecordV1, PullRecord, PullRecordV1};

#[derive(Clone, Copy, Debug)]
pub struct Github;

impl Plugin for Github {
    fn manifest(&self) -> Manifest {
        Manifest::built_in(manifest()).expect(
            "the manifest is built from constants and its inputs' schemas; a test parses it",
        )
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        let settings = SchemaSettings::draft2020_12;
        let typed = |record_type: &str, schema: Value| {
            let record_type = (record_type.parse())
                .expect("each record struct's TYPE is a record type; a test parses it");
            (record_type, schema)
        };
        vec![
            typed(PullRecord::TYPE, schema_of::<PullRecord>(settings())),
            typed(IssueRecord::TYPE, schema_of::<IssueRecord>(settings())),
            typed(PullRecordV1::TYPE, schema_of::<PullRecordV1>(settings())),
            typed(IssueRecordV1::TYPE, schema_of::<IssueRecordV1>(settings())),
        ]
    }

    fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError> {
        let found = (CAPABILITIES.iter()).find(|offered| offered.name == capability.as_str());
        let Some(offered) = found else {
            let names: Vec<&str> = CAPABILITIES.iter().map(|offered| offered.name).collect();
            return Err(PluginError {
                code: "github::call::unknown_capability".to_owned(),
                message: format!(
                    "github offers no capability {capability}; it offers {}",
                    names.join(", ")
                ),
                fields: Map::new(),
                hint: None,
            });
        };
        (offered.run)(host, &input)
    }
}

/// What a sending action passes on: gh's variables, and the ssh agent git
/// pushes through.
const SEND_ENV: [&str; 4] = ["GH_TOKEN", "GITHUB_TOKEN", "GH_CONFIG_DIR", "SSH_AUTH_SOCK"];
/// How long a sending action may run, in seconds: a push and gh.
const SEND_TIMEOUT: u64 = 600;
/// How long `release-create` may run, in seconds: the uploads.
const RELEASE_TIMEOUT: u64 = 3600;

/// Shell-quotes `text` for a command a message names.
pub(crate) fn quoted(text: &impl std::fmt::Display) -> String {
    format!("'{}'", text.to_string().replace('\'', r"'\''"))
}

/// One capability: its name, what it does, the function that runs it, its
/// input and output schemas, what it does to what is there, whether it
/// reaches beyond the checkout and the boards, the variables it is given
/// and how long it may run.
struct Capability {
    name: &'static str,
    description: &'static str,
    run: fn(&dyn Host, &Value) -> Result<Value, PluginError>,
    input: fn() -> Value,
    output: fn() -> Value,
    effect: Effect,
    open_world: bool,
    env: &'static [&'static str],
    timeout: Option<u64>,
}

/// What a capability does to what is there, as MCP's read-only,
/// destructive and idempotent hints say it.
#[derive(Clone, Copy)]
enum Effect {
    /// It only adds, and a repeat adds nothing more.
    AddsOnce,
    /// It may overwrite what is there, and a repeat may change it again.
    OverwritesEachTime,
}

impl Effect {
    /// The MCP annotations it stands for, with `openWorldHint`.
    fn annotations(self, open_world: bool) -> Value {
        let [read_only, destructive, idempotent] = match self {
            Self::AddsOnce => [false, false, true],
            Self::OverwritesEachTime => [false, true, false],
        };
        json!({
            "readOnlyHint": read_only,
            "destructiveHint": destructive,
            "idempotentHint": idempotent,
            "openWorldHint": open_world,
        })
    }
}

fn input<T: JsonSchema>() -> Value {
    schema_of::<T>(SchemaSettings::draft2020_12())
}

fn output<T: JsonSchema>() -> Value {
    schema_of::<T>(SchemaSettings::draft2020_12().for_serialize())
}

/// Every capability, in the order the manifest lists them.
const CAPABILITIES: [Capability; 11] = [
    Capability {
        name: "ref",
        description: "Write the record of a pull request or issue, asking gh which it is and its \
            title, or report the record already there without asking.",
        run: reference::reference,
        input: input::<reference::Input>,
        output: output::<reference::Output>,
        effect: Effect::AddsOnce,
        open_world: true,
        env: &gh::ENV,
        timeout: None,
    },
    Capability {
        name: "push",
        description: "Push the branch checked out to origin.",
        run: send::push,
        input: input::<send::PushInput>,
        output: output::<send::Pushed>,
        effect: Effect::OverwritesEachTime,
        open_world: true,
        env: &SEND_ENV,
        timeout: Some(SEND_TIMEOUT),
    },
    Capability {
        name: "pr-create",
        description: "Push the branch checked out and open a pull request from it, write the \
            pull request's record and attach it to its change.",
        run: send::pr_create,
        input: input::<send::PrCreateInput>,
        output: output::<send::Opened>,
        effect: Effect::OverwritesEachTime,
        open_world: true,
        env: &SEND_ENV,
        timeout: Some(SEND_TIMEOUT),
    },
    Capability {
        name: "pr-edit",
        description: "Change a pull request's title or body.",
        run: send::pr_edit,
        input: input::<send::PrEditInput>,
        output: output::<send::Delivered>,
        effect: Effect::OverwritesEachTime,
        open_world: true,
        env: &SEND_ENV,
        timeout: Some(SEND_TIMEOUT),
    },
    Capability {
        name: "comment",
        description: "Comment on a pull request or issue.",
        run: send::comment,
        input: input::<send::CommentInput>,
        output: output::<send::Delivered>,
        effect: Effect::OverwritesEachTime,
        open_world: true,
        env: &SEND_ENV,
        timeout: Some(SEND_TIMEOUT),
    },
    Capability {
        name: "issue-create",
        description: "Open an issue and write the issue's record.",
        run: send::issue_create,
        input: input::<send::IssueCreateInput>,
        output: output::<send::Filed>,
        effect: Effect::OverwritesEachTime,
        open_world: true,
        env: &SEND_ENV,
        timeout: Some(SEND_TIMEOUT),
    },
    Capability {
        name: "tag",
        description: "Create a new annotated tag on GitHub at a commit on the default branch; \
            refuse a tag that exists, which it never moves or deletes.",
        run: tag::tag,
        input: input::<tag::TagInput>,
        output: output::<tag::Tagged>,
        effect: Effect::OverwritesEachTime,
        open_world: true,
        env: &SEND_ENV,
        timeout: Some(SEND_TIMEOUT),
    },
    Capability {
        name: "release-create",
        description: "Publish a GitHub release of a tag GitHub has, with every file in a directory \
            as an asset; it drafts the release, uploads the files, then publishes it, and a rerun \
            resumes the draft.",
        run: release::release_create,
        input: input::<release::ReleaseCreateInput>,
        output: output::<release::Released>,
        effect: Effect::OverwritesEachTime,
        open_world: true,
        env: &SEND_ENV,
        timeout: Some(RELEASE_TIMEOUT),
    },
    Capability {
        name: "merge",
        description: "Squash-merge a pull request at its head commit, once the change it lands \
            passes its land gate, then move the change to its next phase and its repository's \
            mount to the merged commit.",
        run: merge::merge,
        input: input::<merge::MergeInput>,
        output: output::<merge::MergeOutput>,
        effect: Effect::OverwritesEachTime,
        open_world: true,
        env: &SEND_ENV,
        timeout: Some(SEND_TIMEOUT),
    },
    Capability {
        name: "ci",
        description: "Read the check runs, check suites and commit statuses GitHub reports for a \
            change's head and, when every one passed, write a run of the change's suite and \
            attach the run to the change; refuse and write nothing while one is pending, after \
            one failed, or when no check run succeeded.",
        run: ci::ci,
        input: input::<ci::CiInput>,
        output: output::<ci::CiOutput>,
        effect: Effect::AddsOnce,
        open_world: true,
        env: &gh::ENV,
        timeout: None,
    },
    Capability {
        name: "migrate",
        description: "List each github/pull/v1 and github/issue/v1 record and the v2 record and \
            repository record that replace it; with --apply, rewrite them at the same paths and \
            write the missing repository records, one commit per type.",
        run: migrate::migrate,
        input: input::<migrate::Input>,
        output: output::<migrate::Output>,
        effect: Effect::AddsOnce,
        open_world: false,
        env: &[],
        timeout: None,
    },
];

fn manifest() -> Value {
    let capabilities: Vec<Value> = (CAPABILITIES.iter())
        .map(|offered| {
            let mut tool = json!({
                "name": offered.name,
                "description": offered.description,
                "inputSchema": (offered.input)(),
                "outputSchema": (offered.output)(),
                "annotations": offered.effect.annotations(offered.open_world),
                "_meta": {},
            });
            if !offered.env.is_empty() {
                tool["env"] = json!(offered.env);
            }
            if let Some(timeout) = offered.timeout {
                tool["timeout"] = json!(timeout);
            }
            tool
        })
        .collect();
    json!({
        "$type": "board/plugin-manifest/v1",
        "name": "github",
        "version": "0.1.0",
        // SKILL.md's description, the callout an agent sees first.
        "description": "Records GitHub pull requests and issues, and sends pushes, pull requests, \
            comments, issues, tags, releases and merges once their gates pass. Use it in place of \
            git push and gh for sending.",
        "metadata": {"area": "delivery"},
        "types": [PullRecord::TYPE, IssueRecord::TYPE, PullRecordV1::TYPE, IssueRecordV1::TYPE],
        "capabilities": capabilities,
    })
}

#[cfg(test)]
mod tests;
