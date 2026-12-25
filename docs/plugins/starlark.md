# Plugins written in starlark

This file holds detail for docs/plugins.md. A plugin's capabilities can be
starlark code that Board runs in its own process, with no files, environment,
processes or network. The code is `main.star`, whose top-level functions are
the capabilities: a function takes the input the capability's schema
admitted and returns a dict its output schema must admit, with `_` for `-`
in its name. A name that Starlark reserves, such as `import`, takes one more
`_`, so `import_` runs it. `main.star` may load the other `.star` files of its plugin
(Modules, below).

Code comes from one of three places, and every plugin runs the same way
whichever it is.

- **Shipped.** A built-in plugin can ship its code in the binary and run it
  from its `call`. A shipped folder (below) does this with no Rust of its
  own; plugin_starlark.rs in board-cli's tests registers a Rust plugin that
  ships code and two folders.
- **A board's copy.** `board plugin copy --name <name>` writes
  `/plugins/<name>/plugin`, a `board/plugin/v1` record that `customises`
  the plugin, `/plugins/<name>/main.star` and each module beside it. Only
  `board plugin run --name <name> --capability <c>` runs the copy (Commands,
  below). `board call`, the short form such as `board plans open`, `board
  check` and a plugin's `board.call` run the shipped code, whoever starts
  them, and warn with `board::plugin::customised` while the board holds a
  file at `/plugins/<name>/plugin`. Removing `/plugins/<name>/` stops the
  warning.
- **A board's own plugin.** A record that lists `capabilities` instead,
  each with its `input` and `output` schemas and `read_only`, runs through
  `board plugin run`. Its name is one that no built-in plugin has: a
  record at a built-in plugin's path is a copy of that plugin, and `board
  plugin run` and `check` refuse it with `board::plugin::code_invalid`,
  which `list` shows on its row, unless it `customises` that same plugin.

## Shipped folders

A folder `plugins/<name>/` that holds `plugin.json` is a shipped plugin. It
holds:

- `plugin.json`, a `board/plugin-manifest/v1` that Board reads as a built-in
  plugin's, so it has no `run`;
- `types/<ns>/<kind>/v<n>.schema.json` for each type the manifest lists;
- `main.star` when the manifest lists capabilities, one function each, and
  any other `.star` file it loads;
- `SKILL.md` and `skills/`, which `board skills install` installs as it
  installs a Rust plugin's.

board-plugins' build script (`build/folders.rs`) embeds each folder whose
Cargo feature is on and registers it in `BUILT_IN` as a `board_ops::Folder`,
whose `call` runs `main.star` through `run_shipped`. A folder's feature is
empty, `<name> = []`; a feature that builds a crate `board-plugin-<name>`
beside a `plugin.json` fails the build, as do a listed type with no schema
file, a schema file no listed type names, capabilities with no `main.star`,
a `.star` file with no capabilities, and a `plugin.json` with no feature. A
folder with no capabilities ships only its schemas and skills.

A manifest's `needs` lists the plugins it needs enabled beside it. `board
plugin list` and `board plugin enable` warn with
`board::plugin::needs_missing`, naming each needed plugin the board does not
enable. Nothing is refused.

## Programs

A shipped plugin's manifest may declare `programs`, each an external program
its code runs with `board.run`. Board freezes the declarations when it reads
the manifest:

```json
"programs": {
  "git-log": {
    "program": "git",
    "args": ["log", "--oneline", {"name": "range", "kind": "pattern", "pattern": "[0-9a-f]+\\.\\.[0-9a-f]+"}],
    "directory": "repo",
    "timeout": 20
  },
  "review": {"agent": "BOARD_REVIEW_AGENT", "timeout": 1740}
}
```

The code names each as `programs.<name>`, with `_` for `-`, in
`out, err = board.run(programs.git_log, repo = root, range = r, stdin = text)`.
Board sets the frozen struct `programs` before it evaluates the module and
typechecks the module's functions, so a misspelt name fails at load with
`board::plugin::code_invalid` and its line. A board's copy of shipped code
declares no programs.

| Field | Says |
| --- | --- |
| `program` | a file name `PATH` finds, or an absolute path; `board` runs the running Board (`BOARD_BIN`), and `gitleaks` the trusted gitleaks, never one on `PATH` |
| `agent` | in place of `program`: the variable holding an agent's argv as a JSON array, which `board_ops::agent` reads; the agent gets `stdin` as its prompt and takes no `args` or `directory` |
| `args` | each a literal string, or a placeholder `{name, kind}`: `path` (absolute, with no `.` or `..` segment), `integer`, or `pattern` with a `pattern` the whole value must match; a `pattern` value never starts with `-`, so code cannot pass an option |
| `directory` | the `path` placeholder naming the working directory; without it, `board` runs in the calling board's root, so it reads that board, and any other program runs in a new empty directory |
| `timeout` | seconds, 1 to 3,600 |

Board runs the program through `Host::run`, with no shell, in its own
process group, and with only Board's passed variables and the capability's
`env`, never `GITLEAKS_CONFIG` or `GITLEAKS_CONFIG_TOML`, even when `env`
lists them. The capability must list an agent's variable in its `env`. `out` is
`{exit, stdout, stderr}`, and a non-zero exit is still `out`. Code parses
JSON output with `json.decode`.

| What fails | Result |
| --- | --- |
| the value is no declared program | `board::plugin::undeclared_program`; the run ends before any process starts |
| a placeholder is missing, unknown or not of its kind | `board::plugin::program_input`, naming it in `fields.placeholder`; the run ends before any process starts |
| the program does not start, or writes over 16 MiB | `(None, err)` with `board::plugin::program_failed` |
| an agent's variable is unset or no argv | `(None, err)` with `<plugin>::agent::not_set` or `invalid` |
| the program passes its own `timeout` before the call's ceiling | its group is killed; `(None, err)` with `board::plugin::program_timeout` |
| the call passes its ceiling | the program's group is killed, and the call ends with `run_deadline`, writing nothing |

A capability's `timeout` in its manifest is its call's ceiling, up to an
hour; evaluation still stops at 30 s. A program stops at the earlier of its
own `timeout` and the call's ceiling. When the two fall at the same
instant, or the program declares no `timeout`, the ceiling stops it.

`pairs = board.run_each(programs.<name>, [{placeholder: value}, ...])` runs
the program once per dict, with no stdin, and gives one `(out, err)` per dict
in the same order. Board fills every dict before it starts any program, so a
dict that fails as the table says ends the run before any process starts.
Board's host runs up to 8 of them at a time, each under its own timeout, so
programs that mostly wait, such as fetches, take about as long as the
slowest one. An agent runs once per dict, one after another. A program
stopped by its own `timeout` gives `program_timeout` in its own pair while
the others carry on; when the call's ceiling stops any of them, the call
ends with `run_deadline`, writing nothing.

## Modules

A module may `load("<file>.star", ...)` another `.star` file of its own
plugin by its bare name, such as `helpers.star`, to keep each source file
short. A loaded module sees the same builtins and `programs`, is
typechecked, and may load other modules. Board reads every module before
the code runs: a name that is no bare `.star` file, such as `../x.star`, a
file the folder does not hold, and a load that closes a cycle each fail
with `board::plugin::code_invalid` at the line of the `load`. The source
limit of 256 KiB counts every module together.

Shipped code's modules are every `.star` file of its folder, which the
build script embeds beside `main.star`. A board's copy loads its modules
from its own `/plugins/<name>/`. A plugin never loads another plugin's
modules.

## Reach and review

A plugin never signs, sees no credential, never reaches a protected
path (`board::plugin::protected`), and writes only its declared types
(`board::plugin::undeclared_write`). Neither check nor any limit is a
security boundary: a plugin is reviewed before its code reaches a board.
[starlark/reach.md](starlark/reach.md) says which paths are protected,
which types a plugin may write, and how the review runs.

## Writes

The queued writes commit once the function returns, as one `board put
--batch` through `Host::put_traced`: the same checks, expects and refusals,
one commit or nothing. The commit message ends with the trailer
`Board-Plugin: <name>@<blob>`, the code blob of the code that made the
writes, so every write traces to the plugin version that made it. The output
schema is checked before this commit. A run that ends any other way writes
nothing it queued.

The code blob is the git blob of a manifest that lists `main.star` and
every module it loads, directly or through another. The manifest has one
line `<blob> <file>` for each file, the file's own git blob and its name,
in file-name order, each line ending in a newline. A module in the folder
that nothing loads is left out, since it cannot change what runs. Editing
any loaded module therefore changes the code blob, and an unchanged copy
of shipped code has the shipped code's blob. `board plugin list` names the same
value. In a folder that
holds `main.star` and the one module `helpers.star`, this gives it:

```sh
for f in helpers.star main.star; do echo "$(git hash-object "$f") $f"; done | git hash-object --stdin
```

A capability the code calls with `board.call` is not part of that commit.
It runs and commits at once, and its commits carry the calling plugin's
trailer unless the called plugin's own starlark code traces them. A process
plugin's own `board put` commits without the trailer. When the run is
refused after the call, the called capability's commit stays.

## Commands

| Command | Does |
| --- | --- |
| `board plugin list` | gives each plugin with starlark code its code blob (Writes); a board's copy that does not parse lists its problem and no blob, since the modules it loads are unknown |
| `board plugin copy --name <name>` | copies a built-in plugin's shipped code and every module into the board in one batch; refused with `code_exists`, writing nothing, when the board holds any file the copy writes, and `code_missing` when no built-in plugin ships it |
| `board plugin check --name <name>` | parses the code and every module it loads and checks it defines a function for each capability, naming the line of a syntax error or a failed `load` |
| `board plugin run --name <name> --capability <c> [--input '<json>']` | runs a board's own plugin, with the input `{}` when left out, or a board's copy of a built-in plugin's code; a copy runs only while the board enables the plugin it customises, as `board call` refuses a plugin it does not enable, checks its input and output against that plugin's schemas, runs within the capability's timeout and runs no programs, and the plugins it calls run their shipped code, which may run the programs their manifests declare, so `commands list` gives its effects as destructive and running a program; a copy that customises a plugin shipping no starlark code is `code_invalid`, as `plugin check` refuses it |

[starlark/builtins.md](starlark/builtins.md) lists the builtins and the
limits of a call, [starlark/lifecycle.md](starlark/lifecycle.md) the states
of a run and of the review before a plugin is written, with their crash
points, and [starlark/upkeep.md](starlark/upkeep.md) how the vendored
interpreter is kept current.
