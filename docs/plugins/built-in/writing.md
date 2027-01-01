# Writing a built-in plugin

This file holds detail for docs/plugins/built-in.md. A built-in plugin is a
shipped folder of Starlark code. docs/plugins/starlark.md says what the code
can call, and its Shipped folders section says how the build embeds the
folder.

## The folder

Make `plugins/<name>/`:

- `plugin.json` is the manifest: `$type`, `name`, `version`,
  `description`, `metadata`, `types` and `capabilities`, with `programs`
  when the code runs a program and `needs` when it calls another plugin.
  Each string field of a capability's `inputSchema` uses a shared shape,
  such as `BoardPath` for a path, and `xtask/tests/shapes.rs` checks it.
- `types/<name>/<kind>/v<n>.schema.json` holds each record schema,
  committed. A type's namespace is the plugin's name. Each string field
  uses a shared shape (docs/architecture/records/shapes.md), and
  `xtask/tests/shapes.rs` checks every committed schema.
- `main.star` defines one function for each capability. Other `.star`
  files of the folder are loaded by name.
- `SKILL.md` and `README.md`. The manifest's `description` equals the
  skill's frontmatter `description`.

Then wire it in:

1. In `crates/board-plugins/Cargo.toml`, add the feature `<name> = []`.
2. In `crates/board-cli/Cargo.toml`, add `<name>` to `default` and
   `<name> = ["board-plugins/<name>"]`.
3. Name the plugin in docs/plugins/built-in.md and docs/plugins.md.

## Tests

`crates/board-cli/tests/built_in_*/<name>.rs` calls each capability
through the binary on a `board_scenario` board, and shows that it answers
the same from a warm index as from a cold one (STANDARDS.md 19). It splits
into `<name>/` beside it when it passes the line limit. The help goldens
under `src/tests/help/examples/` list the plugin in `plugin list` and
`plugin find`; `SNAPSHOTS=overwrite` rewrites them.

## Porting a plugin

- Keep each schema's bytes, so a board that already enables the plugin
  needs no `plugin enable`.
- Keep each capability's input, output, messages and codes where the
  Starlark host allows them, and list every one it drops in the pull
  request.
- Measure the port on a scratch copy of a large board. A Starlark call
  frees nothing during the call and has no memory cap, so a huge value can
  exhaust memory and end the command. It reads at most 32 MiB from the host,
  and past that the whole call is refused.
- Search the repository for the plugin's name and its old crate: CI steps,
  the timing bench, `xtask/tests/shapes.rs` and STANDARDS.md.
- Say the net production lines for Rust and for Starlark in the pull
  request.
