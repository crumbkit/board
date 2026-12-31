# Beyond the called board

This file holds detail for docs/plugins/built-in.md. It says what a built-in
plugin's `Host` offers beyond reading and writing the called board directly.

- `call(target, input)` runs another capability as the plugin's own
  `board call` does: one call deeper, so `board::plugin::too_deep` stops
  the same nesting, under the `BOARD_PLUGIN` it would set, with only the
  capability's declared `env` among the variables, and the called board's
  root as `caller`. Board chooses, checks and validates it as any call,
  and a refusal comes back as `board call` prints it. `call_traced` runs
  the same call while tracing commits it causes with the calling starlark
  plugin's `Board-Plugin:` trailer. A process plugin it starts leads its
  own process group, as one `board call` starts does, and counts in the
  call's `started`.
- `elsewhere(path, plugin)` reports when `path` lies in another board that
  this board reaches through a mount and that enables `plugin`, returning
  that board's root and the path there (`board.get(..., folder = True)`
  uses it to populate `board`). A host with no board of its own gives none.
- `foreign()` plans and reads foreign refs through the board this host acts
  on, as `board foreign` does, backing `board.foreign` and the `foreign`
  fields on `board.get` and `board.refs`. A host with no board of its own
  gives none.
