# Writes through a mount

`board put <path>` and `board put --batch` can write through one mount. Such a put is made in the mounted board as an ordinary put, which
commits there, and then the mount's pointer is rewritten to pin that
commit. `put --file` refuses a path through a mount with
`board::put::through_mount`. A batch line writing in another board than its
first line's is `board::put::through_mount`.

The put takes the root's `board.lock`, resolves the path, and finds the mount
it passes and the file in the mounted tree. It works through links in
the root, and through links inside the mounted board. Then it refuses, with
`board::put::through_mount` and the mount's path unless another code is named,
when:

- the path passes a second mount;
- the mount names the root's own repository;
- the mounted repository has no working tree with a `.board/board.json`;
- the mounted board sets `commit_on_put` to false;
- `follow` names no ref (`board::mount::follow_missing`), or a ref other than a
  local branch, such as `origin/main`;
- HEAD is detached, or on a branch other than the one `follow` names;
- HEAD does not descend from the pinned commit
  (`board::mount::not_ancestor`). The check walks back at most 100,000
  commits; `board mount update <mount>` then pins HEAD.

The mounted put takes the mounted board's own lock, waiting as long as it
waited for the root's (`board::put::locked`), and checks each record against the mounted board's
schemas, never the root's. Each file it writes must hold the same blob, or be
absent, at the pinned commit and at HEAD, and the working tree must hold that
blob or what is put. Otherwise the put is refused with
`board::mount::stale`, because committing would carry a change the root has
not seen. An expect is compared with the blob at the
pinned commit, which is what `board get` shows through the mount. A batch
lists each such line.

The mounted put commits only what it writes, with the message
`board put <path in the mounted board>`, or a batch's message. Then, under the root lock, the
pointer is rewritten with `--expect` set to its own blob, and committed when
the root sets `commit_on_put`, with the message `board put <path>`, or the
batch's.

The report is `board/put-report/v3`. The write's Location is in the new pinned
commit, `previous` is the blob at the old pin, and the last of `warnings` resolves the
record's references in the mounted board at the new pin, as the root now sees
it. A reference to a file only in the mounted working tree is dangling.

If the mounted put fails, the pin does not move. Running a killed put again
finishes it: after the mounted files were written, it commits them; after the
mounted commit, it moves the pin with no new mounted commit; after the pin
moved, it commits the pin. A put that changes nothing makes no commit.

## Moving a pin

`board mount update <path>` takes the lock, then reads the mount pointer at
`path`, which it does not follow. Anything other than a mount pointer there is
`board::mount::invalid`. It reads the pointer's `follow` ref in the mounted
repository (missing: `board::mount::follow_missing`) and, if the commit
changed, rewrites `commit` through `put` with `--expect` set to the pointer's
blob. The report, `board/mount-update-report/v2`, gives the path, the old and
new commit and whether it wrote.

# Sync

`board sync` brings a clone of a board up to date with the remote branch
HEAD's branch follows, as git configures it in `branch.<name>.remote` and
`branch.<name>.merge`, and pushes what the clone committed. It works in
rounds of three phases. `sync.lock` in the git directory
admits one sync per clone: a second exits at once with `board::sync::busy`.

1. Fetch the branch into its remote-tracking ref by running the `git`
   executable, so git's remotes, credentials and SSH settings apply, with
   `fetch.fsckObjects` on. A remote without the branch gets it from HEAD
   ([first push](writes/sync/refusals.md#first-push)).
2. Integrate ([refusals](writes/sync/refusals.md)), under the board lock.
   Merge the fetched commit into HEAD
   from their common ancestor, as [merging.md](writes/merging.md) says: a
   merge commit has HEAD as its first parent and the fetched commit as its
   second, so every commit made here keeps its id, and each conflict is
   recorded in that commit. Then move HEAD, the index and the
   working tree to the result, writing each file as a put writes, the files
   first, then the index, then HEAD. A file whose
   working-tree bytes are neither its old blob nor its new one is an edit;
   the sync stops before it writes, with `board::sync::edited`. A
   symlink on disk at or above a file stops it the same way, with
   `board::put::symlink`. Each file is compared again just before its
   write; one edited since keeps its edit and is listed in `kept` with
   `board::sync::kept`. The index takes the new blob; a file the remote
   removed is left untracked. Committing the edit undoes the remote's
   change. An edit after the second compare is overwritten. If another
   program moves HEAD, the next round fetches again. The next sync repairs a
   killed one and its lock files ([checkout.md](writes/sync/checkout.md)).
3. Push, unless `--no-push`, with `git push --atomic`, never forced. When
   the remote moved meanwhile, the push is rejected and the next round
   starts from the fetch. After three rounds the sync stops
   (`board::sync::gave_up`).

A branch that follows no remote branch is `board::sync::no_remote`, and a
fetch or push git refuses is `board::sync::failed`, with the end of git's
stderr. Neither git nor ssh may ask anything: git runs with
`GIT_TERMINAL_PROMPT=0`, and the owner's ssh command with `-o BatchMode=yes`
for OpenSSH, so a remote that needs a passphrase, host key or password fails
at once. A sync running after 60 seconds, counting every git run and
wait for the board lock, is `board::sync::timeout`. Board then sends git's group SIGTERM, so git
removes its lock files, kills the group up to a second later,
and frees the board lock. On Ctrl-C, SIGTERM or SIGHUP, git's group gets
that signal, then SIGKILL once git exits or a second later, and Board frees
the board lock and stops. `sync.lock` is a kernel file lock, so SIGKILL frees it
too and a leftover file blocks nothing. When git exits, Board kills its group, so a helper
there, such as git-credential-cache's daemon, ends with it. The commits here
stay for the next sync. The report is
`board/sync-report/v3`: `remote`, `branch`, `fetched`, `old` (null before
the first commit), `new`, `merged`, `conflicts`, `pins`, `failing` (these four
are in [merging.md](writes/merging.md)), `pushed`, `attempts` and `kept` (each
kept file's `path`, `code` and `hint`).
A plugin can run a sync that skips the fetch when the clone was fetched
less than a window ago ([fresh.md](writes/sync/fresh.md)).

# Credentials

Every write that reaches `Board::write_all` is checked for credentials
with gitleaks before it is staged, and a finding refuses it with
`board::put::credential`; [credentials/scan.md](writes/credentials/scan.md)
says how.

# Warnings

A check whose class warns does not refuse a write: the put writes the
record or file, returns the warning in `warnings`, prints
`warning: <code>: <message> (task <path>)` on stderr, and exits 0.
[errors.md](errors.md) names each code's class: harmful, cannot write,
refuses, or warns. These checks warn:

- a record of a user's type that its schema refuses (`board::record::invalid`),
  or that holds a reference that is not a path (`board::ref::malformed`);
- a record whose type has no schema, or whose schema cannot be read or does
  not compile (`board::record::unknown_type`, `board::repo::unreadable`,
  `board::schema::invalid`), outside the `board` namespace;
- a JSON object with no `$type` (`board::put::invalid`), or a `$type` that is
  not a type name (`board::record::bad_type`);
- a plugin manifest or a repository record that does not read
  (`board::plugin::bad_manifest`, the `board::repo::` record codes);
- a Markdown file whose frontmatter fails as a record does, and text holding
  NUL (`board::put::nul`).
- a `--var` that names no placeholder of the folder (`board::put::var_unused`),
  and a `--bulk` reason no trailer can hold, which is left off the commit
  (`board::put::bulk_reason`); neither files a task, since no record is wrong.

`board::put::var_unused` is matched against a `refuse` entry's `paths` by
the folder, and `board::put::bulk_reason` only by an entry with no `paths`.

Each of these still refuses for a file under `.board/`, and for a record
whose `$type` a command-line put's drops would remove. A warning's message
and fields, and the task entry it files, show each span gitleaks finds a
credential in as `*`, as a refusal does. A file at a task's path that is
not a task is left as it is, and the warning names no task.

A plugin call that finds the board lacks a schema the plugin ships, or holds
a different copy, runs and warns with `board::plugin::schema_missing` or
`board::plugin::schema_differs`.

## Tasks

Each warned write files one `tasks/task/v3` at
`/tasks/board-<area>-<reason>-<type>.md` in the board it writes, in the same
commit, when that board holds the `tasks/task/v3` schema; otherwise it only
warns. `<type>` is the record's type with `-` for `/`, or `untyped`. A later
warned write of the same code and type adds its path to the same task, which
lists up to 50 paths, each with its message, then "and N more", and is set
open again. Nothing closes the task; mark it done once `board check` shows
each path clean.

## Making a check refuse

`put --strict`, a batch line's `"strict": true` and `board.put(..., strict =
True)` in a plugin refuse a write that would warn, with the code and
message of the warning. A board makes a code refuse for every writer by
listing it in `refuse` in `.board/board.json`, which needs
`board/config/v2`:

```json
{"$type": "board/config/v2", "refuse": [{"code": "board::record::invalid", "paths": ["tasks/*"]}]}
```

Each entry names a code and, optionally, `paths`: patterns over the
physical paths from the board's root, as `types` takes them. An entry with
no `paths` refuses the code everywhere. A code Board does not know, or a
`refuse` list in a `board/config/v1`, makes the configuration
`board::config::invalid`. Board reads a v1 configuration as a v2 with no
`refuse` list. A plugin cannot write `.board/` (`board::settings::from_plugin`).
