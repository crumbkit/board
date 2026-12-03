# Tiers, reviews and writes

This file holds detail for docs/plugins/starlark.md. It says what each tier
reaches, how a review lifts a plugin to the owner tier, and how its writes
are committed.

## What each tier reaches

Both tiers never sign, see no credential, and never read or write a path
with a `.board` segment, under `/effects/` or `/orders/`, or under the
`effects/` or `orders/` folder at the root of a mount, such as
`/repos/team/effects/` (`board::plugin::protected`). Segments compare without case, and a `.` or
`..` segment is refused too. Both write only the plugin's own types (those of
the built-in plugin a copy customises, and the types its record lists in
`writes`) and anything under `/plugins/<name>/data/`; any other type is
`board::plugin::undeclared_write`. The lower tier calls only capabilities
marked read-only; a call of one that writes is `board::plugin::write_call`.
The owner tier also calls capabilities that write.

## Which tier a plugin runs in

| Code | Tier |
| --- | --- |
| shipped in the binary | owner |
| a board's copy equal to the shipped source | owner |
| a board's plugin whose exact record and source the owner approved | owner |
| any other | lower |

`board plugin review --name <name>` asks the owner, through the
`plugin.review` capability and `Host::decide`, to approve the record and the
source as shown. The approval binds their digest, so any change to either
drops the plugin back to the lower tier, and a later review asks again. A
refused review, or no personal board, counts as not reviewed. `board plugin
list` gives each plugin's tier and the blob of its source.

## Writes

The queued writes commit once the function returns, as one `board put
--batch` through `Host::put_traced`: the same checks, expects and refusals,
one commit or nothing. The commit message ends with the trailer
`Board-Plugin: <name>@<blob>`, the blob of the source that made the writes,
so every write traces to the plugin version that made it. A plugin's writes
keep the call's snapshot expects. The output schema is checked before this
commit. A run that ends any other way writes nothing it queued.

A capability the code calls with `board.call` is not part of that commit.
It runs and commits at once, and its commits carry the calling plugin's
trailer unless the called plugin's own starlark code traces them. A process
plugin's own `board put` commits without the trailer. When the run is
refused after the call, the called capability's commit stays.

## Commands

| Command | Does |
| --- | --- |
| `board plugin copy --name <name>` | copies a built-in plugin's shipped code into the board; refused with `code_exists` when the board holds one, `code_missing` when no built-in plugin ships it |
| `board plugin check --name <name>` | parses the code and checks it defines a function for each capability, naming the line of a syntax error |
| `board plugin review --name <name>` | asks the owner to approve the plugin |
| `board plugin run --name <name> --capability <c> [--input '<json>']` | runs a board's own plugin, with the input `{}` when left out; a copy that customises a built-in plugin is `run_customised`, since `board call` runs it |
