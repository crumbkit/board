//! What to try next after each code (STANDARDS.md 25). The generic match
//! has no wildcard, so a new code does not compile until it has a hint.

use crate::{Code, Fields, Found, Known, LogicalPath, MAX_SYMLINKS};

mod removing;
use removing::removing;

impl Code {
    /// What to try next after an error with this code that names `fields`:
    /// with the values it names filled in where they are known, else the
    /// generic hint.
    pub fn hint(self, fields: &Fields) -> String {
        filled(self, fields).unwrap_or_else(|| generic(self).to_owned())
    }

    /// What to try next when the file at fault is in the board mounted at
    /// `mount`, which Board cannot write: where the hint names a file, it
    /// sends the fix to that board's repository.
    pub fn hint_in_mount(self, fields: &Fields, mount: &LogicalPath) -> String {
        mounted(self, fields, mount).unwrap_or_else(|| self.hint(fields))
    }
}

/// The hint for a path that names nothing: the entries nearest it in its
/// deepest ancestor that resolves, when any is near, else that ancestor's
/// listing.
fn not_found(fields: &Fields) -> Option<String> {
    let ancestor = fields.ancestor.as_ref()?;
    Some(if fields.nearest.is_empty() {
        format!("run `board ls {ancestor}` to see what is there; paths leave out `.json`")
    } else {
        format!(
            "nearest entries in {ancestor}: {}; run `board ls {ancestor}` for all",
            fields.nearest.join(", ")
        )
    })
}

/// The hint for a mount at `path` that `board mount update` can mend.
fn updating(code: Code, path: &LogicalPath) -> String {
    let update = format!("`board mount update {path}`");
    match code {
        Code::MountCommitMissing => {
            format!("fetch the commit into the mounted repository, or run {update}")
        }
        Code::MountNotAncestor => {
            format!("run {update} to pin the mount to the mounted HEAD, then put again")
        }
        Code::MountStale => format!(
            "commit or discard the change in the mounted repository, run {update}, then read the record again and reapply your change"
        ),
        _ => format!(
            "write in the mounted repository and run {update}; a put writes through one mount whose board commits its puts and whose HEAD is on the branch the mount follows"
        ),
    }
}

/// The hint for `code` with the values in `fields` when the file at fault
/// is in the board mounted at `mount`, if it differs from the root board's.
fn mounted(code: Code, fields: &Fields, mount: &LogicalPath) -> Option<String> {
    let repository = format!("in the repository of the board mounted at {mount}");
    let schema = fields.schema.as_ref();
    Some(match code {
        Code::MountCommitMissing => format!(
            "the mount at {} is {repository}, which Board cannot write; fetch the commit \
             into the repository the mount names, or update the mount there",
            fields.path.as_ref()?
        ),
        Code::MountCycle => format!(
            "the mount at {} is {repository}, which Board cannot write; remove the mount \
             there, or mount a board that does not mount this one",
            fields.path.as_ref()?
        ),
        Code::RecordUnknownType => format!(
            "add the type's schema at `{}` {repository}, or fix `$type` there",
            schema?
        ),
        Code::SchemaInvalid => format!(
            "fix the schema at `{}` {repository}; `board check {mount}/.board/types` says what failed",
            schema?
        ),
        Code::RefDangling => format!(
            "{} is {repository}, which Board cannot write; there, {}, then run `board mount update {mount}`",
            fields.path.as_ref()?,
            match fields.pointer.as_ref() {
                Some(pointer) => format!(
                    "create what the reference at `{pointer}` names, or change the reference"
                ),
                None => "create the file the link names, or change the link's `path`".to_owned(),
            }
        ),
        Code::JsonParse
        | Code::JsonMergeConflict
        | Code::JsonDuplicateKey
        | Code::JsonNotUtf8
        | Code::JsonLossyNumber
        | Code::FrontmatterParse
        | Code::FrontmatterUnsupported => format!(
            "{} is {repository}, which Board cannot write; fix the file there as the message says, then run `board mount update {mount}`",
            fields.path.as_ref()?
        ),
        Code::SymlinkOutside | Code::SymlinkLoop | Code::SymlinkDangling => format!(
            "{} is {repository}, which Board cannot write; there, {}, then run `board mount update {mount}`",
            fields.path.as_ref()?,
            symlink(code, fields)?
        ),
        _ => return None,
    })
}

/// The hint for `code` with the values in `fields`, when it names one and
/// `fields` holds it. A command it names in backticks must parse as it is.
fn filled(code: Code, fields: &Fields) -> Option<String> {
    let path = fields.path.as_ref();
    let pointer = fields
        .pointer
        .as_ref()
        .filter(|pointer| !pointer.is_empty());
    Some(match code {
        Code::JsonMergeConflict => format!(
            "resolve the git merge conflict in the file, then run `board check {}`",
            path?
        ),
        Code::RecordUnknownType => format!(
            "add the type's schema at `{}`, or fix `$type`",
            fields.schema.as_ref()?
        ),
        Code::RepoUnreadable => format!(
            "check that `{}` can be read, then run the command again",
            fields.schema.as_ref()?
        ),
        Code::SchemaInvalid => format!(
            "fix the schema at `{}` so it compiles as JSON Schema 2020-12; `board check /.board/types` says what failed",
            fields.schema.as_ref()?
        ),
        Code::RecordInvalid => match fields.record_type.as_ref().filter(|kind| kind.is_known()) {
            Some(kind) => format!(
                "fix the value the message names; {kind} is Board's own type, checked with no schema in `.board/types/`, and docs/architecture/writes/effects.md lists its fields"
            ),
            None => format!(
                "change the value at `{}` so the record satisfies its schema in `.board/types/`",
                pointer?
            ),
        },
        Code::RmDirectory | Code::RmReferenced => removing(code, path?),
        Code::RecordNotARecord => format!(
            "only a record is put without `--file`, and nothing is put beneath a file; `board ls {}` shows what is there",
            path?
        ),
        Code::PutNotAFolder => format!(
            "add the trailing slash: `board put --new {}/`",
            path?.as_str().trim_end_matches('/')
        ),
        Code::PutNameTaken => format!(
            "run the put again, which draws new names; `board ls {}` lists the names taken",
            path?
        ),
        Code::PutFolderUnfilled => format!("add `--var {}=<value>`", fields.var.as_ref()?),
        Code::PutVarUnused => format!(
            "drop `--var {}`; the message names the folder's placeholders",
            fields.var.as_ref()?
        ),
        Code::RefMalformed => format!(
            "change the reference at `{}` to a logical path that starts with `/`, such as `/projects/p`",
            pointer?
        ),
        Code::PathCaseCollision => format!(
            "move any files in `{}` beneath the spelling the message names, then write there",
            fields.directory.as_ref()?
        ),
        Code::PathMalformed => format!(
            "the logical path beneath `{}` would be over {} bytes; write to a path with fewer or shorter segments, or link to a shallower target",
            fields.directory.as_ref()?,
            crate::MAX_PATH_BYTES
        ),
        Code::PathNotFound => not_found(fields)?,
        Code::RefDangling => dangling(fields)?,
        Code::RefUnreadable => format!(
            "the record is not known to be broken; Board could not read {}, which it references; run `board check {0}`, whose hint says how to make it readable, then check the record again; do not delete the record",
            path?
        ),
        Code::SymlinkOutside | Code::SymlinkLoop | Code::SymlinkDangling => symlink(code, fields)?,
        Code::MountCommitMissing
        | Code::PutThroughMount
        | Code::MountNotAncestor
        | Code::MountStale => updating(code, path?),
        Code::PutInvalid | Code::PutStale if !fields.refusals.is_empty() => BATCH.to_owned(),
        Code::PutStale => match (path?, fields.found?) {
            (path, Found::Blob(blob)) => format!(
                "read the record again with `board get {path}`, reapply your change, and put it with `board put {path} --expect {blob}`"
            ),
            (path, Found::Nothing) => format!(
                "nothing is at {path}; put it as a new file with `board put {path} --expect none`"
            ),
        },
        Code::AttachmentMissing | Code::AttachmentMismatch => reattach(path?),
        Code::PluginNotEnabled
        | Code::PluginSchemaDiffers
        | Code::PluginSchemaNewer
        | Code::PluginAmbiguous
        | Code::PluginDuplicate
        | Code::PluginNoCapability
        | Code::PluginBadInput => plugin(code, fields)?,
        Code::QueryInvalid => query(fields.known.as_ref()?),
        Code::SettingsAsked | Code::SettingsRefused => {
            return effect(code, fields.effect.as_ref()?);
        }
        Code::UiSlotInvalid | Code::UiSlotMismatch => return ui(code, fields, pointer),
        _ => return identified(code, fields).or_else(|| at_offset(code, fields)),
    })
}

/// The hint for an `id` code that names the path or the target at fault.
fn identified(code: Code, fields: &Fields) -> Option<String> {
    Some(match code {
        Code::IdMissing => format!(
            "`board get {} --json` prints the record; put its `record` back at that path, which gives it an id in this board",
            fields.path.as_ref()?
        ),
        Code::IdDuplicate => format!(
            "`board log {}` shows when this path took the id; keep the id at the path that held it first, and at each other path remove the copy and put its record again without `$id`, which gives it a new id",
            fields.path.as_ref()?
        ),
        Code::IdChanged => format!(
            "leave `$id` out, or send the id `board get {}` prints as `id`; a record's id never changes",
            fields.path.as_ref()?
        ),
        Code::IdTaken => format!(
            "leave `$id` out to give the record a new id, or remove {} in the same `board put --batch`, which moves the record. Until share finds an earlier copy by its id, a renamed record is shared again only after the earlier copy is removed",
            fields.target.as_ref()?
        ),
        _ => return None,
    })
}

/// The hint for a `plugin` code that names the plugin.
fn plugin(code: Code, fields: &Fields) -> Option<String> {
    let plugin = fields.plugin.as_ref()?;
    let capability = || fields.capability.as_ref();
    Some(match code {
        Code::PluginNotEnabled => format!(
            "run `board plugin enable {plugin}`, which writes the schemas the plugin ships and adds it to `plugins` in `.board/board.json`"
        ),
        Code::PluginSchemaDiffers => format!(
            "run `board upgrade apply`, which enables every plugin whose schemas the board holds older once each machine's Board allows it; `board plugin enable {plugin}` replaces this one plugin's copy"
        ),
        Code::PluginSchemaNewer => format!(
            "a newer Board wrote the board's copy of the {plugin} plugin's schema; run `board upgrade check`, which prints the step that installs it"
        ),
        Code::PluginAmbiguous => format!(
            "name the plugin as well, as in `board call {plugin}.{0}`; `board plugin find --capability {0}` lists the plugins that offer it",
            capability()?
        ),
        Code::PluginDuplicate => format!(
            "remove the installed copy, the directory `$XDG_DATA_HOME/board/plugins/{plugin}`; this Board has the plugin built in"
        ),
        // `runs run` and `runs record` are guesses at writing a suite run,
        // which is a record put like any other.
        Code::PluginNoCapability
            if plugin.as_str() == "runs"
                && matches!(capability()?.as_str(), "run" | "record") =>
        {
            "the runs plugin reads suite runs and does not write them. Write the run as a `runs/run/v1` on stdin to `board put --new --var suite=<name>`, which prints its path, then attach it to its change with `board changes attach --path /changes/<name> --ref <path>`".to_owned()
        }
        Code::PluginBadInput => format!(
            "give the input as the flags that `board call {plugin}.{0} -h` lists, or as JSON on stdin that matches the capability's `inputSchema`; `board plugin find --capability {0} --json` shows the schema",
            capability()?
        ),
        _ => return None,
    })
}

/// The hint for a `settings` code that names the pending effect `id`.
fn effect(code: Code, id: &String) -> Option<String> {
    Some(match code {
        Code::SettingsAsked => format!(
            "the owner answers outside the plugin with `board answer {id} approve`, which asks for Touch ID, or `board answer {id} refuse`; then decide again"
        ),
        Code::SettingsRefused => format!(
            "the owner refused pending effect {id}; outside the plugin, `board answer {id} approve` replaces that answer"
        ),
        _ => return None,
    })
}

/// The hint for a `ui` code with the values in `fields`, when it names one
/// and `fields` holds it; `pointer` is the slot's place in the binding.
fn ui(code: Code, fields: &Fields, pointer: Option<&String>) -> Option<String> {
    Some(match code {
        Code::UiSlotInvalid => format!(
            "change the binding at `{}` so the slot holds `ref` or `data` that satisfies its kind; `board ui kinds --long --json` shows each kind's schema",
            pointer?
        ),
        Code::UiSlotMismatch => format!(
            "fill exactly the slots the view `{0}` names, each with `ref` or `data`; `board get {0}` shows its slots",
            fields.target.as_ref()?
        ),
        _ => return None,
    })
}

/// The hint for `code` when `fields` names a byte offset into the input.
fn at_offset(code: Code, fields: &Fields) -> Option<String> {
    let offset = fields.offset?;
    match code {
        Code::PutNul => Some(format!(
            "remove the NUL byte at byte offset {offset} and put the text again"
        )),
        _ => None,
    }
}

/// What to do about an attachment at `path` whose bytes the store has lost
/// or altered.
fn reattach(path: &LogicalPath) -> String {
    format!(
        "put the file again with `board put {path} --file`, which uploads it under its digest and rewrites the record"
    )
}

/// What to do about a reference at `pointer` in the record at `path` that
/// leads nowhere, or, without a pointer, a link at `path` that does.
fn dangling(fields: &Fields) -> Option<String> {
    let path = fields.path.as_ref()?;
    let pointer = fields
        .pointer
        .as_ref()
        .filter(|pointer| !pointer.is_empty());
    Some(match pointer {
        Some(pointer) => format!(
            "create what the reference at `{pointer}` names, or change the reference; `board refs {path}` lists its references"
        ),
        None => format!(
            "create the file the link at {path} names, or change the link's `path`; `board ls {}` shows the link",
            path.parent()
        ),
    })
}

/// What to do about a symlink whose text is `fields.target` and that
/// `code` says Board cannot follow to a file.
fn symlink(code: Code, fields: &Fields) -> Option<String> {
    let target = fields.target.as_ref()?;
    Some(match code {
        Code::SymlinkOutside => format!(
            "the symlink names `{target}`, which starts at `/` or leaves the repository; make it a relative path to a file inside the repository, or replace the symlink with the file"
        ),
        Code::SymlinkLoop => format!(
            "the symlinks from `{target}` lead back to each other or pass through more than {MAX_SYMLINKS} symlinks; make the chain end at a file"
        ),
        Code::SymlinkDangling => format!(
            "no file the board holds is at `{target}`, which the symlink names (a file git ignores or one in `.git` is not held); create or track the file there, or change the symlink to name a file the board holds"
        ),
        _ => return None,
    })
}

/// What to do about a query that names a table or column `known` lacks.
fn query(known: &Known) -> String {
    match known {
        Known::Tables(tables) => format!(
            "the tables and views are {}; `board query --help` describes them",
            tables.join(", ")
        ),
        Known::Columns(tables) if tables.is_empty() => "run `board query \"SELECT name, sql FROM sqlite_master\"` for every table and its columns".to_owned(),
        Known::Columns(tables) => {
            let tables: Vec<String> = tables
                .iter()
                .map(|(table, columns)| format!("{table}: {}", columns.join(", ")))
                .collect();
            format!("the columns are {}", tables.join("; "))
        }
    }
}

/// What to do about a refused batch, whatever refused its lines.
const BATCH: &str = "fix each line listed, then send the whole batch again; nothing was written";

/// The hint for `code` alone. A command it names in backticks, with
/// `<path>`, `<name>`, `<command>` or `<plugin>.<capability>` filled in,
/// must parse.
#[expect(
    clippy::too_many_lines,
    reason = "one arm per code reads better than a table split across functions"
)]
fn generic(code: Code) -> &'static str {
    match code {
        Code::JsonParse => "fix the JSON syntax at the line and column the message gives",
        Code::JsonMergeConflict => {
            "resolve the git merge conflict in the file, then run `board check <path>`"
        }
        Code::JsonDuplicateKey => {
            "remove the repeated key; Board refuses JSON that names a key twice in one object"
        }
        Code::JsonTooLarge => {
            "Board reads at most 16 MiB of a file; split a record into records that reference each other"
        }
        Code::JsonNotUtf8 => "save the file as UTF-8",
        Code::JsonLossyNumber => {
            "write the number as a string; it does not fit a 64-bit integer or a double exactly"
        }
        Code::FrontmatterParse => {
            "fix the YAML between the `---` lines at the line the message gives; each key appears once in a mapping"
        }
        Code::FrontmatterUnsupported => {
            "write the value as JSON could hold it: no anchors, aliases or tags, string keys, and a number that is too big or not finite quoted as a string"
        }
        Code::RecordBadType => {
            "set `$type` to `<namespace>/<kind>/v<n>` in lowercase, such as `lr/task/v1`"
        }
        Code::RecordUnknownType => {
            "add the type's schema at `.board/types/<namespace>/<kind>/v<n>.schema.json`, or fix `$type`"
        }
        Code::RecordInvalid => {
            "change the record to satisfy its schema in `.board/types/`; a refused `board put` names the field that fails"
        }
        Code::RecordNotARecord => {
            "only a record is put without `--file`, and nothing is put beneath a file; `board get <path>` prints any file's bytes, and `board ls <path>` shows what is there"
        }
        Code::IdMalformed => {
            "leave `$id` out, and Board keeps the record's stored id or gives a new record one; an id is 26 lowercase Crockford base32 characters, the first 0 to 7"
        }
        Code::IdMissing => {
            "put the record again, without `$id`, which gives it an id in this board"
        }
        Code::IdDuplicate => {
            "keep the id at the path that held it first, which board log shows; at each other path, remove the copy and put its record again without `$id`, which gives it a new id"
        }
        Code::IdChanged => {
            "leave `$id` out, or send the id the record holds, which `board get <path>` prints as `id`; a record's id never changes"
        }
        Code::IdTaken => {
            "leave `$id` out to give the record a new id, or remove the path that holds the id in the same `board put --batch`, which moves the record; board id find, given the id, names that path. Until share finds an earlier copy by its id, a renamed record is shared again only after the earlier copy is removed"
        }
        Code::IdExhausted => "run the put again, which draws new ids",
        Code::ConfigNotFound => {
            "a board needs `.board/board.json` at its repository root, spelled exactly so; in a git repository, `board init` makes it a board; outside one, run `git init` first; for a board elsewhere, run `board -C <dir> check`"
        }
        Code::ConfigInvalid => {
            "`.board/board.json` holds `$type` `board/config/v1`, and may hold `commit_on_put` (true or false), `min_board` (a version such as \"0.4.0\", a UTC timestamp such as \"2026-11-13T10:00:00Z\", or an object with `version` and `built`), `plugins` (distinct plugin names) and `store` (a `backend` and a `location`), nothing else"
        }
        Code::ConfigBoardTooOld => {
            "reads still work; `board upgrade check` prints the install step for this machine; the message ends with the install step that satisfies the gate, for this build: a release of the version named, or a source checkout at the tag or commit date named, built with `cargo install --path crates/board-cli --locked`; or ask whoever set `min_board` in `.board/board.json` (the board's own, or for a write through a mount, the mounted board's) whether it can be lowered"
        }
        Code::ConfigMinBoardUnreadable => {
            "reads still work; this Board does not understand the `min_board` the message names, which a newer Board wrote; install a newer Board (a release, or a source checkout built with `cargo install --path crates/board-cli --locked`), or fix the value in `.board/board.json` if it is a typo"
        }
        Code::UpgradeReleaseUnreachable => {
            "run `board upgrade check` again once this machine is online; it asks `git ls-remote --tags --refs https://github.com/crumbkit/board` for the newest release"
        }
        Code::UpgradeSchemasWaiting => {
            "on each machine the message names, run `board upgrade check`, then its install step and `board upgrade apply`; the last machine's apply enables the plugins"
        }
        Code::UpgradeMachineUnnamed => {
            "name this machine with `BOARD_MACHINE`, or with its name on the first line of `~/.config/board/machine`"
        }
        Code::ConfigAmbiguous => {
            "choose a board with `board -C <dir> check`, naming one of the boards listed, or leave one mount or repo record of this repository among the boards in `$XDG_CONFIG_HOME/board/config.json`"
        }
        Code::ConfigPersonalElsewhere => {
            "the personal board the known boards file names stays as it is; to make this board the personal one, edit `personal` in that file by hand to name this board's directory, then run init --personal again"
        }
        Code::SchemaInvalid => {
            "fix the schema so it compiles as JSON Schema 2020-12; the message says what failed"
        }
        Code::SchemaDiffers => {
            "a changed type is a new version: add this schema as the next one, such as v2 after v1, and move its records there; a type not yet released may instead be edited by hand"
        }
        Code::RefMalformed => {
            "a reference is a logical path that starts with `/`, such as `/projects/p`"
        }
        Code::RefWrongType => {
            "point the reference at a record of a type that the schema's `x-board-type` accepts"
        }
        Code::PathMalformed => {
            "a logical path starts with `/`, leaves out `.json`, has no empty, `.` or `..` segment, and holds no invisible character such as U+202E"
        }
        Code::PathNotFound => {
            "run `board ls <path>` on the parent directory to see what is there; paths leave out `.json`"
        }
        Code::PathShadowed => {
            "rename one of the entries that share this name, such as `x.json` beside a file `x`"
        }
        Code::PathCaseCollision => {
            "rename one of the names that differ only in case; a macOS working tree cannot hold both"
        }
        Code::RefDangling => {
            "create what the reference names, or change the reference; `board refs <path>` lists them"
        }
        Code::RefUnreadable => {
            "the record is not known to be broken; run `board check <path>` again, and if it still fails, run `board check` on the mount the message names, whose hint says how to repair it, such as `board mount update <mount>`; do not delete the record"
        }
        Code::RefThroughMount => {
            "this field names only files in the record's own board; a crossing between boards is an exchange message (docs/guide/exchange.md), so name your own copy of the request or reply, or remove the reference"
        }
        Code::MountInvalid => {
            "a link holds `$type` `board/mount/v1` and `path`; a mount holds `repo`, `follow` and `commit`; a `board/repo/v1` record holds `remote`, in the form `owner/name` for GitHub, and may hold a `checkout` of `repo`, `follow` and `commit`"
        }
        Code::MountRepoMissing => {
            "clone the mounted repository to the path in `repo`, or change `repo`"
        }
        Code::MountCommitMissing => {
            "fetch the commit into the mounted repository, or run `board mount update <path>`"
        }
        Code::MountRemoteUnsupported => {
            "clone the repository on this machine and set `repo` to the clone's path"
        }
        Code::MountFollowMissing => {
            "create the ref that `follow` names in the mounted repository, or change `follow`"
        }
        Code::MountNotAncestor => {
            "run `board mount update <path>` to pin the mount to the mounted HEAD, then put again"
        }
        Code::MountCycle => "remove the mount, or mount a board that does not mount this one",
        Code::MountStale => {
            "commit or discard the change in the mounted repository, run `board mount update <path>`, then read the record again and reapply your change"
        }
        Code::ResolveCycle => {
            "change one of the pointers so that they no longer lead back to each other"
        }
        Code::ResolveTooManyHops => {
            "point at the target more directly; resolution follows at most 40 pointers"
        }
        Code::RepoUnreadable => {
            "run the command again, because a file may have changed while it was read; if it fails again, check that git can read the repository, for example with `git fsck`"
        }
        Code::RepoSubmodule => {
            "Board does not read submodules; mount the repository with a `board/repo/v1` record instead"
        }
        Code::RepoLocalRemote => {
            "name the repository by its hosted remote, such as `owner/name` for GitHub or `https://gitlab.com/group/app`, or push it to a host first; git reads an origin with no `://` and no `host:` as a directory beside the clone, so give repo add the remote itself rather than --from such a clone"
        }
        Code::RepoInvalid => {
            "a board/repo/v2 record holds `$type` and `remote` and nothing else, and `remote` is in the identity form the message gives: owner/name in lower case for GitHub, else the host in lower case and the path; when no file is at that path, repo add with the remote writes the record there"
        }
        Code::RepoPathMismatch => {
            "a repository record lives at /repositories/ and its remote in the board that holds it: run repo add with the remote in that board, giving board -C the path of that board's clone when the message names a path through a mount, then remove this record with rm"
        }
        Code::RepoTooLong => {
            "a segment of a repository record's path holds at most 250 bytes, and the whole path 4,096 with `.json`; Board cannot record this repository"
        }
        Code::MountNoRemote => {
            "add an origin remote to the clone with git remote add, or give repo add the remote itself"
        }
        Code::RepoDuplicateRemote => {
            "a repository has one repo record: remove all but one of the records the message names, or fix the `remote` of the one that names another repository"
        }
        Code::CommitNotFound => {
            "--at takes HEAD or a full commit id of this board's repository, and `board log` of a path in the board lists ids it takes; a log of a path through a mount lists the mounted repository's commits, which `get --at` on this board cannot read, and board log of the directory that holds the mount record lists the board commits that moved its pin, which --at takes"
        }
        Code::SymlinkOutside => {
            "make the symlink a relative path to a file inside the repository, or replace it with the file; Board reads only the repository's tree"
        }
        Code::SymlinkLoop => {
            "make the chain of symlinks end at a file without a loop; the message says how many symlinks Board follows"
        }
        Code::SymlinkDangling => {
            "create or track the file the symlink names, or change the symlink to name a file the board holds; a file git ignores or one in `.git` is not held"
        }
        Code::IndexFailed => {
            "delete the board's directory under `$XDG_CACHE_HOME/board/` or `~/.cache/board/` and run the command again; the index is rebuilt from the tree"
        }
        Code::CacheUnmarked => {
            "Board marks the directory with a CACHEDIR.TAG file and, on macOS, a Time Machine exclusion; fix what stopped it, such as the directory's permissions, and the next run marks it"
        }
        Code::QueryInvalid => {
            "fix the statement as the message describes; Board runs one read-only SQL statement, and `board query --help` lists the tables"
        }
        Code::QueryTimeout => {
            "narrow the query with a WHERE clause or a join on a key; the message names the time limit that applied"
        }
        // Only board-index raises it as a refusal, for a query's first row
        // or value; crumbkit gives get, refs and other output its own hint.
        Code::OutputOverBudget => {
            "one run prints up to 64 MiB of rows; select fewer or smaller columns, or add ORDER BY and page by key, as in WHERE (a, b) > (last a, last b)"
        }
        Code::PutStale => {
            "after `plugin enable`, run it again; after a put, read the record again with `board get <path>`, reapply your change, and put it with `--expect` set to the blob this error names"
        }
        Code::PutLocked => {
            "wait for the other write to finish, or give `put --wait` longer than 5s; a lock file that a killed Board process left is one the next put or sync removes, so run it again; for any other lock file, such as one a `git commit` holds, check that no process runs and then remove the file the message names; or finish the merge, rebase, revert or cherry-pick in progress, then try again"
        }
        Code::PutThroughMount => {
            "write in the mounted repository and run `board mount update <path>`; a put writes through one mount whose board commits its puts and whose HEAD is on the branch the mount follows"
        }
        Code::PutSymlink => {
            "Board never writes through or over a symlink; replace the symlink the message names with a directory or file, or put to another path"
        }
        Code::PutInvalid => {
            "send one JSON object with a `$type` on stdin, such as `{\"$type\": \"lr/task/v1\", \"title\": \"a\"}`"
        }
        Code::PutNul => "remove each NUL byte from the text; a text file Board writes holds none",
        Code::PutNotAFile => {
            "when a record at this name plus .json holds the name, pipe a JSON record to board put without --file to replace it, or remove it with board rm; a name ending .json is read as a record, and a directory holds no bytes"
        }
        Code::PutNoIdentity => {
            "set `git config user.name` and `git config user.email`, or set `commit_on_put` to false in `.board/board.json`"
        }
        Code::PutHeadMoved => {
            "another program changed a path this put wrote, or kept moving HEAD, so the files are written but not committed; compare them with `git diff`, then run the put again or commit them"
        }
        Code::PutNotAFolder => {
            "give --new a folder that ends in `/`, such as /projects/board/questions/"
        }
        Code::PutNameTaken => "run the put again, which draws new names",
        Code::PutNoFolder => "name a folder that ends in `/`, such as `board put --new /tasks/`",
        Code::PutFolderUnfilled => {
            "add a `--var <name>=<value>` for each placeholder the message names"
        }
        Code::PutVarUnused => "drop each `--var` that names no placeholder of the folder",
        Code::PutBulkReason => {
            "give --bulk one line of 1 to 80 characters that says why the commit touches many files, such as `--bulk 'migrate flows'`"
        }
        Code::PutFailed => {
            "check that the working tree is writable and the disk has space; the message says whether the commit was made"
        }
        Code::RmDirectory | Code::RmReferenced | Code::RmChanged | Code::RmReferencedSoftly => {
            removing::generic(code)
        }
        Code::SyncNoRemote => {
            "clone the board from its remote, or set the branch's upstream with `git push -u <remote> <branch>`, then sync again"
        }
        Code::SyncFailed => {
            "git's stderr follows this error; `git remote -v` shows the remote. Board lets neither git nor ssh ask for a passphrase, host key or password, so load the key into ssh-agent with `ssh-add`, or run `git fetch` by hand once to answer, then sync again"
        }
        Code::SyncEdited => {
            "the file was edited after its last commit and the remote changed it too; commit the edit with git or discard it with `git checkout -- <file>`, then sync again"
        }
        Code::SyncKept => {
            "the file was edited here during the sync, so it holds that edit without the remote's change. If `git status` shows it modified, `git diff -- <file>` shows the edit against HEAD, undoing the remote's change, so merge that change into it before you commit, or discard the edit with `git checkout -- <file>`. If it shows it untracked, the remote removed it: delete the file, or `git add` it to keep it"
        }
        Code::SyncBusy => {
            "another `board sync` of this clone is running, so this one stopped at once; wait for it and run this again. The lock is released when its sync ends, even one that is killed, so a leftover lock file does not block it"
        }
        Code::SyncGaveUp => {
            "the remote refused every push; `board sync --no-push` brings this board up to date without pushing, and the commits stay for the next sync"
        }
        Code::SyncTimeout => {
            "git did not finish within its deadline, 60 seconds for `board sync`, for example because the remote hangs, so Board stopped it; the commits here stay for the next sync. `git fetch` run by hand shows where the remote stalls"
        }
        Code::SyncRewound => {
            "the remote branch no longer contains the commit this clone fetched last time, so someone rewrote it (a force push, or a branch reset) and merging it could bring back commits the remote dropped. The working tree, index and HEAD are unchanged. Check the remote branch named in the message with `git log <remote>/<branch>`; accepting the rewrite merges the rewritten branch with this clone's history and pushes this clone's commits again, including any the rewrite removed, so a rewrite made on purpose, such as removing a secret, needs a fresh clone instead: clone the board again, and keep the old clone. Before fetching in it, run `git log <remote>/<branch>..HEAD` there and check that it shows no commit you still need; after a fetch the same command also lists the commits the rewrite dropped. When the rewrite is expected and this clone's commits should be pushed again, run `board sync --accept-rewrite` once"
        }
        Code::SyncShallow => {
            "this clone is shallow or partial, so Board cannot find the common history a merge needs. The working tree, index and HEAD are unchanged. Run `git fetch --unshallow` (for a partial clone, after `git fetch` has fetched everything, also run `git config --unset remote.<name>.promisor` and `git config --unset extensions.partialclone`), or clone the board again in full; `--accept-rewrite` does not clear this"
        }
        Code::SyncMerging => {
            "a git merge, rebase, cherry-pick or revert is in progress in this clone, so a sync would move HEAD and the index under it, and a write fails for the same reason: a note write fails with `notes::board::refused` whose code field is this code, and a task write goes on to the put, which refuses, so it fails with `tasks::board::refused` whose code field is `board::put::locked`. The working tree, index and HEAD are unchanged. Finish the operation with `git merge --continue`, `git rebase --continue`, `git cherry-pick --continue` or `git revert --continue`, or stop it with `git merge --abort`, `git rebase --abort`, `git cherry-pick --abort` or `git revert --abort`, then sync or write again; `--accept-rewrite` does not clear this"
        }
        Code::SyncNoBranch => {
            "the remote has no branch for HEAD's branch to follow. The working tree, index, HEAD and remote-tracking ref are unchanged. A sync that may push creates the branch from this clone's first commit, so run `board sync` without `--no-push`. A clone with no commit has nothing to start the branch with: make one first, for example with `board plugin enable tasks`. When the message names a commit this clone fetched, the branch was deleted on the remote, and Board does not create it again: check the remote, and only if the branch should come back, push it by hand with `git push <remote> HEAD:<branch>`"
        }
        Code::SyncOtherBranch => {
            "an unattended sync syncs only the branch its board's record names, and HEAD is on another branch or none. Nothing was fetched and the working tree, index and HEAD are unchanged. Switch back with `git switch <branch>` when the work on this branch is done, and the next run syncs the board"
        }
        Code::SyncStaged => {
            "an unattended sync never commits, stashes or unstages your changes, and the index holds changes HEAD does not. Nothing was fetched and the working tree, index and HEAD are unchanged. Commit the staged files, or unstage them with `git restore --staged <path>`, and the next run syncs the board"
        }
        Code::SyncConflicted => {
            "the merge an unattended sync would make has a conflict, a mount pin neither side's commit descends from, or a record that fails a schema both sides changed, at the paths the message names. Nothing moved, no conflict record was written, and nothing was pushed. Merge by hand: run `board sync`, which keeps the remote's side and records each conflict, then check its records under conflicts/"
        }
        Code::SyncHeld => {
            "the check an unattended sync runs before each push held this push, so HEAD holds the merged commits, unpushed. The reason is the check's own, which its report names; fix what it names, and the next run checks and pushes again"
        }
        Code::RefsTargetChanged => {
            "the target's file changed during this run, so its values were not read; run the same board refs again. If every run refuses it, delete the board's directory under `$XDG_CACHE_HOME/board/` or `~/.cache/board/` so the index is rebuilt from the tree, and if it persists, report it"
        }
        Code::PluginNotInstalled => {
            "run `board plugin list` to see the installed plugins and their capabilities"
        }
        Code::PluginNoCapability => {
            "read the capabilities the named plugin offers in `fields.offered` when given, use the nearest name in `fields.nearest` when given, or run `board plugin find` to see which plugin offers the capability"
        }
        Code::PluginBadManifest => {
            "fix the plugin's `plugin.json` or the shipped schema the message names, or reinstall the plugin"
        }
        Code::PluginNotEnabled => "run `board plugin enable <name>`",
        Code::PluginSchemaMissing => {
            "run `board plugin enable <name>`, which writes the schemas the plugin ships"
        }
        Code::PluginSchemaDiffers => {
            "run `board upgrade apply`, which enables every plugin whose schemas the board holds older once each machine's Board allows it; `board plugin enable <name>` replaces one plugin's copy"
        }
        Code::PluginSchemaNewer => {
            "a newer Board wrote the board's copy of the schema; run `board upgrade check`, which prints the step that installs it"
        }
        Code::PluginAmbiguous => {
            "name the plugin as well, as in `board call <plugin>.<capability>`; `board plugin find --capability <name>` lists the plugins that offer it"
        }
        Code::PluginDuplicate => {
            "remove the installed copy, the directory of that name in `$XDG_DATA_HOME/board/plugins/`; this Board has the plugin built in"
        }
        Code::PluginAliasConflict => {
            "change or remove `alias` in the plugin.json the message names; board call with the plugin and capability runs it without the alias"
        }
        Code::PluginBadInput => {
            "give the input as the flags that `board call <plugin>.<capability> -h` lists, or as JSON on stdin that matches the capability's `inputSchema`; `board plugin find --capability <name> --json` shows the schema"
        }
        Code::PluginFormerName => {
            "name the plugin by the new name the message gives; `board plugin list` lists each plugin by its name"
        }
        Code::PluginBadOutput => {
            "the plugin answered outside its contract; report it to the plugin's author"
        }
        Code::PluginFailed => {
            "the plugin exited without an answer; the end of its stderr follows this error"
        }
        Code::PluginNotStarted => {
            "check that the program the plugin's `run` names exists and can be executed; a name without a `/` is looked up on `PATH`"
        }
        Code::PluginTimeout => {
            "the plugin ran past its time limit, 30 seconds unless its capability's `timeout` in plugin.json sets another; narrow its input or report it to the plugin's author"
        }
        Code::PluginTooLarge => {
            "the plugin wrote more than 16 MiB; narrow its input or report it to the plugin's author"
        }
        Code::AttachmentMissing => {
            "nothing is at the location the attachment names; put the file again with `board put <path> --file`, which uploads it under its digest and rewrites the record, or restore the store"
        }
        Code::AttachmentMismatch => {
            "the bytes at the location the attachment names do not hash to its digest; put the file again with `board put <path> --file`, which uploads it under its digest and rewrites the record"
        }
        Code::PluginTooDeep => {
            "plugins called each other too deeply; look for a plugin that calls itself"
        }
        Code::SettingsAsked => {
            "the owner answers outside the plugin with `board answer <id> approve`, naming the pending effect in the message; then decide again"
        }
        Code::SettingsRefused => {
            "the owner refused the pending effect the message names; only the owner, outside the plugin, can change that answer"
        }
        Code::SettingsFromPlugin => {
            "only the owner, outside a plugin, writes `effects/` and `.board/` in any board, apart from a new schema in a `put --batch` line, links, mounts and effect and seen records in any board, runs init, type add and plugin enable, and answers pending effects; ask the owner"
        }
        Code::SettingsNotFound => {
            "no pending effect with that id reads as the effect its id names: the owner already answered it, `/effects/seen/<id>` holds the answer and `/effects/answered/<id>` the effect, or it was never asked; `board --personal ls /effects/pending` lists the pending effects"
        }
        Code::SettingsNoPersonal => {
            "the owner runs `board init --personal` in the personal board's directory, or names it in the known boards file, `~/.config/board/config.json`, as {\"personal\": \"<board directory>\"}; it holds the owner's pending effects and answers"
        }
        Code::SettingsUnsigned => {
            "when an answer or an owner's put under `effects/` fails: install board-sign at ~/.local/bin/board-sign (Board runs ~/.local/bin/attention-sign while board-sign is missing), list the owner's key as `owner` in ~/.config/board/allowed_signers, both in the home your account's passwd entry names, and sign again; a refusal needs no signature. When a plugin's decide fails: delete the seen record from /effects/seen/ in the personal board, so the decide asks again"
        }
        Code::UiUnknownKind => {
            "name a kind from the catalogue in each slot's `kind`; `board ui kinds` lists them"
        }
        Code::UiSlotMismatch => {
            "fill exactly the slots the binding's view names, each with `ref` or `data`; `board get <view>` shows its slots"
        }
        Code::UiSlotInvalid => {
            "make the slot's data, or the record it references, satisfy its kind's schema; `board ui kinds --long --json` shows each schema and `board ui template markdown` prints an example"
        }
        Code::UiNotABinding => {
            "open a `ui/binding/v1` record under /bindings; `board ls /bindings` lists them"
        }
        Code::UiOpenFailed => {
            "run `board serve` to see why the server does not start, or set `BROWSER` to the command that opens a URL"
        }
        Code::ServeHost => {
            "open the server at 127.0.0.1 and its port, as `board ui open` does; any other host name is refused"
        }
        Code::ServeOrigin => {
            "open the page with `board ui open`; the server takes launch codes only from its own page or a client that names no other site"
        }
        Code::ServeToken => {
            "open the page with `board ui open`, which adds this server's token; a token from an earlier server is refused"
        }
        Code::ServeCodeUnknown => {
            "open the page with `board ui open`, which makes a launch code this server knows; a code from an earlier server is unknown"
        }
        Code::ServeCodeUsed => {
            "run `board ui open` again; a launch code opens one page once, so a reload or a second tab needs a new one"
        }
        Code::ServeCodeExpired => "run `board ui open` again; a launch code lasts 60 seconds",
        Code::ServeUnknownRoute => {
            "the server answers `GET /`, its assets, `GET /api/bindings/<name>`, `POST /api/codes` and `POST /api/session`; open a page with `board ui open`"
        }
        Code::ServeFailed => {
            "check that the board's cache directory can be written and that 127.0.0.1 accepts a listener, then run `board serve` again"
        }
        Code::SkillsNotBoard => {
            "move each folder the message names out of the skills directory, or install again with `--force` to move them to backups in its .board-backups folder, which agents do not load"
        }
        Code::SkillsWriteFailed => {
            "check that the skills directory and the folder the message names can be written, or name another directory with `--dir`"
        }
        Code::UriNoRemote => {
            "give the board's repository an origin with `git remote add origin <url>`; a URI names a board by its origin"
        }
        Code::UriNotFound => {
            "if you have a clone of the board the URI names, run `board -C <dir> get` with the clone as <dir> and the record's path; otherwise clone that board and list the clone in `$XDG_CONFIG_HOME/board/config.json` as {\"boards\": [\"<board directory>\"]}"
        }
        Code::UriAmbiguous => {
            "leave one clone of the URI's remote among the boards in `$XDG_CONFIG_HOME/board/config.json`, or choose one with -C and the record's path"
        }
        Code::UriInvalid => {
            "write a URI as board:// followed by the board's remote and the record's path, such as `board://acme/team-board/tasks/a`; board uri prints one in the record's board"
        }
        Code::UriReadOnly => {
            "write in the clone of the board the URI names, with -C and the record's path; a URI is only read"
        }
        Code::CliUsage => {
            "run `board --help` for the commands, or `board <command> --help` for one command's arguments"
        }
    }
}

#[cfg(test)]
mod tests;
