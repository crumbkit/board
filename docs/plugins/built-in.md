# Built-in plugins

This file holds detail for docs/plugins.md about how Board calls compiled-in
plugins. [`autosync`](built-in/autosync.md), `artifacts`, `ask`, `boundary`, `plans`, `evals`, `runs`,
[`handoff`](built-in/handoff.md), [`journeys`](../../plugins/journeys/README.md), `lead`, [`lint`](../../plugins/lint/README.md), [`loops`](../../plugins/loops/README.md), [`projects`](built-in/projects/README.md), `prompts`, `review`, `rules`, `tasks` and [`workflow`](built-in/workflow/README.md) are built in.
[built-in/writing.md](built-in/writing.md) says how to write one.

- A built-in plugin is a shipped folder, `plugins/<name>/`, behind an empty
  feature `<name> = []` of `board-plugins` that board-cli enables by
  default. The build embeds its `plugin.json`, schemas and `main.star` as a
  `board_ops::Folder` (docs/plugins/starlark.md, Shipped folders). No
  built-in plugin is a Rust crate any more.

## The traits

`board-ops` defines two public traits.

- `Plugin` (`Sync`):
  - `manifest()` returns the same `Manifest` that `plugin.json` parses into,
    with `run` empty or absent.
  - `schemas()` returns the schema shipped for each declared type. A declared
    type without a compiling schema is `board::plugin::bad_manifest`.
  - `call(host, capability, input)` returns the output, or a `PluginError`
    with `code`, `message`, `fields` and `hint`, as `board/error/v1` holds
    them. The hint becomes the refusal's `hint`.
  - `starlark()` gives the plugin's shipped starlark code as a `Shipped`:
    its source, the summary `board plugin copy` writes, the function for
    each capability, the plugin's own types and the attribute of each
    program it declares. A plugin that gives one calls
    `board_ops::run_shipped` from `call`, which runs the shipped code and
    warns when the board holds its own copy, which only `board plugin run`
    runs (docs/plugins/starlark.md).
    A shipped folder gives one when it has `main.star`.
- `Host`, what Board offers during a call:
  - `query(sql, limit)` runs SQL as `board query` does, with the caller's
    index cache. `Limit::rows(n)` takes 1 to 10,000 rows; `Limit::ALL` every
    row. There is no byte budget.
  - `refs(paths, absent)` answers each path as `board refs` does, with no
    fields or limit, `get_each(paths)` reads each as `board get` does, and
    `log(path)` reads a path's commit history as `board log` does. Each
    resolves paths in one snapshot of the working tree (or HEAD for `log`)
    and `refs`/`get_each` return one answer per path in order, so one path's
    refusal does not stop the others. None has a byte budget.
  - `capabilities()` lists each enabled plugin's capabilities as
    `("<plugin>.<capability>", read_only)` from each manifest's annotations.
  - `put(lines)` writes the lines of one `board put --batch`, as JSON
    values, as that command does under `BOARD_PLUGIN`: the same checks,
    `expect`, refusals and report, one commit or nothing. It is checked as
    the plugin `BOARD_PLUGIN` names, else the called one, so it is refused
    what only a person writes: `.board/`, a path that is not ASCII, and a
    link or mount.
    `put_traced` writes them as `put` does, ending the commit's message
    in the `Board-Plugin:` trailer of starlark code.
  - `call` and `call_traced` act as the plugin's own `board call` does,
    `elsewhere` reports when a path lies in a mounted board that enables
    the calling plugin, and `foreign` plans and reads foreign refs
    ([built-in/elsewhere.md](built-in/elsewhere.md)).
  - `warn(refusal)` says a walk over many records passed over a path. Board
    prints each distinct warning on stderr after the call, whether it
    answers or is refused, and records it nowhere.
  - `settings()` gives `now`, the time the call started, `day_start` and
    `caller`, from `BOARD_DAY_START` and `BOARD_CALLER_DIR`, and
    `utc_offset`, the local clock's seconds east of UTC, which board-cli
    reads from `TZ` or the system with jiff. It also gives
    `environment`, the variables a program declared by the plugin sees, the
    capability's `env` among them. A built-in plugin reads no environment
    of its own.
  - `caller_remote()` reads the `origin` of the git repository holding
    `caller`, as `git remote get-url origin` there gives it, from git's
    config through board-tree, so no process starts. It is `Outside`
    without a caller or a repository, `Url`, or `Unread` with why the
    repository gave none.
  - `run(process)` starts a program; `run_hiding`, which implementors
    override, starts one without some variables; `run_each_hiding` runs up
    to 8 at a time; and `board_root` gives the board's repository path
    ([built-in/running.md](built-in/running.md)).
- `board_ops::agent` starts a clean-context model agent, the argv a person
  names in a variable, through `Host::run_hiding` in an empty directory. An
  unset variable is `<plugin>::agent::not_set`, and one that holds no argv
  is `<plugin>::agent::invalid`. `board.run` starts an agent through it and
  reports one that fails as it reports any program
  ([starlark.md](starlark.md), Programs).

## Registration

`Board::build_in` takes a static list of plugins. Built-in plugins are the
only plugins `plugin list` and `plugin find` expose; a board enables them by
name.

## Calling

`board call` chooses a plugin, checks the board's copies of its schemas,
and validates input and output. A built-in plugin runs in Board's process as
Starlark code (see [starlark.md](starlark.md) for its evaluation limits and
the `run_deadline` and `program_timeout` codes for declared programs). It
must not panic: a panic ends Board's run instead of refusing the call. Its
refusal carries an empty `stderr`. The `plugin.call` phase of a run's trace
includes the queries it makes and the processes it runs, and `started` counts
none of those processes.
