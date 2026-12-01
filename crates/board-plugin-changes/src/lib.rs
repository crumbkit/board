//! The changes plugin built into Board (plugins/changes/README.md): it
//! walks one change to a mounted repository from its plan to its pull
//! request, gates each phase on the records the change references, keeps
//! work in progress under a soft limit, and ends a change when its pull
//! request closes. Tasks are written through the tasks plugin and rules read
//! through the rules plugin, each by a nested call.

mod amend;
mod approve;
mod ask;
mod board;
mod brief;
mod change;
mod diff;
mod fill;
mod flow;
mod gates;
mod lifecycle;
mod migrate;
mod open;
mod owed;
mod phases;
mod plan;
mod pr;
mod prototype;
mod ready;
mod records;
mod repo;
mod round;
mod rules;
mod run;
mod signed_rounds;
mod start;
mod stop;
mod surfaced;
mod sync;
mod tasks;
mod wip;

pub use change::attached;

use board_model::{CapabilityName, RecordType};
use board_ops::{Host, Plugin, PluginError};
use board_plugin::Manifest;
use board_plugin::shape::{Record, schema_of};
use schemars::JsonSchema;
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

use lifecycle::LifecycleRecord;
use records::{
    AttemptRecord, ChangeRecord, ChangeV1, ConformanceRecord, FixRecord, PlanRecord,
    PrototypeRecord, ReopenRecord, SettingsRecord, SignedRoundsRecord, StopRecord,
    UnderstandingRecord,
};

/// The plugin's name, which its codes start with.
const PLUGIN: &str = "changes";
/// The severities that shut the review gate, which the review plugin reads
/// too.
pub const BLOCKING: [&str; 2] = ["critical", "high"];
/// The record type of a change, which the review plugin reads too.
pub const CHANGE_TYPE: &str = "changes/change/v2";
/// The record type of a change written before flows, which every reader of
/// a change still reads and `migrate` rewrites as a v2.
pub const CHANGE_V1: &str = "changes/change/v1";
/// Both record types of a change.
pub const CHANGE_TYPES: [&str; 2] = [CHANGE_V1, CHANGE_TYPE];

#[derive(Clone, Copy, Debug)]
pub struct Changes;

/// Something a capability says of what it wrote without refusing it.
#[derive(Debug, serde::Serialize, JsonSchema)]
pub(crate) struct Warning {
    pub(crate) code: &'static str,
    pub(crate) detail: String,
}

/// How long a capability that calls the tasks plugin may run, in seconds:
/// the nested call syncs and pushes a notes repo.
const NESTED_TIMEOUT: u64 = 120;
/// How long `sync` may run, in seconds: it runs gh once for each open
/// change with a pull request, each for up to 20 seconds.
const SYNC_TIMEOUT: u64 = 600;
/// The variable that sets how many days a change stays active under the
/// WIP limit.
const ACTIVE_DAYS_ENV: [&str; 1] = [wip::ACTIVE_DAYS_VARIABLE];
/// The variables gh reads for its account and configuration.
const GH_ENV: [&str; 3] = ["GH_TOKEN", "GITHUB_TOKEN", "GH_CONFIG_DIR"];
/// The variables `advance` reads: the WIP limit's into build, and gh's
/// into done.
const ADVANCE_ENV: [&str; 4] = [wip::ACTIVE_DAYS_VARIABLE, GH_ENV[0], GH_ENV[1], GH_ENV[2]];

/// One capability: its name, what it does, the function that runs it, its
/// input and output schemas, its MCP hints (read-only, destructive,
/// idempotent, open-world), the variables it is given and how long it may
/// run.
struct Capability {
    name: &'static str,
    description: &'static str,
    run: fn(&dyn Host, &Value) -> Result<Value, PluginError>,
    input: fn() -> Value,
    output: fn() -> Value,
    hints: [bool; 4],
    env: &'static [&'static str],
    timeout: Option<u64>,
}

fn input<T: JsonSchema>() -> Value {
    schema_of::<T>(SchemaSettings::draft2020_12())
}

fn output<T: JsonSchema>() -> Value {
    schema_of::<T>(SchemaSettings::draft2020_12().for_serialize())
}

/// Every capability, in the order the manifest lists them. A capability
/// that rewrites a field of a change, or ends it, is destructive; one that
/// adds a task or reads GitHub reaches the open world.
const CAPABILITIES: [Capability; 27] = [
    Capability {
        name: "start",
        description: "Create a change in the first phase of its flow, its plan to fill in and, \
            unless one is named, its task; point the change at the stored version of its flow, \
            writing that version when the board lacks it; set its route from CODEOWNERS and \
            its check suite; record the open tasks, decisions and evals on the mount; and return \
            them with the repository's owners, contributing docs and obligations.",
        run: start::start,
        input: input::<start::Input>,
        output: output::<start::Output>,
        // A retry is refused once the change exists, but tasks.add may
        // already have added and pushed its task.
        hints: [false, false, false, true],
        env: &[],
        timeout: Some(NESTED_TIMEOUT),
    },
    Capability {
        name: "next",
        description: "The change's flow and phase, each check of its gate as pass or missing with \
            who can pass it and the remedy, whom it waits on, and what to do now. It first \
            records a route the change lacks from CODEOWNERS, and a head it lacks from the \
            caller's checkout of the mount on a branch of its own, and lists them in filled; it \
            writes nothing else. With `through`, a phase of the flow, `ahead` lists the checks of \
            each later phase up to it, each judged pass or missing where the plan or the change \
            record already settles it and later otherwise.",
        run: phases::next,
        input: input::<phases::NextInput>,
        output: output::<phases::Next>,
        hints: [true, false, true, false],
        env: &[],
        timeout: None,
    },
    Capability {
        name: "attach",
        description: "Add a reference to a record the change produced, which the plan the \
            change names keeps, or set its task, route, head commit, check suite, ticket or pull \
            request.",
        run: phases::attach,
        input: input::<phases::AttachInput>,
        output: output::<phases::AttachOutput>,
        hints: [false, true, true, false],
        env: &[],
        timeout: None,
    },
    Capability {
        name: "advance",
        description: concat!(
            "Move the change to the next phase of its flow when every check of its gate that \
            blocks passes; otherwise refuse and say what is missing and the remedy. Into build, \
            refuse when the active changes of its kind in build for its mount reach the WIP \
            limit, ",
            wip::default_wip_limit!(),
            " or the wip_limit of /settings/changes, unless over_limit gives a reason, which the change \
            records and the output warns about. Into done, a change that records a pull request \
            moves only once GitHub reports it merged, read with gh, and records its merge \
            commit. A change already done is left as it is and the call succeeds with outcome \
            already_done. When the last sync was before today, it first runs the sync for at \
            most 30 seconds, lists the changes that sync ended in synced, and warns when the \
            sync fails."
        ),
        run: phases::advance,
        input: input::<phases::AdvanceInput>,
        output: output::<phases::Advanced>,
        hints: [false, true, false, true],
        env: &ADVANCE_ENV,
        timeout: Some(NESTED_TIMEOUT),
    },
    Capability {
        name: "open",
        description: "The changes that are not done or dropped, with their flow, phase, route, task \
            and kind; by kind, every prototype with its question, state, verdict and branch; the \
            day of the last sync; and a warning while a done change still owes a check.",
        run: open::open,
        input: input::<open::Input>,
        output: output::<open::Output>,
        hints: [true, false, true, false],
        env: &[],
        timeout: None,
    },
    Capability {
        name: "owed",
        description: "Each change done in the last 14 days whose last phase has a check that does \
            not block and is missing, such as the owner's rechecks asked after the merge, with the \
            questions to ask again.",
        run: owed::owed,
        input: input::<owed::Input>,
        output: output::<owed::Output>,
        hints: [true, false, true, false],
        env: &[],
        timeout: None,
    },
    Capability {
        name: "ready",
        description: "The changes ready to land that wait only on the owner: each in its flow's \
            last phase with no missing check that blocks but the owner's, and a missing check of \
            the owner's or an open question whose blocks names it, and each done change that \
            `owed` lists with a check of the owner's; each with its pull request, the kind of \
            check it waits on, its open questions, the days since it was touched and why it is \
            failing: its newest CI run at its head failed, its head conflicts with the branch its \
            mount follows, or no attached review covers its head.",
        run: ready::ready,
        input: input::<ready::Input>,
        output: output::<ready::Output>,
        hints: [true, false, true, false],
        env: &[],
        timeout: None,
    },
    Capability {
        name: "ask",
        description: "File one question through plans.ask asking the owner to approve the change's \
            plan, its data understanding checks and its mockups, whose approving option names each, \
            and attach it to the change.",
        run: ask::ask,
        input: input::<ask::Input>,
        output: output::<ask::Output>,
        // A retry finds the same open question through plans.ask and
        // attaches it once.
        hints: [false, false, true, false],
        env: &[],
        timeout: Some(NESTED_TIMEOUT),
    },
    Capability {
        name: "pr",
        description: "Write pr.md in the change's directory, a pull request body that says what \
            changes, why, what the tests prove and do not prove, and the evidence, and return the \
            gh command that would use it.",
        run: pr::pr,
        input: input::<phases::PathInput>,
        output: output::<pr::Output>,
        hints: [false, true, true, false],
        env: &[],
        timeout: None,
    },
    Capability {
        name: "plan",
        description: "Write a plan for the change, the records it uses and the paths it will \
            edit, given as flags with uses and paths repeated once for each item, or as JSON on \
            stdin, which considered, owed and answers need, with considered the surfaced records \
            it does not build on and owed the obligations it leaves owed, refusing a build \
            change's plan without paths, a path outside the change's mount, a directory in uses, \
            a plan headed by another change's title and a plan over 6,000 words; it writes the \
            plan and warns of a plan over 3,000 words, used documents over 3,000 words in all, \
            a section a sections check of the flow requires and the text lacks, and a reference \
            that reaches nothing, which it leaves out; the new plan becomes the change's plan, \
            and a plan equal to the change's current one writes nothing and says unchanged.",
        run: plan::plan,
        input: input::<plan::Input>,
        output: output::<plan::Output>,
        // Each plan is a new record, and earlier plans stay.
        hints: [false, false, false, false],
        env: &[],
        timeout: None,
    },
    Capability {
        name: "lifecycle",
        description: "Write the change's states, events, owners and crash points, given as JSON \
            on stdin since external is a list: the Markdown text and the record beside it, and \
            point the change's plan at them. Refuses text over 1,500 words, a doc outside the \
            change's mount or that is a pattern, and a change with no plan; a second call replaces \
            the first.",
        run: lifecycle::lifecycle,
        input: input::<lifecycle::Input>,
        output: output::<lifecycle::Output>,
        hints: [false, true, true, false],
        env: &[],
        timeout: None,
    },
    Capability {
        name: "brief",
        description: "What an agent needs to start: the change's plan, its lifecycle text, any \
            warning, a one-line summary of each rule on its paths, one line per record it uses, the next step and the command \
            that lists the repository's rules, in at most 600 words.",
        run: brief::brief,
        input: input::<phases::PathInput>,
        output: output::<brief::Output>,
        hints: [true, false, true, false],
        env: &[],
        timeout: None,
    },
    Capability {
        name: "prototype",
        description: concat!(
            "Start a prototype that answers one question: add its task under a parent, \
            write its change in build on branch proto/<name>, and return its brief. It never \
            lands. Refused when the active prototypes exploring for its mount reach the WIP \
            limit, ",
            wip::default_wip_limit!(),
            " or the wip_limit of /settings/changes, unless over_limit gives a reason."
        ),
        run: prototype::prototype,
        input: input::<prototype::Input>,
        output: output::<prototype::Output>,
        hints: [false, false, false, true],
        env: &ACTIVE_DAYS_ENV,
        timeout: Some(NESTED_TIMEOUT),
    },
    Capability {
        name: "verdict",
        description: "Record what a prototype found in one sentence, and the artifact version it \
            means, which ends it and its task: done when settled, dropped when abandoned.",
        run: prototype::verdict,
        input: input::<prototype::VerdictInput>,
        output: output::<prototype::VerdictOutput>,
        hints: [false, true, false, true],
        env: &[],
        timeout: Some(NESTED_TIMEOUT),
    },
    Capability {
        name: "pause",
        description: "Move a change in build to paused, which frees its place under the WIP \
            limit.",
        run: phases::pause,
        input: input::<phases::PathInput>,
        output: output::<phases::Moved>,
        hints: [false, true, false, false],
        env: &[],
        timeout: None,
    },
    Capability {
        name: "resume",
        description: concat!(
            "Move a paused change back to build, refused when the active changes of its kind in \
            build for its mount reach the WIP limit, ",
            wip::default_wip_limit!(),
            " or the wip_limit of /settings/changes, unless over_limit gives a reason."
        ),
        run: phases::resume,
        input: input::<phases::AdvanceInput>,
        output: output::<phases::Moved>,
        hints: [false, true, false, false],
        env: &ACTIVE_DAYS_ENV,
        timeout: None,
    },
    Capability {
        name: "reopen",
        description: concat!(
            "Move a change back to the build phase of its flow for a fix round, such as \
            from review, and record why. Refused when its flow has no build phase before where \
            it stands, and when the active changes of its kind in build for its mount reach the \
            WIP limit, ",
            wip::default_wip_limit!(),
            " or the wip_limit of /settings/changes, unless over_limit gives a reason."
        ),
        run: phases::reopen,
        input: input::<phases::ReopenInput>,
        output: output::<phases::Moved>,
        hints: [false, true, false, false],
        env: &ACTIVE_DAYS_ENV,
        timeout: None,
    },
    Capability {
        name: "reflow",
        description: "Move the change to the current version of the flow named, writing that \
            version when the board lacks it, refused when that flow has no phase where the change \
            stands.",
        run: phases::reflow,
        input: input::<phases::ReflowInput>,
        output: output::<phases::Reflowed>,
        hints: [false, true, true, false],
        env: &[],
        timeout: None,
    },
    Capability {
        name: "sync",
        description: "Read each open change's GitHub pull request with gh and end the change when \
            it closed: done, with its merge commit, when it merged and no attached task is open, \
            else dropped with the reason. List the changes with no pull request and what to do \
            with each. dry_run writes nothing; otherwise every move and the day of the sync are \
            written in one commit, or nothing when gh fails.",
        run: sync::sync,
        input: input::<sync::Input>,
        output: output::<sync::Output>,
        // A second sync against the same pull requests moves nothing more.
        hints: [false, true, true, true],
        env: &GH_ENV,
        timeout: Some(SYNC_TIMEOUT),
    },
    Capability {
        name: "drop",
        description: "End a change that is not done or dropped in dropped, recording the reason, \
            and name its task.",
        run: sync::drop,
        input: input::<sync::DropInput>,
        output: output::<sync::DropOutput>,
        hints: [false, true, false, false],
        env: &[],
        timeout: None,
    },
    Capability {
        name: "migrate",
        description: "Rewrite each changes/change/v1 as a changes/change/v2 that references the \
            stored version of the development flow, a prototype's with none; for one written before the split of \
            changes/change/v1, a prototype's fields move to changes/prototype/v1, the records a \
            change lists move to the plan it names, a pull request's URL becomes a github/pull/v2 \
            record through github.ref, and the sync stamp moves to Board's cache. flows also \
            replaces each change's own copy of its flow with a reference to the flow's stored \
            version, and rewrites each run that names its flow by name. plans moves each open \
            change's Considered and Obligations left owed sections from its plan's text to the \
            plan's considered and owed fields, in a new snapshot. apply writes every line \
            in one commit with a Board-Bulk trailer; without it nothing is written.",
        run: migrate::migrate,
        input: input::<migrate::Input>,
        output: output::<migrate::Output>,
        // Each pull request it records is written once; a second run finds
        // nothing to rewrite.
        hints: [false, true, true, true],
        env: &[],
        timeout: Some(SYNC_TIMEOUT),
    },
    Capability {
        name: "run",
        description: "Start a change, or resume one, set where its run stops (the flow's stop, \
            or through or until a phase) and build its run brief: each phase's instruction up to \
            the stop, the stop's rule, the surfaced records and the rules on its paths. inline \
            returns the brief and starts nothing; otherwise the agent BOARD_AGENT names, else \
            agent in the known boards file, runs on it in a worktree for the change, and run \
            records the run and why it stopped. sandbox starts the change in a throwaway copy \
            of the board and its repository, runs the agent there with its own home, and copies \
            the run and stop records back under the change it is a dry run for.",
        run: run::run,
        input: input::<run::Input>,
        output: output::<run::Output>,
        hints: [false, true, false, true],
        env: &run::ENV,
        timeout: Some(run::TIMEOUT),
    },
    Capability {
        name: "stop",
        description: "Record why a run of the change stopped: reached, waiting, refused, budget \
            or error, with the phase, the blocking checks missing there, the question it left \
            for the owner and a one-line summary.",
        run: stop::stop,
        input: input::<stop::Input>,
        output: output::<stop::Output>,
        // Each stop is a new record.
        hints: [false, false, false, false],
        env: &[],
        timeout: None,
    },
    Capability {
        name: "approve",
        description: "Ask the owner to approve the change's current plan with Touch ID, once an \
            attached answer chose an option, in its attached question, that names the change. \
            Writes only the pending effect in the personal board, and returns its id and whether \
            the owner has approved, refused or not yet answered. The owner-approval check counts \
            the signed approval.",
        run: approve::approve,
        input: input::<phases::PathInput>,
        output: output::<approve::Output>,
        hints: [false, false, true, false],
        env: &[],
        timeout: None,
    },
    Capability {
        name: "round",
        description: "Ask the owner to sign, with one Touch ID, a round of at most 20 answers \
            and decisions, given as records, each a path in this board or through its mounts. \
            Each item names the board that holds the record, its path there, its type, the \
            SHA-256 of its canonical JSON and one line the owner reads; the same list asks with \
            the same effect id. On a board whose signed rounds are on, owner checks count an \
            answer or a decision only when an approved round names it with its current content, \
            or a signed approve followed it. A record whose board is off is listed in \
            not_required and asks nothing. Writes only the pending effect in the personal \
            board, and refuses a record it cannot read, one that is not an answer or a \
            decision, an empty list and more than 20. unsigned lists the attached answers and \
            decisions of this board's open changes that no signature covers, none when the \
            board is off, and writes nothing.",
        run: round::round,
        input: input::<round::Input>,
        output: output::<round::Output>,
        hints: [false, false, true, false],
        env: &[],
        timeout: None,
    },
    Capability {
        name: "signed-rounds",
        description: "Say whether this board's owner checks need signed approval rounds, and \
            why; off when /settings/signed-rounds holds nothing. With state, ask the owner's \
            Touch ID to turn them on or off, showing the changes/signed-rounds/v1 it would write, \
            and write it once the owner approves; a rerun after the answer finds the same effect. \
            The board is on while the record says on or the owner's newest approval, by its set, \
            says on, so only a newer approved off turns it off. Writes only the pending effect in \
            the personal board until the owner approves.",
        run: signed_rounds::signed_rounds,
        input: input::<signed_rounds::Input>,
        output: output::<signed_rounds::Output>,
        hints: [false, false, true, false],
        env: &[],
        timeout: None,
    },
    Capability {
        name: "plan-amend",
        description: "Write a new plan version that only adds text under the headings What the \
            tests prove and What the tests do not prove of the change's current plan, paths to its \
            paths, or both. An added test, doc or CHANGELOG path keeps the owner's approval of an \
            earlier revision, and any other added path lapses it; the output's warnings name the \
            paths added. It takes no owed entries, which still need the owner's resend with plan. \
            It copies the plan's other text, uses, paths, considered, owed, answers, lifecycle and \
            records unchanged, writes a changes/amendment/v1 naming the headings it filled, which \
            next and the pull request body list, and refuses an input that adds nothing, a path \
            outside the change's mount, a heading that already holds text and a text over 3,000 \
            words.",
        run: amend::plan_amend,
        input: input::<amend::Input>,
        output: output::<amend::Output>,
        // Each amendment is a new plan record, and earlier plans stay.
        hints: [false, false, false, false],
        env: &[],
        timeout: None,
    },
];

impl Plugin for Changes {
    fn manifest(&self) -> Manifest {
        Manifest::built_in(manifest()).expect(
            "the manifest is built from constants and its inputs' schemas; a test parses it",
        )
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        let settings = SchemaSettings::draft2020_12;
        let typed = |name: &str, schema: Value| {
            (
                name.parse()
                    .expect("TYPE is a record type; a test parses it"),
                schema,
            )
        };
        vec![
            typed(ChangeRecord::TYPE, schema_of::<ChangeRecord>(settings())),
            typed(ChangeV1::TYPE, schema_of::<ChangeV1>(settings())),
            typed(PlanRecord::TYPE, schema_of::<PlanRecord>(settings())),
            typed(
                LifecycleRecord::TYPE,
                schema_of::<LifecycleRecord>(settings()),
            ),
            typed(
                ConformanceRecord::TYPE,
                schema_of::<ConformanceRecord>(settings()),
            ),
            typed(FixRecord::TYPE, schema_of::<FixRecord>(settings())),
            typed(
                UnderstandingRecord::TYPE,
                schema_of::<UnderstandingRecord>(settings()),
            ),
            typed(
                PrototypeRecord::TYPE,
                schema_of::<PrototypeRecord>(settings()),
            ),
            typed(flow::Flow::TYPE, schema_of::<flow::Flow>(settings())),
            typed(AttemptRecord::TYPE, schema_of::<AttemptRecord>(settings())),
            typed(StopRecord::TYPE, schema_of::<StopRecord>(settings())),
            typed(
                SettingsRecord::TYPE,
                schema_of::<SettingsRecord>(settings()),
            ),
            typed(
                SignedRoundsRecord::TYPE,
                schema_of::<SignedRoundsRecord>(settings()),
            ),
            typed(ReopenRecord::TYPE, schema_of::<ReopenRecord>(settings())),
            typed(
                amend::AmendmentRecord::TYPE,
                schema_of::<amend::AmendmentRecord>(settings()),
            ),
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
            return Err(refusal(
                "changes::call::unknown_capability",
                format!(
                    "changes offers no capability {capability}; it offers {}",
                    names.join(", ")
                ),
                [],
            ));
        };
        (offered.run)(host, &input)
    }
}

fn manifest() -> Value {
    let capabilities: Vec<Value> = (CAPABILITIES.iter())
        .map(|offered| {
            let [read_only, destructive, idempotent, open_world] = offered.hints;
            let mut tool = json!({
                "name": offered.name,
                "description": offered.description,
                "inputSchema": (offered.input)(),
                "outputSchema": (offered.output)(),
                "annotations": {
                    "readOnlyHint": read_only,
                    "destructiveHint": destructive,
                    "idempotentHint": idempotent,
                    "openWorldHint": open_world,
                },
                "_meta": {},
            });
            if !offered.env.is_empty() {
                tool["env"] = json!(offered.env);
            }
            if let Some(timeout) = offered.timeout {
                tool["timeout"] = json!(timeout);
            }
            // The capabilities `board where change` and `board where plan` name.
            let writes = match offered.name {
                "start" => Some(ChangeRecord::TYPE),
                "plan" => Some(PlanRecord::TYPE),
                _ => None,
            };
            if let Some(writes) = writes {
                tool["_meta"][board_plugin::WRITES] = json!([writes]);
            }
            tool
        })
        .collect();
    json!({
        "$type": "board/plugin-manifest/v1",
        "name": PLUGIN,
        "version": "0.1.0",
        // SKILL.md's description, the callout an agent sees first.
        "description": "Walks one change to a repository from its plan to its pull request and \
            gathers every record it produces. Use it to start, resume or list work on a \
            repository the board mounts.",
        "metadata": {"area": "delivery"},
        "types": [
            amend::AmendmentRecord::TYPE,
            AttemptRecord::TYPE,
            ChangeV1::TYPE,
            ChangeRecord::TYPE,
            ConformanceRecord::TYPE,
            FixRecord::TYPE,
            flow::Flow::TYPE,
            LifecycleRecord::TYPE,
            PlanRecord::TYPE,
            PrototypeRecord::TYPE,
            ReopenRecord::TYPE,
            SettingsRecord::TYPE,
            SignedRoundsRecord::TYPE,
            StopRecord::TYPE,
            UnderstandingRecord::TYPE,
        ],
        "capabilities": capabilities,
    })
}

/// A refusal of the plugin's own, with `fields`.
pub(crate) fn refusal<const N: usize>(
    code: &str,
    message: String,
    fields: [(&str, Value); N],
) -> PluginError {
    PluginError {
        code: code.to_owned(),
        message,
        fields: (fields.into_iter())
            .map(|(name, value)| (name.to_owned(), value))
            .collect::<Map<_, _>>(),
        hint: None,
    }
}

/// `value` as JSON, for an output built from strings, numbers and lists.
pub(crate) fn to_value(value: impl serde::Serialize) -> Value {
    serde_json::to_value(value).expect("the output is plain strings, numbers and lists")
}

#[cfg(test)]
mod tests;
