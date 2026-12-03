# Plugins written in starlark

This file holds detail for docs/plugins.md. A plugin's capabilities can be
starlark code that Board runs in its own process, with no files, environment,
processes, network or `load`. The code is one file whose top-level functions
are the capabilities: a function takes the input the capability's schema
admitted and returns a dict its output schema must admit, with `_` for `-`
in its name.

Code comes from one of three places.

- **Shipped.** A built-in plugin, such as `schedules`, ships its code in the
  binary and runs it from its `call`; it keeps its manifest, schemas and
  types in Rust.
- **A board's copy.** `board plugin copy --name schedules` writes
  `/plugins/schedules/plugin`, a `board/plugin/v1` record that `customises`
  the plugin, and `/plugins/schedules/main.star`. Calls of that plugin then
  run the copy, warning with `board::plugin::customised`, its blob and tier.
  Removing `/plugins/<name>/` restores the shipped code.
- **A board's own plugin.** A record that lists `capabilities` instead,
  each with its `input` and `output` schemas and `read_only`, runs through
  `board plugin run`.

The code runs in the owner tier when it ships in the binary, equals the
shipped source, or the owner approved its exact record and source with
`board plugin review`; otherwise in the lower tier, which calls only
read-only capabilities. Writes are queued and committed once, as one put
whose commit ends `Board-Plugin: <name>@<blob>`; a writing capability the
code calls commits at once with the same trailer.

[starlark/builtins.md](starlark/builtins.md) lists the builtins and the
limits of a call, [starlark/tiers.md](starlark/tiers.md) what each tier
reaches and how a review lifts a plugin, and
[starlark/lifecycle.md](starlark/lifecycle.md) the states of a run and of
a review with their crash points, and
[starlark/upkeep.md](starlark/upkeep.md) how the vendored interpreter is kept
current.
