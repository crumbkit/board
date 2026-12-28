# Commands of `board`

This reference is generated from the help of `board`. Edit the help in the tool's code, and not this file.

## `board`

Board: a fast, validated view of a git tree.

### Commands

- [`board init`](#board-init): Make this git repository a board
- [`board check`](#board-check): Check every entry, or the entries under a path, and exit 1 on a degraded entry or a plugin finding
- [`board get`](#board-get): Print the file at each path, following pointers
- [`board ls`](#board-ls): List the directory at each path
- [`board log`](#board-log): List the commits that changed what a path names
- [`board refs`](#board-refs): List each entry's references and what reaches it
- [`board put`](#board-put): Write the record on stdin, or a file, at a path
- [`board rm`](#board-rm): Remove the file at a path
- [`board sync`](#board-sync): Merge the remote branch and push
- [`board mount`](#board-mount): Work with mounts
- [`board repo`](#board-repo): Work with repository records
- [`board foreign`](#board-foreign): Work with foreign refs to targets outside a mount
- [`board plugin`](#board-plugin): Work with plugins
- [`board call`](#board-call): Call a plugin's capability
- [`board query`](#board-query): Run one read-only SQL statement over the index
- [`board search`](#board-search): Find the records a query matches
- [`board skills`](#board-skills): Install or list the skills Board ships
- [`board commands`](#board-commands): Describe Board's commands
- [`board schemas`](#board-schemas): Describe the JSON documents that Board prints
- [`board self`](#board-self): Review Board's own use, from its usage log

### Arguments

- `-C`, `-C <DIR>`: Run as if Board started in this directory, as `git -C` does. Takes more than one value.
- `--personal`: Run as the personal board, from any directory.

  `personal` in `$XDG_CONFIG_HOME/board/config.json` names the personal board's directory. The run starts at its root, and any -C is taken from there.
- `--checkout`: Read the mount holding this directory at its checkout's HEAD commit, not the commit it pins.

  Board then reads, for this run, the branch committed in the checkout of a repository a known board mounts, a linked worktree included, while the pointer keeps its pin. Uncommitted edits are not read. A board's own tree is read through the known board that mounts it. Refused from a board's own tree no known board mounts, from another clone, for any write, which compares against the pin, and for init and process plugins. Off by default.
- `--board <DIR>`: Read through the board whose root is this directory, when more than one known board mounts the repository.

  Board then reads only that board's mounts and repo records, so two known boards that mount one clone are no longer ambiguous, while the run keeps the directory it started in. The directory must be a board's root, the one that holds .board/board.json; a relative one is read from the directory Board started in. Works with and without --checkout; refused for init.
- `--json`: Print the result as a JSON document. The default prints text. Works after every subcommand.
- `--fields <FIELD>`: Print only these comma-separated fields, in this order. The default prints the compact columns. Takes more than one value. Works after every subcommand.
- `--long`: Add the long columns after the compact ones. The default prints only the compact columns. Works after every subcommand.
- `--full`: With --json, print every field of every row. The default prints only the fields of the columns. Works after every subcommand.
- `--no-input`: Fail instead of asking a question. Works after every subcommand.

## `board init`

Make this git repository a board

### Arguments

- `--personal`: Also enable tasks, runs, evals, rules, plans, workflow and projects, and name this board as your personal board.

  It sets `personal` in `$XDG_CONFIG_HOME/board/config.json`, adds the board to `boards`, and refuses before writing anything when the file names another personal board. The global `board --personal`, given before the command, runs a command as the personal board instead.

Effects: additive, idempotent, closed-world.

## `board check`

Check every entry, or the entries under a path, and exit 1 on a degraded entry or a plugin finding

### Arguments

- `<PATH>`: Check only the entries at or beneath this logical path, such as /projects, or . for the current directory
- `--healthy`: List the healthy entries too, last
- `--left-out`: Name each entry that .board/board.json leaves out
- `--limit <N>`: Print at most this many rows, up to 10000; without it, text prints at most 20. Default: `100`.
- `--all`: Print every row

### Columns

- `logical`
- `kind`
- `code`
- `hint`

Effects: read-only, closed-world.

Text: one line per row, `<ENTRY>`; --fields prints a table.

## `board get`

Print the file at each path, following pointers

### Arguments

- `<PATH>`: Each file's logical path, such as /projects/p, or p from /projects; a JSON file's leaves out .json. Required. Takes more than one value.
- `--fetch`: Fetch an attachment's bytes from the store and print them if their digest matches
- `--at <COMMIT>`: Read each path in this commit (HEAD or a full id), each mount at its pin

### JSON fields that `--fields` selects

- `text`: The bytes, which are valid UTF-8, as text.
- `base64`: The bytes, which are not valid UTF-8, in standard base64 with padding (RFC 4648).

Effects: read-only, open-world.

Output: each answer's bytes unchanged, under a ==> KEY <== header when there are several keys, and --json prints the bytes as text or base64.

## `board ls`

List the directory at each path

### Arguments

- `<PATH>`: Each directory's logical path, such as /projects, or . for the current directory; the board's root when left out. Takes more than one value.
- `--limit <N>`: Print at most this many rows, up to 10000; without it, text prints at most 20. Default: `100`.
- `--all`: Print every row

Effects: read-only, closed-world.

Text: one line per row, `<ENTRY>`.

## `board log`

List the commits that changed what a path names

### Arguments

- `<PATH>`: The logical path, such as /tasks/a, or a from /tasks, whose file or directory's history to list; the board's root when left out
- `--at <COMMIT>`: The commit to start the walk at: HEAD, the default, or a full commit id
- `--limit <N>`: Print at most this many rows, up to 10000; without it, text prints at most 20. Default: `100`.
- `--all`: Print every row

### Columns

- `commit`: The commit's full id.
- `time`: The committer time in UTC, as RFC 3339 with seconds.
- `subject`: The first line of the commit's message, at most 256 bytes; empty for an empty message.
- `blob`: The file at the path in that commit, or null when the commit removed it or the path is a directory there.

Effects: read-only, closed-world.

Text: one line per row, `<COMMIT> <TIME> <SUBJECT>`; --fields prints a table.

## `board refs`

List each entry's references and what reaches it

### Arguments

- `<PATH>`: Each entry's logical path, such as /projects/p, or p from /projects; several share one check of the board. Required. Takes more than one value.
- `--missing`: When nothing is at a path yet, report where a file there would be instead of refusing
- `--field <POINTER>`: A JSON pointer, such as /status, whose value in each reference's target to show; can be repeated. Takes more than one value.
- `--limit <N>`: Print at most this many rows, up to 10000; without it, text prints at most 20. Default: `100`.
- `--all`: Print every row

Effects: read-only, closed-world.

Output: each answer's bytes unchanged, under a ==> KEY <== header when there are several keys, and --json prints the bytes as text or base64.

## `board put`

Write the record on stdin, or a file, at a path

### Arguments

- `<PATH>`: Where to write: a logical path that leaves out .json, such as /tasks/a, or a, run in /tasks.

  At a path ending .md, stdin that is a JSON object is a record, and other stdin is the file.
- `--new`: Write at a new name in the folder PATH names, which ends in /, or in the type's folder

  The name is the put's UTC minute and four random hex digits, such as 20261030T1405Z-c2e1. The put never overwrites a file, and its report names the path. With no PATH, the record's schema names the folder in `x-board-folder`.
- `--var <NAME=VALUE>`: Fill {name} in the type's folder; repeatable.

  The value fills one path segment, so it holds no /. A later --var of the same name wins. Takes more than one value.
- `--expect <EXPECT>`: The blob the file must hold, or `none` for a new file
- `--batch`: Read JSON Lines of `{path, expect}` with a record, a text or `remove: true`; apply all or none.

  A line `{new, record}` writes the record in the folder `new` names, as --new does. A record line at `/.board/types/<namespace>/<kind>/v<n>.schema` adds that schema and takes no expect. Schema lines are checked before the other lines, and a schema the board holds is committed if HEAD lacks it, unless a symlink holds it. Every line writes in one board: this board, or the board one mount leads to. A batch through a mount commits in the mounted board and moves the mount's pin.
- `--bulk <REASON>`: Mark the batch's commit as a bulk one, ending its message in `Board-Bulk: <REASON>`.

  The reason is one line of 1 to 80 characters, such as `migrate flows`, so a reader of history can tell a commit that touches many files from an edit.
- `--file`: Write stdin as a file at a path that is its whole name, such as /notes/plan.txt.

  A path ending .md needs no --file.

  With a `store` setting, --file uploads bytes over 1 MiB or not UTF-8 under their digest and writes a board/attachment/v1 record.
- `--wait <DURATION>`: How long to wait for the board's lock, with a unit: 500ms, 30s, 2m or 1h. Default: `5s`.
- `--strict`: Drop no field, and refuse what a check would otherwise write with a warning.

  Without it, a field the record's schema does not name is dropped with a warning, and a record that fails its schema or has none is written with a warning and a task. Valid JSON with no `$type` is written with a warning and no task.
- `--as-is`: Store stdin unchecked at PATH plus .json

  For a data file that is not a record. Board parses nothing, keeps every byte and field, and files no task, and the put warns with `board::put::unchecked`. Bytes that are not JSON make `board check` report the file degraded. An object with a `$type` is a record and is refused. The credential scan, the lock and the size limit still apply, nothing under `.board/` is stored, and a path through a mount is refused.

Effects: destructive, not idempotent, open-world.

## `board rm`

Remove the file at a path

### Arguments

- `<PATH>`: The file's logical path, such as /tasks/a, or a from /tasks; a JSON file's leaves out .json. Required.
- `--expect <EXPECT>`: The blob the file must hold
- `-r`, `--recursive`: Remove every file beneath a directory
- `--ignore-unmatch`: Report a path that names nothing as absent
- `--leave-dangling`: Remove a record other records name.

  Without this flag, rm refuses with `board::rm::referenced` when a typed reference field outside the removal names a path it removes. With it, rm removes without looking, and board check then reports each reference as `board::ref::dangling`.
- `-m`, `--message <TEXT>`: The commit message.

  The removal's commit takes this message as written. Without it, the message is `board rm <PATH>`, or `board rm -r <PATH>` with -r.
- `--wait <DURATION>`: How long to wait for the board's lock, with a unit: 500ms, 30s, 2m or 1h. Default: `5s`.

Effects: destructive, not idempotent, closed-world.

## `board sync`

Merge the remote branch and push

### Arguments

- `--no-push`: Fetch and merge, and leave the push for later
- `--accept-rewrite`: Merge a remote branch that was rewritten since the last fetch.

  Without it, a rewrite stops the sync. With it, the clone's commits, including any the rewrite removed, are pushed again, so a deliberate rewrite such as removing a secret needs a fresh clone instead.
- `--guarded`: Refuse what an unattended sync must not guess.

  It refuses HEAD on another branch than --branch, a staged change or a git operation in progress before the fetch, and a merge with a conflict, a failing record or a rewritten remote before HEAD moves.
- `--branch <name>`: The branch HEAD must be on, with --guarded
- `--unless-fetched-within <seconds>`: Skip the fetch when the clone was fetched less than this many seconds ago and nothing is left to do.

  Nothing is left to do when that fetch named the remote-tracking commit and HEAD is it, or without push holds it. The report then has attempts 0.

  `board tasks sync` passes it; `board sync -h` leaves it out.

Effects: additive, not idempotent, open-world.

## `board mount`

Work with mounts

### Commands

- [`board mount add`](#board-mount-add): Mount a local clone at a path that holds nothing yet
- [`board mount update`](#board-mount-update): Advance the mount at a path, which is not followed, to its `follow` ref

## `board mount add`

Mount a local clone at a path that holds nothing yet

### Arguments

- `<PATH>`: The mount's logical path, such as /team. Required.
- `<REPO>`: The directory of a local git clone, such as \~/team-board. Required.
- `--follow <FOLLOW>`: The ref `mount update` advances the mount to, such as main

Effects: additive, not idempotent, closed-world.

## `board mount update`

Advance the mount at a path, which is not followed, to its `follow` ref

### Arguments

- `<PATH>`: The mount's logical path, such as /vendor/lib. Required.

Effects: destructive, idempotent, closed-world.

## `board repo`

Work with repository records

### Commands

- [`board repo add`](#board-repo-add): Write a repository's record under /repositories, once

## `board repo add`

Write a repository's record under /repositories, once

### Arguments

- `<REMOTE>`: The repository's remote, such as git@github.com:crumbkit/board.git
- `--from <DIR>`: A directory in a clone whose origin remote names the repository

Effects: additive, idempotent, closed-world.

## `board foreign`

Work with foreign refs to targets outside a mount

### Commands

- [`board foreign add`](#board-foreign-add): Make a foreign ref to a target outside a record's tree
- [`board foreign list`](#board-foreign-list): List foreign refs and the state of each target
- [`board foreign seen`](#board-foreign-seen): Record each target's blob now

## `board foreign add`

Make a foreign ref to a target outside a record's tree

### Arguments

- `<TARGET>`: The record or file referred to, such as /projects/board. Required.
- `--into <PATH>`: Where the referring record is, or will be, such as /notes/tasks/fix. Required.

Effects: additive, idempotent, closed-world.

## `board foreign list`

List foreign refs and the state of each target

### Arguments

- `<FOLDER>`: List only the foreign refs under this folder, such as /notes
- `--changed`: List only the foreign refs whose target changed
- `--limit <N>`: Print at most this many rows, up to 10000; without it, text prints at most 20. Default: `100`.
- `--all`: Print every row

### Columns

- `state`: The target now against the blob the ref keeps: `same`, `changed`, `missing`, or `unreachable` when no board read is the target's.
- `path`: Where the board names the foreign ref, such as /notes/foreign/board-1a2b3c4d.
- `target`: The target's board URI.
- `at`: The target's path as this board names it, or null when this board does not reach the target's board.
- `seen`: When the ref's blob was recorded, in UTC.

### Columns that `--long` adds

- `blob`: The blob the ref keeps.
- `now`: The target's blob now, or null when it has none.
- `why`: Board's code for why the target is unreachable, or null.

Effects: read-only, closed-world.

Text: one line per row, `<STATE> <PATH> <TARGET> at <AT> seen <SEEN>`; --fields and --long print a table.

## `board foreign seen`

Record each target's blob now

### Arguments

- `<PATH>`: Each foreign ref's path, such as /notes/foreign/board-1a2b3c4d. Required. Takes more than one value.

Effects: destructive, idempotent, closed-world.

Writes: applies all items or none.

## `board plugin`

Work with plugins

### Commands

- [`board plugin list`](#board-plugin-list): List the installed plugins, their capabilities and whether this board enables them
- [`board plugin find`](#board-plugin-find): List the installed plugins' capabilities, or those that match every filter
- [`board plugin enable`](#board-plugin-enable): Enable an installed plugin: write the schemas it ships, then name it in .board/board.json
- [`board plugin findings`](#board-plugin-findings): Run the check of each enabled installed plugin, keep its findings for board check, and exit 1 on a finding
- [`board plugin copy`](#board-plugin-copy): Copy a built-in plugin's starlark code into the board to customise it
- [`board plugin check`](#board-plugin-check): Check that a plugin's starlark code parses and defines each capability
- [`board plugin run`](#board-plugin-run): Run a capability of a board's own plugin

## `board plugin list`

List the installed plugins, their capabilities and whether this board enables them

### Arguments

- `--limit <N>`: Print at most this many rows, up to 10000; without it, text prints at most 20. Default: `100`.
- `--all`: Print every row

### Columns

- `status`: `ok`, or `degraded` when the plugin has a problem. Text adds the problem's code, which JSON holds in `code`.
- `name`: The plugins directory's entry, or the name the board enables.
- `version`: An installed plugin's version.
- `enabled`: Whether this board's configuration enables the plugin.
- `offers`: The names of the capabilities the plugin offers; `board plugin find --capability <name>` describes each.

### Columns that `--long` adds

- `description`: What an installed plugin's manifest says the plugin does.
- `message`: Why the plugin's manifest was refused.
- `schemas`: Each schema an enabled plugin ships that the board lacks or holds differently, as its `type`, `path` and `code`.

Effects: read-only, closed-world.

Text: one line per row, `<STATUS> <NAME> [<VERSION>] <ENABLED>[: <PROBLEMS>][ offers <COUNT> command(s)]`; --fields and --long print a table.

## `board plugin find`

List the installed plugins' capabilities, or those that match every filter

### Arguments

- `--capability <CAPABILITY>`: Only capabilities of this name
- `--meta <FILTERS>`: `<key>=<value>`: the capability's metadata, or else its plugin's, holds this string. Takes more than one value.
- `--limit <N>`: Print at most this many rows, up to 10000; without it, text prints at most 20. Default: `100`.
- `--all`: Print every row

### Columns

- `plugin`: The plugin that offers the capability.
- `capability`: The capability's name; `board call <plugin>.<capability>` runs it.
- `enabled`: Whether this board's configuration enables the plugin.
- `description`: What the capability does.

### Columns that `--long` adds

- `title`: The capability's title for people.
- `version`: The plugin's version.
- `annotations`: MCP's hints about the capability, such as `readOnlyHint`.
- `timeout`: The capability's time limit in seconds, when it sets its own.
- `env`: The variables of Board's environment the capability also receives.

Effects: read-only, closed-world.

Text: one line per row, `<PLUGIN>.<CAPABILITY> <ENABLED> <DESCRIPTION>`; --fields and --long print a table.

## `board plugin enable`

Enable an installed plugin: write the schemas it ships, then name it in .board/board.json

### Arguments

- `<NAME>`: The installed plugin's name, as `board plugin list` shows it. Required.

Effects: additive, idempotent, closed-world.

## `board plugin findings`

Run the check of each enabled installed plugin, keep its findings for board check, and exit 1 on a finding

### Arguments

- `<PATH>`: List only the findings at or beneath this logical path, such as /tasks; a check of one path keeps nothing
- `--limit <N>`: Print at most this many rows, up to 10000; without it, text prints at most 20. Default: `100`.
- `--all`: Print every row

### Columns

- `logical`
- `kind`
- `code`
- `hint`

Effects: additive, idempotent, open-world, runs a program the caller names.

Text: one line per row, `<ENTRY>`; --fields prints a table.

## `board plugin copy`

Copy a built-in plugin's starlark code into the board to customise it

### Arguments

- `--name <NAME>`: The built-in plugin whose shipped code to copy. Required.

Effects: additive, not idempotent, closed-world.

## `board plugin check`

Check that a plugin's starlark code parses and defines each capability

### Arguments

- `--name <NAME>`: The plugin: the board's copy at `/plugins/<name>/`, else the code Board ships. Required.

Effects: read-only, closed-world.

## `board plugin run`

Run a capability of a board's own plugin

### Arguments

- `--name <NAME>`: The board's plugin at `/plugins/<name>/`. Required.
- `--capability <CAPABILITY>`: The capability its record offers. Required.
- `--input <INPUT>`: The capability's input as a JSON object; `{}` when left out. Default: `{}`.

Effects: destructive, not idempotent, open-world, runs a program the caller names.

## `board call`

Call a plugin's capability

### Arguments

- `<TARGET>`: `<plugin>.<capability>`, such as tasks.available. Required, or give `--capability` in its place.
- `--capability <CAPABILITY>`: The capability of the one enabled plugin that offers it. Required, or give `<TARGET>` in its place.

Effects: destructive, not idempotent, open-world, runs a program the caller names.

## `board query`

Run one read-only SQL statement over the index

### Arguments

- `<SQL>`: One read-only SQL statement, quoted as one argument. Required.
- `--limit <N>`: Print at most this many rows, up to 10000; without it, text prints at most 20. Default: `100`.
- `--all`: Print every row

Effects: read-only, closed-world.

Text: one line per row, `<ENTRY>`.

## `board search`

Find the records a query matches

### Arguments

- `<QUERY>`: The query, quoted as one argument, such as 'budget type:question -from:me'
- `--filters`: List the filters and the short type names a query can use, and run no search
- `--after <CURSOR>`: Start after the result this cursor names, which the last page printed as `next`
- `--limit <N>`: Print at most this many rows, up to 1000; without it, text prints at most 20. Default: `50`.
- `--all`: Print every row

Effects: read-only, closed-world.

## `board skills`

Install or list the skills Board ships

### Commands

- [`board skills install`](#board-skills-install): Write the skills built into this binary into a skills directory
- [`board skills list`](#board-skills-list): List each skill this binary ships and each Board folder in a skills directory

## `board skills install`

Write the skills built into this binary into a skills directory

### Arguments

- `--dir <DIR>`: The skills directory, such as \~/.agents/skills; \~/.claude/skills when left out
- `--plugins <NAMES>`: Act only on these plugins' skills, such as tasks,evals. Takes more than one value.
- `--force`: Move a folder or symlink at a skill's name that is not Board's to \<dir\>/.board-backups/\<name\>-\<time\>, which agents do not load
- `--limit <N>`: Print at most this many rows, up to 10000; without it, text prints at most 20. Default: `100`.
- `--all`: Print every row

### Columns

- `state`: The folder's state.
- `name`: The skill's name, which names its folder, or a backup's path within the skills directory.
- `path`: The folder, in the skills directory as given.

Effects: destructive, idempotent, closed-world.

## `board skills list`

List each skill this binary ships and each Board folder in a skills directory

### Arguments

- `--dir <DIR>`: The skills directory, such as \~/.agents/skills; \~/.claude/skills when left out
- `--plugins <NAMES>`: Act only on these plugins' skills, such as tasks,evals. Takes more than one value.
- `--limit <N>`: Print at most this many rows, up to 10000; without it, text prints at most 20. Default: `100`.
- `--all`: Print every row

### Columns

- `state`: The folder's state.
- `name`: The skill's name, which names its folder, or a backup's path within the skills directory.
- `path`: The folder, in the skills directory as given.

Effects: read-only, closed-world.

## `board commands`

Describe Board's commands

### Commands

- [`board commands list`](#board-commands-list): List a branch of Board's commands with their arguments, examples and effects

## `board commands list`

List a branch of Board's commands with their arguments, examples and effects

### Arguments

- `<PATH>`: The names of the commands below the root that lead to the branch, such as `books list`. Takes more than one value.
- `--limit <N>`: Print at most this many rows; without it, text prints at most 20. Default: `25`.
- `--all`: Print every row

### Columns

- `path`: The command line that runs the command, such as `shelf books list`.
- `about`: The command's one-line description, or its full description when it has no one-line description.

Effects: read-only, closed-world.

## `board schemas`

Describe the JSON documents that Board prints

### Commands

- [`board schemas list`](#board-schemas-list): List the JSON documents that Board prints, with a description of each
- [`board schemas show`](#board-schemas-show): Print the JSON Schema of each document

## `board schemas list`

List the JSON documents that Board prints, with a description of each

### Arguments

- `--limit <N>`: Print at most this many rows; without it, text prints at most 20. Default: `25`.
- `--all`: Print every row

### Columns

- `id`: The document's id, such as `shelf/books-list/v1`, which `schemas show` takes.
- `kind`: output when a command prints the document with its schema id, unwrapped when a command prints it without the envelope that holds its schema id, and file when it is a file format that users write and no command prints.
- `form`: stream when a command prints the document as a stream, one document on each line as each row arrives, and document when a command prints it once or it is a file format.
- `description`: What the document holds, in one line.

### Columns that `--long` adds

- `commands`: The command lines that print the document. It is empty for the failure document, which every command prints when it fails with --json, and for a file format.

Effects: read-only, closed-world.

Text: one line per row, `<ID>`; --fields and --long print a table.

## `board schemas show`

Print the JSON Schema of each document.

It also prints the schema of each record type a built-in plugin ships, as `board plugin enable` writes it, which `board schemas list` does not list.

### Arguments

- `<ID>`: The ids of the documents that `schemas list` lists, or of the record types the built-in plugins ship, separated by spaces. Required. Takes more than one value.

### Columns

- `id`: The document's id, such as `shelf/books-list/v1`.
- `schema`: The document's 2020-12 JSON Schema.

Effects: read-only, closed-world.

## `board self`

Review Board's own use, from its usage log

### Commands

- [`board self usage`](#board-self-usage): Report the patterns in Board's usage log where callers waste effort
- [`board self figures`](#board-self-figures): Work with the figures of each command in Board's usage log
- [`board self runs`](#board-self-runs): Work with each run in Board's usage log

## `board self usage`

Report the patterns in Board's usage log where callers waste effort

### Arguments

- `--since <DURATION>`: How far back to read the usage log, such as 12h, 7d or 2w. Default: `7d`.
- `--log <FILE>`: Read this usage log instead of the tool's own
- `--exclude-program <NAME>`: Leave out the runs that a program with this name marked, such as a test runner. Takes more than one value.
- `--limit <N>`: Print at most this many rows; without it, text prints at most 20. Default: `25`.
- `--all`: Print every row

### Examples

Report the findings of the last 7 days.

```sh
board self usage
```

Report the findings of the last day.

```sh
board self usage --since 1d
```

### Columns

- `finding`: What the pattern is.
- `runs`: The runs that show the pattern.
- `command`: The command path below the tool's name, such as `books show`, or the tool's name for its root command.
- `suggestion`: What the pattern suggests, or the figure that raised it.

Effects: read-only, closed-world.

## `board self figures`

Work with the figures of each command in Board's usage log

### Commands

- [`board self figures list`](#board-self-figures-list): List the figures of each command in Board's usage log

## `board self figures list`

List the figures of each command in Board's usage log

### Arguments

- `--since <DURATION>`: How far back to read the usage log, such as 12h, 7d or 2w. Default: `7d`.
- `--log <FILE>`: Read this usage log instead of the tool's own
- `--exclude-program <NAME>`: Leave out the runs that a program with this name marked, such as a test runner. Takes more than one value.
- `--context <LABEL>`: Keep only the runs that reported this context, such as project. Takes more than one value.
- `--limit <N>`: Print at most this many rows; without it, text prints at most 20. Default: `25`.
- `--all`: Print every row

### Examples

Print the figures of each command over the last 7 days.

```sh
board self figures list
```

### Columns

- `command`: The command path below the tool's name, such as `books show`, or the tool's name for its root command.
- `runs`: The runs that did not print a help page.
- `help_pages`: The runs that printed the command's help page.
- `help_before`: The help pages that each run's session read since its last run that printed no help page, summed over the runs.
- `failed`: The runs that failed.
- `p50_out_bytes`: The median of the bytes that the runs wrote to standard output, by the nearest-rank method, or null when no run printed a result.
- `p95_out_bytes`: The 95th percentile of the bytes that the runs wrote to standard output, or null when no run printed a result.

### Columns that `--long` adds

- `refused`: The runs whose command line was refused.
- `p50_ms`: The median of the runs' wall time in milliseconds, by the nearest-rank method, or null when every run printed help.
- `p95_ms`: The 95th percentile of the runs' wall time in milliseconds, or null when every run printed help.
- `cut_short`: The runs whose output a listing or stream cut short, because it showed fewer rows than its total or the output budget stopped it.
- `typed_full`: The runs that typed `--full`.
- `typed_all`: The runs that typed `--all`.
- `typed_long`: The runs that typed `--long`.

Effects: read-only, closed-world.

## `board self runs`

Work with each run in Board's usage log

### Commands

- [`board self runs list`](#board-self-runs-list): List each run in Board's usage log, grouped by session
- [`board self runs export`](#board-self-runs-export): Print the records of Board's usage log after a run, oldest first

## `board self runs list`

List each run in Board's usage log, grouped by session

### Arguments

- `--since <DURATION>`: How far back to read the usage log, such as 12h, 7d or 2w. Default: `7d`.
- `--log <FILE>`: Read this usage log instead of the tool's own
- `--exclude-program <NAME>`: Leave out the runs that a program with this name marked, such as a test runner. Takes more than one value.
- `--context <LABEL>`: Keep only the runs that reported this context, such as project. Takes more than one value.
- `--limit <N>`: Print at most this many rows; without it, text prints at most 20. Default: `25`.
- `--all`: Print every row

### Examples

Print each run of the last 7 days, grouped by session.

```sh
board self runs list
```

Print every run of the last day.

```sh
board self runs list --since 1d --all
```

### Columns

- `session`: The run's session, numbered from 1 in the order of each session's first run in the listing's window.
- `step`: The run's place in its session, from 1.
- `command`: The command path below the tool's name, such as `books show`, or the tool's name for its root command.
- `exit`: The run's exit code, or null when the run ended before it exited.
- `code`: The code of the run's failure or refusal, such as `shelf::books::not_found`, or null when the run recorded none.
- `ms`: The run's wall time in milliseconds.
- `out_bytes`: The bytes that the run wrote to standard output, or null when the run did not reach `finish`.

### Columns that `--long` adds

- `at`: When the run ended, in RFC 3339 to the second in UTC, such as `2026-10-11T11:56:40Z`.
- `caller`: The coding agent's id, such as claude-code, person or unknown.
- `flags`: The names of the flags that the caller typed, never their values.
- `help`: Whether the run printed a help page.
- `truncated`: Whether a listing or stream cut the run's output short.
- `trace`: The id of the W3C trace that the run belongs to, as 32 lowercase hex digits.
- `run`: The run's own span id, as 16 lowercase hex digits, which its child runs name as their parent.
- `parent`: The span id of the run's caller, as 16 lowercase hex digits, or null when the run started a new trace.
- `lock_ms`: The milliseconds that the run spent waiting to take locks, or 0 when the tool reported none.
- `context`: The label of the place where the run took place, or null when the tool reported none.

Effects: read-only, closed-world.

## `board self runs export`

Print the records of Board's usage log after a run, oldest first

### Arguments

- `--after <RUN>`: Print only the records after the run with this span id, the `run` of the last record an earlier export printed
- `--log <FILE>`: Read this usage log instead of the tool's own

### Examples

Print every line of the usage log as JSON.

```sh
board self runs export --json
```

Print the records after the last run that an earlier export printed.

```sh
board self runs export --json --after 00f067aa0ba902b7
```

### Columns

- `gap`: Whether records may be missing before this one, because the run that `--after` named is no longer in the log, so the export printed every record the log holds. Only the first line of an export can be true.
- `record`: The record with every field and value that the usage log stores, including the run's span id under `run`, which `--after` takes, and the keyed hashes of the run's session and command line.

Effects: read-only, closed-world.

Output: one row per line as each arrives, and --json prints one JSON document per line.

Text: one line per row, `<RUN>  <COMMAND>  <EXIT>  [after a gap]`; --fields prints a table.
