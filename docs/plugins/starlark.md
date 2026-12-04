# Plugins written in starlark

This file holds detail for docs/plugins.md. A plugin's capabilities can be
starlark code that Board runs in its own process, with no files, environment,
processes, network or `load`. The code is one file whose top-level functions
are the capabilities: a function takes the input the capability's schema
admitted and returns a dict its output schema must admit, with `_` for `-`
in its name.

Code comes from one of three places, and every plugin runs the same way
whichever it is.

- **Shipped.** A built-in plugin can ship its code in the binary and run it
  from its `call`, keeping its manifest, schemas and types in Rust. No
  built-in plugin ships starlark code yet; plugin_starlark.rs in board-cli's
  tests registers one.
- **A board's copy.** `board plugin copy --name <name>` writes
  `/plugins/<name>/plugin`, a `board/plugin/v1` record that `customises`
  the plugin, and `/plugins/<name>/main.star`. Calls of that plugin then
  run the copy, warning with `board::plugin::customised` and its blob.
  Removing `/plugins/<name>/` restores the shipped code.
- **A board's own plugin.** A record that lists `capabilities` instead,
  each with its `input` and `output` schemas and `read_only`, runs through
  `board plugin run`.

## Reach and review

Plugin code never signs, sees no credential, never reaches a protected
path (`board::plugin::protected`), and writes only its declared types
(`board::plugin::undeclared_write`). Neither check nor any limit is a
security boundary: a plugin is reviewed before its code reaches a board.
[starlark/reach.md](starlark/reach.md) says which paths are protected,
which types a plugin may write, and how the review runs.

## Writes

The queued writes commit once the function returns, as one `board put
--batch` through `Host::put_traced`: the same checks, expects and refusals,
one commit or nothing. The commit message ends with the trailer
`Board-Plugin: <name>@<blob>`, the blob of the source that made the writes,
so every write traces to the plugin version that made it. The output schema
is checked before this commit. A run that ends any other way writes nothing
it queued.

A capability the code calls with `board.call` is not part of that commit.
It runs and commits at once, and its commits carry the calling plugin's
trailer unless the called plugin's own starlark code traces them. A process
plugin's own `board put` commits without the trailer. When the run is
refused after the call, the called capability's commit stays.

## Commands

| Command | Does |
| --- | --- |
| `board plugin list` | gives each plugin with starlark code the blob of its source |
| `board plugin copy --name <name>` | copies a built-in plugin's shipped code into the board; refused with `code_exists` when the board holds one, `code_missing` when no built-in plugin ships it |
| `board plugin check --name <name>` | parses the code and checks it defines a function for each capability, naming the line of a syntax error |
| `board plugin run --name <name> --capability <c> [--input '<json>']` | runs a board's own plugin, with the input `{}` when left out; a copy that customises a plugin shipping no starlark code is `code_invalid`, as `plugin check` refuses it, and a copy of shipped code is `run_customised`, since `board call` runs it |

[starlark/builtins.md](starlark/builtins.md) lists the builtins and the
limits of a call, [starlark/lifecycle.md](starlark/lifecycle.md) the states
of a run and of the review before a plugin is written, with their crash
points, and [starlark/upkeep.md](starlark/upkeep.md) how the vendored
interpreter is kept current.
