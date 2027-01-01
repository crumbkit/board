use board_model::Code;

/// Codes the CLI's recovery and twin checks cannot provoke through the
/// `board` command line, why, and where each is tested instead. The checks
/// provoke every other code, from the seed board or another small fixture.
pub const NOT_REPRODUCED: [(Code, &str); 38] = [
    (
        Code::SchemaDiffers,
        "only a line of `put --batch` gives it, and the batch then refuses as a whole with \
         board::put::invalid; board-ops/src/put/tests/batch.rs pairs the line's code",
    ),
    (
        Code::AttachmentMissing,
        "the store must lose an object between the put and the fetch; \
         board-ops/src/attachment/tests.rs removes one",
    ),
    (
        Code::AttachmentMismatch,
        "the store must hold other bytes under the digest between the put and the fetch; \
         board-ops/src/attachment/tests.rs alters one",
    ),
    (
        Code::IndexFailed,
        "the index fails only when SQLite does, even in memory; \
         board-index/src/tests.rs maps SQLite's failures to it",
    ),
    (
        Code::PutNoIdentity,
        "whether git has an identity depends on the machine's configuration; \
         board-cli/tests/identity.rs runs board in a child process with an empty HOME",
    ),
    (
        Code::ConfigBoardTooOld,
        "the running Board must be older than the board's min_board; \
         board-ops/src/version/tests.rs names an older version",
    ),
    (
        Code::ConfigMinBoardUnreadable,
        "the board's min_board must be a value this Board cannot read, which a put refuses to write; \
         board-ops/src/version/tests.rs reads a key and a form it does not know",
    ),
    (
        Code::PluginSchemaNewer,
        "the board's schema must be stamped with a release newer than the running Board, and the \
         fixture's Board runs as the release the seed was built at; board-ops/src/call/tests.rs and \
         board-ops/src/enable/tests.rs stamp a newer release",
    ),
    (
        Code::PutHeadMoved,
        "HEAD must move in the middle of a put; \
         board-tree/src/tests/commits.rs moves it between staging and commit",
    ),
    (
        Code::PluginCodeExists,
        "Board must ship starlark code for a built-in plugin, and no built-in plugin does; \
         board-cli/src/tests/plugin_starlark.rs registers one and copies it twice",
    ),
    (
        Code::PutCredential,
        "the checks upload no attachment with a credential to a store; \
         board-ops/src/put/tests/credential.rs and board-cli/src/tests/credential.rs run gitleaks on attachment uploads",
    ),
    (
        Code::PutUnscanned,
        "the checks upload no attachment with gitleaks missing; \
         board-ops/src/put/tests/credential.rs and board-cli/src/tests/credential.rs refuse an attachment upload with gitleaks missing",
    ),
    (
        Code::SyncCredential,
        "the checks push no commit holding a credential; \
         board-ops/src/sync/tests/credential.rs and board-cli/src/tests/credential.rs run gitleaks before pushing",
    ),
    (
        Code::SyncUnscanned,
        "the checks run sync with gitleaks installed and a cache directory; \
         board-ops/src/sync/tests/credential.rs and board-cli/src/tests/credential.rs refuse a push with gitleaks missing",
    ),
    (
        Code::OutputUnheld,
        "it replaces a refusal's code that crumbkit cannot hold, and Board checks a plugin's code when the plugin refuses, so no test's command gives one; \
         board-cli/src/render/kit/tests.rs checks its spelling",
    ),
    (
        Code::PutNameTaken,
        "every name a put draws must be taken, and the CLI draws from the clock and a random source; \
         board-ops/src/put/tests/new.rs draws fixed names",
    ),
    (
        Code::RefsTargetChanged,
        "a target must change between the check and the read of its fields; \
         board-cli/src/tests/refs.rs changes one between two answers",
    ),
    (
        Code::SyncTimeout,
        "the CLI's 60-second git limit is too slow for a test; \
         board-tree/src/tests/syncing.rs uses a 5-second limit",
    ),
    (
        Code::SyncKept,
        "a file must be edited inside the sync's integrate step, between its check and its write; \
         board-ops/src/sync/tests.rs holds the write at an earlier file with a FIFO",
    ),
    (
        Code::SyncBusy,
        "a second sync must start while the first holds sync.lock; \
         board-ops/src/sync/tests.rs holds a fetch open",
    ),
    (
        Code::PluginTooLarge,
        "a built-in plugin's check must return more than 16 MiB of findings JSON; \
         board-ops/src/check/tests/plugins.rs checks findings past that bound",
    ),
    (
        Code::PluginAliasConflict,
        "two enabled built-in plugins must share an alias or clash with a built-in command, and \
         none of the shipped plugins do; board-ops/src/enable/tests.rs and \
         board-cli/src/tests/aliases.rs register conflicting built-in plugins",
    ),
    (Code::SyncOtherBranch, GUARDED),
    (Code::SyncStaged, GUARDED),
    (Code::SyncConflicted, GUARDED),
    (Code::SyncHeld, HELD),
    (
        Code::PluginFormerName,
        "a call prints it as a warning beside its output and refuses nothing; \
         board-cli/src/tests/aliases.rs runs a former name and the plugin's own name",
    ),
    (
        Code::CacheUnmarked,
        "a run prints it as a warning and refuses nothing; board-cli/src/tests.rs \
         runs ls under an unwritable cache root and a writable one",
    ),
    (
        Code::RmReferencedSoftly,
        "rm prints it as a warning as it removes, and refuses nothing; board-cli/src/tests/removing.rs \
         removes a record a Markdown link names and one nothing names",
    ),
    (
        Code::PluginRunHostData,
        "a run must be handed more than 32 MiB of records, too large a board for these checks; \
         board-plugin-runtime/src/serve/tests.rs lowers the limit and hands in data over it and within it",
    ),
    (
        Code::PluginCustomised,
        "a call of a built-in plugin prints it as a warning and refuses nothing; \
         board-cli/src/tests/plugin_starlark.rs ships a fixture's code and calls it beside a \
         remixed copy",
    ),
    (
        Code::PluginPrinted,
        "a run prints it as a warning beside its output and refuses nothing; \
         board-cli/src/tests/plugin_starlark.rs runs code that prints",
    ),
    (
        Code::PluginUndeclaredProgram,
        "only a shipped plugin's starlark code calling board.run gives it, and the binary ships no \
         plugin that declares programs; board-plugin-runtime/src/serve/tests/programs.rs passes a \
         value that is no declared program beside one that is",
    ),
    (
        Code::PluginProgramInput,
        "only a shipped plugin's starlark code calling board.run gives it, and the binary ships no \
         plugin that declares programs; board-cli/src/tests/plugin_starlark.rs fills a fixture \
         folder's placeholder with a value its pattern refuses beside one it admits",
    ),
    (
        Code::PluginProgramFailed,
        "a shipped plugin's starlark code gets it as board.run's error, which refuses nothing, and \
         the binary ships no plugin that declares programs; board-ops/src/starlark/programs.rs \
         gives it",
    ),
    (
        Code::PluginProgramTimeout,
        "a shipped plugin's starlark code gets it as board.run's error, which refuses nothing; \
         board-cli/src/tests/plugin_starlark.rs runs a fixture program past its timeout beside one \
         within it",
    ),
    (
        Code::PluginNeedsMissing,
        "plugin list and plugin enable print it as a warning and refuse nothing, and no plugin the \
         binary ships needs another; board-cli/src/tests/plugin_starlark.rs enables a fixture \
         folder before and after the plugin it needs",
    ),
    (
        Code::RmChanged,
        "files must be added beneath an rm -r directory between each of its 3 searches and the lock; \
         board-ops/src/put/tests/removing.rs adds one before every lock and one before the first",
    ),
];

/// Why the guarded sync's refusals are not provoked here.
const GUARDED: &str = "only `board sync --guarded`, which the autosync plugin runs, refuses with it; \
     board-cli/src/tests/sync.rs and board-tree/src/write/sync/guard/tests.rs pair it with a sync that is admitted";

/// Why a guard's held push is not provoked through any command.
const HELD: &str = "only a guarded sync whose guard holds the push refuses with it, and no command's guard does; \
     board-tree/src/write/sync/guard/tests.rs pairs it with a sync that is admitted";
