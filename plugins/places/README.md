# places

A Board plugin that joins an mxv workspace on one machine to the Board change
and the projects it works on. `attach` writes a change join, `detach` removes
one, `attach-project` and `detach-project` do the same for a project join,
`list` prints every machine's joins with the workspace's status, and `here`
names the workspace the caller is in and its joins.

## Enabling

Board has the plugin built in, so nothing is installed:

    board plugin enable places

- Enabling writes the schemas it ships to `.board/types/places/`.
- Each command reads and writes the board it runs in. Joins belong in the
  personal board, so callers run `board --personal places ...`.

## Records

`places/workspace-change/v1` is one join at
`/places/<machine>/<workspace>/changes/<change-name>`, such as
`/places/quokka/fix-login/changes/fix-login`:

```json
{
  "$type": "places/workspace-change/v1",
  "workspace": "/places/quokka/fix-login",
  "change": "/changes/fix-login",
  "workspace_id": "0123456789abcdef0123456789abcdef",
  "since": "2026-11-20T09:00:00Z",
  "by": {"program": "claude-code"}
}
```

- `workspace` is a reference to the join's own grandparent directory,
  `/places/<machine>/<workspace>`. `board refs` on that directory lists the
  workspace's joins.
- `change` is a reference to a `changes/change/v2` record. `board refs` on the
  change lists every workspace joined to it, on every machine.
- `workspace_id` is the mxv workspace's id when the join was written: 32
  lowercase hex digits.
- `since` is when the join was written, in UTC to the second.
- `by` is who attached it, when the call says.
- The record holds no absolute path, branch, port or state. mxv owns those
  values.

`places/workspace-project/v1` is one project join at
`/places/<machine>/<workspace>/projects/<name>`, such as
`/places/quokka/fix-login/projects/board`. It holds `workspace`,
`workspace_id`, `since` and `by` as a change join does, and `project` in
place of `change`:

- `project` is always `/projects/<name>.md`, a reference to a
  `projects/project/v1` record. For a project that is still only a folder
  at `/projects/<name>/`, the reference dangles until the folder gets its
  record, and `board check` reports it.
- One workspace may join several projects, and a change and a project of
  the same name.

## The machine label

- The label is the second segment of every join's path.
- It comes from the first of these that names anything: `BOARD_MACHINE`, the
  first line of `~/.config/board/machine`, `scutil --get LocalHostName`, then
  `hostname -s`.
- The name is lower-cased, and each run of characters other than `a` to `z`
  and `0` to `9` becomes `-`. A `-` at either end is dropped.
- Joins of other machines reach the board through git and stay under their
  own machine's directory.

## Capabilities

`attach --change <path> [--workspace <name>]`:

- It runs `mxv list --all --json --fields name,id,path,problem` with 10
  seconds to answer.
- The workspace is the live one `--workspace` names, or the one whose
  directory holds the directory `board` was started in.
- It refuses a change path that holds no `changes/change/v2` record.
- With no join at the path, it writes one with a put that expects nothing
  there.
- With a join to the same change and the same id, it writes nothing and
  reports `written` false.
- With a join to the same change and another id, it rewrites the join with the
  new id and reports `replaced` true.
- `session`, `program`, `person` and `agent` fill `by`.
- The output holds `path`, `machine`, `workspace`, `change`, `workspace_id`,
  `written` and `replaced`.

`detach --change <path> [--workspace <name>]`:

- With `--workspace` it runs no mxv. Without it, it finds the workspace as
  `attach` does.
- It removes the join when it joins the workspace to that change, and
  reports `removed` false otherwise.
- A join at the path to another change with the same last segment stays in
  place, `removed` is false, and a `places::detach::other_change` warning
  names that change.
- The output holds `path` and `removed`.

`attach-project --project <name> [--workspace <name>]`:

- `--project` takes the project's name, such as `board`, or its path,
  `/projects/board.md`. Anything else is `places::call::bad_input`.
- It finds the workspace as `attach` does.
- It refuses unless `/projects/<name>.md` is a `projects/project/v1` record
  or `/projects/<name>/` is a folder.
- A second run with the same id writes nothing and reports `written` false.
  A new workspace of the same name rewrites the id and reports `replaced`
  true.
- `session`, `program`, `person` and `agent` fill `by`.
- The output holds `path`, `machine`, `workspace`, `project`,
  `workspace_id`, `written` and `replaced`.

`detach-project --project <name> [--workspace <name>]`:

- With `--workspace` it runs no mxv. Without it, it finds the workspace as
  `attach` does.
- It removes the join and reports `removed` false when none was there.
- The output holds `path` and `removed`.

`here`:

- It runs `mxv list` and finds the live workspace whose directory holds the
  caller's directory.
- The output holds `machine`, `workspace`, `workspace_id`, `changes` and
  `projects`. Outside every workspace, `workspace` and `workspace_id` are
  null and both lists are empty; that is not a refusal.
- `changes` holds each change join's `path` and `change`; `projects` holds
  each project join's `path`, `name` and `project`.
- Only joins holding the workspace's current id are listed, so a workspace
  mxv prints with no id lists none.
- When mxv fails, it refuses with mxv's code.

`list [--machine <label>] [--project <name>] [--archived] [--limit <n>] [--all true]`:

- It reads every machine's change joins and project joins with one query
  each, their changes with one read and their projects with one read.
- `--machine` keeps one machine's joins. A label with no joins lists none.
- A join of this machine gets its status from mxv. A join of another
  machine is `unknown`, and mxv is not asked about it.
- When it reads a join of this machine, it runs `mxv list` and
  `mxv list --archived`, each with `--all --json --fields name,id,path,problem`.
- A join whose workspace is `archived` is left out unless `--archived` is
  given. A `gone` or `unknown` workspace's join is listed.
- `--project` keeps that project's joins and leaves out every change join.
  It takes a name or a path, as `attach-project` does.
- `limit` is 1 to 10,000 and 100 by default, for each kind of join. `all`
  returns every join.
- Each row holds `path`, `machine`, `workspace`, `workspace_id`, `since`,
  `change` and `status`.
- `change` holds `path`, `title` and `phase`. Title and phase are null when
  the change cannot be read, and a warning says why. When the path holds a
  directory or a record of another type, the warning is
  `places::change::wrong_type`.
- Each project row holds `path`, `machine`, `workspace`, `workspace_id`,
  `since`, `project` and `status`. `project` holds `name`, `path`, `title`
  and `status`; title and status are null for a folder project.
- A join the plugin cannot read is left out with a warning.
- The output holds `machine`, this machine's label, `joins`, `total` and
  `truncated` for change joins, and `projects`, `projects_total` and
  `projects_truncated` for project joins. The totals count the rows shown
  before the limit, so archived joins left out are not counted.

Workspace statuses:

- `live`: a live workspace of that name has the join's id.
- `replaced`: a live workspace of that name has another id.
- `archived`: no live workspace has that name, and an archived one of that
  name has the join's id.
- `gone`: no workspace of that name is live or archived.
- `unknown`: mxv prints no id for the live workspace of that name, or no
  live one exists and the archived ones of that name have no id or another
  id, or the join is another machine's.

Every capability is given `BOARD_MACHINE`, `MXV_ROOT` and `XDG_STATE_HOME`.

## Codes

- `places::machine::unnamed`: no source gives a label.
- `places::mxv::failed`: mxv is not on PATH, did not start, exited non-zero,
  ran past 10 seconds, printed more than 16 MiB, or printed no `mxv/list/v1`
  document.
- `places::mxv::no_id`: mxv is older than 0.4.0. It refused
  `--fields name,id,path,problem` for naming `id`, or printed rows with no
  `id`.
- `places::mxv::cut`: mxv's listing says `truncated` even with `--all`.
- `places::workspace::no_id`: mxv prints a null `id` for the workspace
  `attach` found. The message names mxv's `problem` when the row has one.
- `places::workspace::outside`: no `--workspace`, and no workspace holds the
  caller's directory.
- `places::workspace::not_found`: no live workspace has the name given.
- `places::change::not_found`: nothing is at the change's path.
- `places::change::wrong_type`: the change's path holds a directory or a
  record of another type. `list` gives it as a warning and keeps the row.
- `places::project::not_found`: neither `/projects/<name>.md` nor the folder
  `/projects/<name>/` is there.
- `places::project::wrong_type`: `/projects/<name>.md` holds another record
  type. `list` gives it as a warning and keeps the row.
- `places::call::bad_input`: `--project` is neither a name nor
  `/projects/<name>.md`.
- `places::detach::other_change`: a warning. The join at the path belongs to
  another change with the same last segment, so `detach` leaves it.
  `fields.change` names that change.
- `places::attach::taken`: the path holds a join to another change with the
  same last segment. `fields.change` names it.
- `places::record::unreadable`: the record at the join's path is not a join
  this plugin reads. `fields.path` names it.
- `places::board::refused`: Board refused a read or a write. `fields.code`
  holds Board's code.
- `places::call::unknown_capability`: the plugin offers `attach`,
  `attach-project`, `detach`, `detach-project`, `here` and `list`.

## Developing

- The plugin is the crate `crates/board-plugin-places`.
- Its `types/` directory holds the joins' schemas as committed goldens, which
  a test compares with what `WorkspaceChange` and `WorkspaceProject`
  generate.
  `SNAPSHOTS=overwrite` rewrites it.
- The crate's tests run each capability over a real board with a host that
  answers for mxv, `scutil` and `hostname`.
- The tests through the binary are in
  `crates/board-cli/src/tests/built_in/places.rs`. They put a stub `mxv` first
  on the PATH the plugin's processes see, and set `BOARD_MACHINE`.
