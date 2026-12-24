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
    allow: &[],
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
    allow: &[SAME_CODE_CHECK],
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
    allow: &[SAME_CODE_CHECK],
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
    allow: &[],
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
    allow: &[NEXT_STEP_PLUGIN_LIST],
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
    allow: &[],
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
    allow: &[NEXT_STEP_PLUGIN_LIST],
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
const OPT_OUTS: [Allow; 2] = [SAME_CODE_CHECK, NEXT_STEP_PLUGIN_LIST];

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
