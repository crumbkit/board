use board_model::Code;

const PUT: &str = "put refuses a write with it; check writes nothing";
const PLUGIN: &str = "a plugin command gives it; check runs no plugin";
const STARLARK: &str =
    "a `board plugin` command or a plugin's starlark code gives it; check runs no starlark code";
const QUERY: &str = "query gives it; check runs no query";
const SKILLS: &str = "skills install and list give it; check reads no skills directory";
const SETTINGS: &str = "put gives it for a plugin's write; check writes nothing";
const SYNC: &str = "sync gives it; check reads no remote";
const URI: &str = "a command given a board:// URI gives it; an entry is named by its path";

/// Codes `check` never gives an entry, and why. The seed board has an
/// exhibit for every other code, so a new code needs one or a line here.
pub const NOT_CHECKED: [(Code, &str); 113] = [
    (Code::ConfigBoardIdChanged, PUT),
    (
        Code::RepoLocalRemote,
        "only repo add gives it, to a remote that names a local path; a record's remote is checked as board::repo::invalid",
    ),
    (
        Code::RepoTooLong,
        "only repo add gives it, before any write; a record's path is checked as board::path::malformed",
    ),
    (
        Code::MountNoRemote,
        "only repo add --from gives it, to a clone with no origin; check reads no clone's origin",
    ),
    (
        Code::ForeignNotFound,
        "only foreign add gives it, before any write; a reference to nothing is checked as board::ref::dangling",
    ),
    (
        Code::ForeignFolder,
        "only foreign add gives it, before any write; check reads no foreign ref's target",
    ),
    (
        Code::ForeignUnnamedBoard,
        "only foreign add gives it, to a board with no id and no origin; check names no board by URI",
    ),
    (
        Code::ForeignTaken,
        "only foreign add gives it, before any write; a foreign ref is checked by its schema alone",
    ),
    (
        Code::CommitNotFound,
        "get --at and log give it to a commit id the board's repository does not hold; check reads the working tree",
    ),
    (
        Code::AttachmentMissing,
        "only get --fetch gives it; check reads the attachment record and never the store",
    ),
    (
        Code::AttachmentMismatch,
        "only get --fetch gives it; check reads the attachment record and never the store",
    ),
    (
        Code::OutputOverBudget,
        "a run gives it once its output reaches the budget; check's listing is cut to fit instead",
    ),
    (
        Code::RefsTargetChanged,
        "only refs --field gives it, to a target whose file changed after the check",
    ),
    (
        Code::RecordNotARecord,
        "get gives it to a directory, and put to a path that is not a record file",
    ),
    (
        Code::ConfigNotFound,
        "a board without its configuration does not open, so it has no entries",
    ),
    (
        Code::ConfigAmbiguous,
        "a board that cannot be chosen does not open, so it has no entries",
    ),
    (
        Code::ConfigPersonalElsewhere,
        "only init --personal gives it, reading the known boards file; check reads the board",
    ),
    (
        Code::ConfigBoardTooOld,
        "a write and a sync give it; a check reads the board and writes nothing",
    ),
    (
        Code::ConfigMinBoardUnreadable,
        "a write and a sync give it; a check reads the board and writes nothing",
    ),
    (
        Code::PathNotFound,
        "a command gives it to a path that names nothing; an entry names itself",
    ),
    (
        Code::MountFollowMissing,
        "mount update reads the followed ref; check reads the pinned commit",
    ),
    (
        Code::IndexFailed,
        "it fails the whole command, never one entry",
    ),
    (
        Code::CacheUnmarked,
        "a run warns with it beside its report; it is never an entry's",
    ),
    (Code::QueryInvalid, QUERY),
    (Code::QueryTimeout, QUERY),
    (Code::SyncNoRemote, SYNC),
    (Code::SyncFailed, SYNC),
    (Code::SyncEdited, SYNC),
    (Code::SyncKept, SYNC),
    (Code::SyncBusy, SYNC),
    (Code::SyncGaveUp, SYNC),
    (Code::SyncTimeout, SYNC),
    (Code::SyncRewound, SYNC),
    (Code::SyncShallow, SYNC),
    (Code::SyncMerging, SYNC),
    (Code::SyncNoBranch, SYNC),
    (Code::SyncOtherBranch, SYNC),
    (Code::SyncStaged, SYNC),
    (Code::SyncConflicted, SYNC),
    (Code::SyncHeld, SYNC),
    (
        Code::SchemaDiffers,
        "put --batch refuses a schema line with it; check compiles each schema alone",
    ),
    (Code::PutStale, PUT),
    (Code::PutCredential, PUT),
    (Code::PutUnscanned, PUT),
    (Code::PutLocked, PUT),
    (Code::PutThroughMount, PUT),
    (Code::MountNotAncestor, PUT),
    (Code::MountStale, PUT),
    (Code::PutSymlink, PUT),
    (Code::PutInvalid, PUT),
    (Code::PutNotAFile, PUT),
    (Code::PutNul, PUT),
    (Code::PutNoIdentity, PUT),
    (Code::PutNotAFolder, PUT),
    (Code::PutNameTaken, PUT),
    (Code::PutNoFolder, PUT),
    (Code::PutFolderUnfilled, PUT),
    (Code::PutVarUnused, PUT),
    (Code::PutBulkReason, PUT),
    (Code::PutUnchecked, PUT),
    (
        Code::RmDirectory,
        "rm refuses a directory with it; check removes nothing",
    ),
    (
        Code::RmReferenced,
        "rm refuses to remove a record that a typed reference names with it; check removes nothing",
    ),
    (
        Code::RmReferencedSoftly,
        "rm warns with it as it removes a record that a link or a surfaced list names; check removes nothing",
    ),
    (
        Code::RmChanged,
        "rm refuses with it when files keep changing while it searches for referrers; check removes nothing",
    ),
    (Code::SettingsFromPlugin, SETTINGS),
    (Code::PutHeadMoved, PUT),
    (Code::PutFailed, PUT),
    (Code::PluginNotInstalled, PLUGIN),
    (Code::PluginNoCapability, PLUGIN),
    (Code::PluginNotEnabled, PLUGIN),
    (Code::PluginSchemaMissing, PLUGIN),
    (Code::PluginSchemaDiffers, PLUGIN),
    (Code::PluginSchemaNewer, PLUGIN),
    (Code::PluginAmbiguous, PLUGIN),
    (Code::PluginDuplicate, PLUGIN),
    (Code::PluginAliasConflict, PLUGIN),
    (Code::PluginFormerName, PLUGIN),
    (Code::PluginBadInput, PLUGIN),
    (Code::PluginBadOutput, PLUGIN),
    (Code::PluginFailed, PLUGIN),
    (Code::PluginNotStarted, PLUGIN),
    (Code::PluginTimeout, PLUGIN),
    (Code::PluginTooLarge, PLUGIN),
    (Code::PluginTooDeep, PLUGIN),
    (Code::PluginCodeInvalid, STARLARK),
    (Code::PluginCodeMissing, STARLARK),
    (Code::PluginCodeExists, STARLARK),
    (Code::PluginRunMemory, STARLARK),
    (Code::PluginRunDeadline, STARLARK),
    (Code::PluginRunFailed, STARLARK),
    (Code::PluginRunOutput, STARLARK),
    (Code::PluginRunHostData, STARLARK),
    (Code::PluginRunWrites, STARLARK),
    (Code::PluginRunDepth, STARLARK),
    (Code::PluginProtected, STARLARK),
    (Code::PluginUndeclaredWrite, STARLARK),
    (Code::PluginPrinted, STARLARK),
    (Code::PluginCustomised, STARLARK),
    (Code::PluginUndeclaredProgram, STARLARK),
    (Code::PluginProgramInput, STARLARK),
    (Code::PluginProgramFailed, STARLARK),
    (Code::PluginProgramTimeout, STARLARK),
    (Code::PluginNeedsMissing, STARLARK),
    (
        Code::CheckPluginNotRun,
        "check prints it as a warning about an installed plugin, never as an entry's code",
    ),
    (
        Code::CliUsage,
        "the command line is refused before any board is read",
    ),
    (
        Code::RunUnshown,
        "a failed run prints it in place of its output; an entry is never a run's output",
    ),
    (
        Code::OutputUnheld,
        "the CLI prints it in place of a refusal's malformed code; an entry's code is always a Board code",
    ),
    (Code::SkillsNotBoard, SKILLS),
    (Code::SkillsWriteFailed, SKILLS),
    (Code::UriNotFound, URI),
    (Code::UriAmbiguous, URI),
    (Code::UriInvalid, URI),
    (Code::UriReadOnly, URI),
];
