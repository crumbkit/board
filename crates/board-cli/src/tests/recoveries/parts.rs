//! The starts of the recovery check, in groups that build their own boards,
//! and the parts that the hint walk, the twins and the outcomes run one test
//! each for, so that no test runs every start. A part names the codes its
//! chains meet and the opt-outs they use, because crumbkit-test refuses a
//! code a step meets that the list lacks, and an opt-out that excuses
//! nothing.

use super::*;

/// Declares `Group`, one variant for each function that adds starts, its
/// `ALL` list and the `match` that runs a group, so that a group cannot be
/// left out of `ALL`.
macro_rules! groups {
    ($($group:ident => $add:expr,)*) => {
        /// A function that adds starts or twins, each on boards of its own.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(super) enum Group {
            $($group,)*
        }

        impl Group {
            pub(super) const ALL: &[Self] = &[$(Self::$group,)*];

            fn add(self, starts: &mut Starts) {
                match self {
                    $(Self::$group => $add(starts),)*
                }
            }
        }
    };
}

groups! {
    EarlierDegradedChecks => |starts| degraded_checks(starts, false),
    EarlierDegradedReads => |starts| degraded_reads(starts, false),
    LaterDegradedChecks => |starts| degraded_checks(starts, true),
    LaterDegradedReads => |starts| degraded_reads(starts, true),
    Refusals => |starts| on_a_seed(starts, refusals),
    RefusedPuts => |starts| on_a_seed(starts, refused_puts),
    Writing => |starts| on_a_seed(starts, writing),
    Unopened => unopened,
    CallingPlugins => calling_plugins,
    InstalledAgain => installed_again,
    Aliasing => aliasing,
    EnablingPlugins => enabling_plugins,
    Apart => apart,
    ThroughMounts => through_mounts,
    AtCommits => at_commits,
    KnownBoards => known_boards,
    Uris => uris,
    Syncing => syncing,
    InstallingSkills => installing_skills,
    AddingRepositories => adding_repositories,
    ForeignRefs => foreign_refs,
    BoardIds => board_ids,
    StarlarkPlugins => starlark::starlark_plugins,
}

/// Some groups, run by one test of each check: their golden files sit in
/// the folder `name`, and their chains meet exactly `codes` and use exactly
/// the opt-outs `allow`.
pub(super) struct Part {
    pub(super) name: &'static str,
    groups: &'static [Group],
    codes: &'static [Code],
    pub(super) allow: &'static [Allow],
}

impl Part {
    /// The starts, or the twins, of the part's groups.
    pub(super) fn starts(&self, twins: bool) -> Starts {
        let mut starts = Starts::new(twins);
        for group in self.groups {
            group.add(&mut starts);
        }
        starts
    }

    /// The codes the part's chains meet, as crumbkit's.
    pub(super) fn codes(&self) -> Vec<crumbkit::Code<'static>> {
        self.codes.iter().copied().map(crumbkit_code).collect()
    }

    /// The folder of the part's golden files.
    pub(super) fn goldens(&self) -> String {
        format!("{GOLDENS}/{}", self.name)
    }
}

pub(super) const EARLIER_DEGRADED_ENTRIES: Part = Part {
    name: "earlier_degraded_entries",
    groups: &[Group::EarlierDegradedChecks, Group::EarlierDegradedReads],
    codes: &[
        Code::ConfigInvalid,
        Code::FrontmatterParse,
        Code::FrontmatterUnsupported,
        Code::JsonDuplicateKey,
        Code::JsonLossyNumber,
        Code::JsonMergeConflict,
        Code::JsonNotUtf8,
        Code::JsonParse,
        Code::MarkdownMergeConflict,
        Code::MountCommitMissing,
        Code::MountCycle,
        Code::MountInvalid,
        Code::PathCaseCollision,
        Code::RefDangling,
        Code::RepoUnreadable,
        Code::ResolveCycle,
        Code::ResolveTooManyHops,
        Code::SchemaInvalid,
    ],
    allow: &[UNFIELDED_CHECK, UNFIELDED_GET, UNFIELDED_LS, UNFIELDED_REFS],
};

pub(super) const LATER_DEGRADED_ENTRIES: Part = Part {
    name: "later_degraded_entries",
    groups: &[Group::LaterDegradedChecks, Group::LaterDegradedReads],
    codes: &[
        Code::JsonParse,
        Code::MountCommitMissing,
        Code::MountFollowMissing,
        Code::MountRemoteUnsupported,
        Code::MountRepoMissing,
        Code::PathShadowed,
        Code::PluginBadManifest,
        Code::RecordBadType,
        Code::RecordInvalid,
        Code::RecordUnknownType,
        Code::RefDangling,
        Code::RefMalformed,
        Code::RefThroughMount,
        Code::RefUnreadable,
        Code::RefWrongType,
        Code::RepoDuplicateRemote,
        Code::RepoInvalid,
        Code::RepoPathMismatch,
        Code::RepoSubmodule,
        Code::RepoUnreadable,
        Code::SchemaInvalid,
        Code::SymlinkDangling,
        Code::SymlinkLoop,
        Code::SymlinkOutside,
    ],
    allow: &[
        SAME_CODE_CHECK,
        UNFIELDED_CHECK,
        UNFIELDED_LS,
        UNFIELDED_REFS,
    ],
};

pub(super) const REFUSALS_ON_THE_SEED: Part = Part {
    name: "refusals_on_the_seed",
    groups: &[Group::Refusals, Group::RefusedPuts],
    codes: &[
        Code::CliUsage,
        Code::JsonParse,
        Code::MountFollowMissing,
        Code::OutputOverBudget,
        Code::PathCaseCollision,
        Code::PathMalformed,
        Code::PathNotFound,
        Code::PutInvalid,
        Code::PutNotAFile,
        Code::PutNul,
        Code::PutSymlink,
        Code::QueryInvalid,
        Code::QueryTimeout,
        Code::RecordInvalid,
        Code::RecordNotARecord,
        Code::RecordUnknownType,
        Code::RefDangling,
        Code::RefMalformed,
        Code::RepoUnreadable,
        Code::ResolveCycle,
        Code::ResolveTooManyHops,
        Code::SchemaInvalid,
        Code::SettingsFromPlugin,
    ],
    allow: &[
        SAME_CODE_CHECK,
        UNFIELDED_GET,
        UNFIELDED_PUT,
        UNFIELDED_QUERY,
    ],
};

pub(super) const WRITES_AND_OTHER_BOARDS: Part = Part {
    name: "writes_and_other_boards",
    groups: &[
        Group::Writing,
        Group::Unopened,
        Group::Apart,
        Group::ThroughMounts,
        Group::AtCommits,
    ],
    codes: &[
        Code::CommitNotFound,
        Code::ConfigInvalid,
        Code::ConfigNotFound,
        Code::JsonTooLarge,
        Code::MountCommitMissing,
        Code::MountNotAncestor,
        Code::MountStale,
        Code::PathNotFound,
        Code::PutBulkReason,
        Code::PutFailed,
        Code::PutFolderUnfilled,
        Code::PutLocked,
        Code::PutNoFolder,
        Code::PutNotAFolder,
        Code::PutStale,
        Code::PutThroughMount,
        Code::PutUnchecked,
        Code::PutVarUnused,
        Code::RmDirectory,
        Code::RmReferenced,
    ],
    allow: &[
        UNFIELDED_CHECK,
        UNFIELDED_GET,
        UNFIELDED_INIT,
        UNFIELDED_PUT,
        UNFIELDED_RM,
    ],
};

pub(super) const PLUGIN_CALLS: Part = Part {
    name: "plugin_calls",
    groups: &[
        Group::CallingPlugins,
        Group::InstalledAgain,
        Group::Aliasing,
        Group::EnablingPlugins,
    ],
    codes: &[
        Code::PluginAliasConflict,
        Code::PluginAmbiguous,
        Code::PluginBadInput,
        Code::PluginBadManifest,
        Code::PluginBadOutput,
        Code::PluginDuplicate,
        Code::PluginFailed,
        Code::PluginNoCapability,
        Code::PluginNotEnabled,
        Code::PluginNotInstalled,
        Code::PluginNotStarted,
        Code::PluginSchemaDiffers,
        Code::PluginSchemaMissing,
        Code::PluginTooDeep,
        Code::PluginTooLarge,
    ],
    allow: &[NEXT_STEP_PLUGIN_LIST, UNFIELDED_CALL],
};

pub(super) const KNOWN_BOARDS_AND_SYNCS: Part = Part {
    name: "known_boards_and_syncs",
    groups: &[
        Group::KnownBoards,
        Group::Uris,
        Group::Syncing,
        Group::InstallingSkills,
        Group::AddingRepositories,
        Group::ForeignRefs,
        Group::BoardIds,
    ],
    codes: &[
        Code::ConfigAmbiguous,
        Code::ConfigBoardIdChanged,
        Code::ConfigNotFound,
        Code::ConfigPersonalElsewhere,
        Code::ForeignFolder,
        Code::ForeignNotFound,
        Code::ForeignTaken,
        Code::ForeignUnnamedBoard,
        Code::MountNoRemote,
        Code::PutThroughMount,
        Code::RepoLocalRemote,
        Code::RepoTooLong,
        Code::SkillsNotBoard,
        Code::SkillsWriteFailed,
        Code::SyncEdited,
        Code::SyncFailed,
        Code::SyncGaveUp,
        Code::SyncMerging,
        Code::SyncNoBranch,
        Code::SyncNoRemote,
        Code::SyncRewound,
        Code::SyncShallow,
        Code::UriAmbiguous,
        Code::UriInvalid,
        Code::UriNotFound,
        Code::UriReadOnly,
    ],
    allow: &[
        UNFIELDED_CHECK,
        UNFIELDED_FOREIGN_ADD,
        UNFIELDED_GET,
        UNFIELDED_INIT,
        UNFIELDED_REPO_ADD,
        UNFIELDED_RM,
        UNFIELDED_SYNC,
    ],
};

pub(super) const STARLARK_PLUGINS: Part = Part {
    name: "starlark_plugins",
    groups: &[Group::StarlarkPlugins],
    codes: &[
        Code::PluginCodeInvalid,
        Code::PluginCodeMissing,
        Code::PluginProtected,
        Code::PluginRunDeadline,
        Code::PluginRunDepth,
        Code::PluginRunFailed,
        Code::PluginRunMemory,
        Code::PluginRunOutput,
        Code::PluginRunWrites,
        Code::PluginUndeclaredWrite,
    ],
    allow: &[
        NEXT_STEP_PLUGIN_LIST,
        UNFIELDED_PLUGIN_CHECK,
        UNFIELDED_PLUGIN_RUN,
    ],
};

/// Every part, each run by one test of the hint walk, the twins and the
/// outcomes.
pub(super) const PARTS: [Part; 7] = [
    EARLIER_DEGRADED_ENTRIES,
    LATER_DEGRADED_ENTRIES,
    REFUSALS_ON_THE_SEED,
    WRITES_AND_OTHER_BOARDS,
    PLUGIN_CALLS,
    KNOWN_BOARDS_AND_SYNCS,
    STARLARK_PLUGINS,
];

/// The opt-outs the parts choose from.
const OPT_OUTS: [Allow; 16] = [
    SAME_CODE_CHECK,
    NEXT_STEP_PLUGIN_LIST,
    UNFIELDED_CHECK,
    UNFIELDED_GET,
    UNFIELDED_LS,
    UNFIELDED_REFS,
    UNFIELDED_PUT,
    UNFIELDED_RM,
    UNFIELDED_INIT,
    UNFIELDED_SYNC,
    UNFIELDED_QUERY,
    UNFIELDED_CALL,
    UNFIELDED_PLUGIN_CHECK,
    UNFIELDED_PLUGIN_RUN,
    UNFIELDED_FOREIGN_ADD,
    UNFIELDED_REPO_ADD,
];

/// The opt-outs from crumbkit's message-value rule, one for each command
/// whose failures still print a value that no field carries. Each reason
/// names those codes and the task that gives each value a field; crumbkit
/// fails the check on an opt-out that excuses nothing, so each one goes when
/// its command's last value has a field.
const UNFIELDED_CHECK: Allow = Allow::new(
    Rule::MessageValue,
    "check",
    "board::config::ambiguous, board::config::invalid, board::config::not_found, board::mount::invalid, board::mount::repo_missing and board::repo::unreadable print a value that no field carries yet; the task \"Board error fields carry every value its messages print\" gives each one a field",
);
const UNFIELDED_GET: Allow = Allow::new(
    Rule::MessageValue,
    "get",
    "board::cli::usage, board::commit::not_found, board::mount::invalid, board::repo::unreadable and board::uri::ambiguous print a value that no field carries yet; the task \"Board error fields carry every value its messages print\" gives each one a field",
);
const UNFIELDED_LS: Allow = Allow::new(
    Rule::MessageValue,
    "ls",
    "board::mount::invalid, board::mount::repo_missing and board::repo::unreadable print a value that no field carries yet; the task \"Board error fields carry every value its messages print\" gives each one a field",
);
const UNFIELDED_REFS: Allow = Allow::new(
    Rule::MessageValue,
    "refs",
    "board::mount::invalid, board::mount::repo_missing and board::repo::unreadable print a value that no field carries yet; the task \"Board error fields carry every value its messages print\" gives each one a field",
);
const UNFIELDED_PUT: Allow = Allow::new(
    Rule::MessageValue,
    "put",
    "board::mount::not_ancestor, board::mount::stale, board::path::malformed, board::put::bulk_reason, board::put::folder_unfilled, board::put::not_a_file, board::put::through_mount, board::put::var_unused and board::ref::dangling print a value that no field carries yet; the task \"Board error fields carry every value its messages print\" gives each one a field",
);
const UNFIELDED_RM: Allow = Allow::new(
    Rule::MessageValue,
    "rm",
    "board::put::through_mount and board::rm::referenced print a value that no field carries yet; the task \"Board error fields carry every value its messages print\" gives each one a field",
);
const UNFIELDED_INIT: Allow = Allow::new(
    Rule::MessageValue,
    "init",
    "board::config::invalid, board::config::not_found, board::config::personal_elsewhere and board::put::failed print a value that no field carries yet; the task \"Board error fields carry every value its messages print\" gives each one a field",
);
const UNFIELDED_SYNC: Allow = Allow::new(
    Rule::MessageValue,
    "sync",
    "board::sync::edited prints a value that no field carries yet; the task \"Board error fields carry every value its messages print\" gives each one a field",
);
const UNFIELDED_QUERY: Allow = Allow::new(
    Rule::MessageValue,
    "query",
    "board::query::invalid prints a value that no field carries yet; the task \"Board error fields carry every value its messages print\" gives each one a field",
);
const UNFIELDED_CALL: Allow = Allow::new(
    Rule::MessageValue,
    "call",
    "board::plugin::duplicate and board::plugin::schema_differs print a value that no field carries yet; the task \"Board error fields carry every value its messages print\" gives each one a field",
);
const UNFIELDED_PLUGIN_CHECK: Allow = Allow::new(
    Rule::MessageValue,
    "plugin check",
    "board::plugin::code_invalid and board::plugin::code_missing print a value that no field carries yet; the task \"Board error fields carry every value its messages print\" gives each one a field",
);
const UNFIELDED_PLUGIN_RUN: Allow = Allow::new(
    Rule::MessageValue,
    "plugin run",
    "board::plugin::protected and board::plugin::undeclared_write print a value that no field carries yet; the task \"Board error fields carry every value its messages print\" gives each one a field",
);
const UNFIELDED_FOREIGN_ADD: Allow = Allow::new(
    Rule::MessageValue,
    "foreign add",
    "board::foreign::folder, board::foreign::not_found, board::foreign::taken and board::foreign::unnamed_board print a value that no field carries yet; the task \"Board error fields carry every value its messages print\" gives each one a field",
);
const UNFIELDED_REPO_ADD: Allow = Allow::new(
    Rule::MessageValue,
    "repo add",
    "board::mount::no_remote, board::repo::local_remote and board::repo::too_long print a value that no field carries yet; the task \"Board error fields carry every value its messages print\" gives each one a field",
);

#[test]
fn the_parts_run_every_group_once_and_meet_every_code_a_test_can_provoke() {
    for group in Group::ALL {
        let parts: Vec<&str> = (PARTS.iter())
            .filter(|part| part.groups.contains(group))
            .map(|part| part.name)
            .collect();
        assert_eq!(parts.len(), 1, "{group:?} is in the parts {parts:?}");
    }
    let names: BTreeSet<&str> = PARTS.iter().map(|part| part.name).collect();
    assert_eq!(names.len(), PARTS.len(), "two parts share a name");
    let met: BTreeSet<&str> = (PARTS.iter())
        .flat_map(|part| part.codes)
        .map(|code| code.as_str())
        .collect();
    let unmet: BTreeSet<&str> = NOT_REPRODUCED
        .iter()
        .map(|(code, _)| code.as_str())
        .collect();
    let both: Vec<&&str> = met.intersection(&unmet).collect();
    assert!(
        both.is_empty(),
        "a part meets codes that NOT_REPRODUCED lists: {both:?}"
    );
    let all: BTreeSet<&str> = Code::ALL.iter().map(|code| code.as_str()).collect();
    let covered: BTreeSet<&str> = met.union(&unmet).copied().collect();
    let missing: Vec<&&str> = all.difference(&covered).collect();
    assert!(
        missing.is_empty(),
        "no part meets these codes, and NOT_REPRODUCED does not list them: {missing:?}"
    );
    for allow in OPT_OUTS {
        let allow = format!("{allow:?}");
        let used =
            (PARTS.iter()).any(|part| part.allow.iter().any(|own| format!("{own:?}") == allow));
        assert!(used, "no part uses the opt-out {allow}");
    }
}
