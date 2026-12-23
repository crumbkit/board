# Foreign refs

A typed reference resolves in the tree that holds its record, so a record
in a mount cannot name a path outside that mount. A foreign ref stands for
such a target inside the record's own tree, and says whether the target
changed since the ref was made or last marked seen.

## The record

A foreign ref is a `board/foreign/v1` record at `/foreign/<slug>` in the
tree that holds the referring record. Board ships its schema in
crates/board-model/types/board/foreign/v1.schema.json and reads it as the
Rust type `ForeignRecord` in crates/board-model/src/foreign.rs.

| Field | Meaning | Shape |
| --- | --- | --- |
| `target` | The record, file or mounted repository referred to, as a board and a path in it | `BoardUri`, `board://~<id>/<path>`, or `board://<origin>/<path>` when the board has no id |
| `blob` | The target's git blob when the ref was made or last marked seen; for a mounted repository, its pointer record's blob | `ObjectId` |
| `seen` | When `blob` was recorded, in UTC | `Timestamp` |

The slug is the target's last path segment without its extension, `-`,
and the first 8 hex digits of the SHA-256 of `target`, such as
`board-1a2b3c4d`. One target therefore has one path in each tree.

## Making one

`board foreign add <target> --into <path>`, and `board.foreign(target,
into)` in Starlark, take the target's path in this board and the path of
the record that will name it. When that record is in a mount and the
target is outside it, Board gives the foreign ref's path, `/foreign/<slug>`,
for the record to store, and writes the ref in the mount's tree with
`--expect none`. A second call writes nothing. A record in the board's own
tree, or a target in the same mount, gets the target's path as that tree
names it, and no ref is written. The Starlark builtin queues the write with
the plugin's other writes, and the reach check admits it whatever the
plugin declares, because Board made it.

A mount point, such as `/repos/<name>`, is a target too. Its ref keeps the
blob of the mount's pointer record, `repos/<name>.json` in the tree that
holds the mount, and its `at` is the mount point. Each `board mount update`
rewrites that record, so the ref reads `changed` after it; `changed` fails
no command. Any other folder is refused.

| Code | When |
| --- | --- |
| `board::foreign::not_found` | nothing is at the target |
| `board::foreign::folder` | the target is a folder that is not a mount point; the hint names the mount the folder is in, when it is in one |
| `board::foreign::unnamed_board` | the board has no board id and its repository no origin, so no URI names the target |
| `board::foreign::taken` | the slug's path holds a ref to another target, or something else |

## Reading the state

Each read compares the ref's `blob` with the target now. The state is
computed on every read and never stored.

| State | Meaning |
| --- | --- |
| `same` | The target holds the blob the ref keeps |
| `changed` | The target holds another blob |
| `missing` | The target's board was read and nothing is there, or a folder that is not a mount point is |
| `unreachable` | No board read is the one the URI names, or it could not be read; `why` holds Board's code |

A URI that names this board, by its id or its origin, is read through this
board, a mount at its pinned commit included, so a target in a mount
changes only after `board mount update`. Any other URI is found through
the known boards, then this board and its mounts, as
[uris.md](../paths/uris.md) says.

`board foreign list [<folder>] [--changed]` lists each foreign ref in the
board and its mounts with `target`, `state`, `at` (the target's path as
this board names it, or null) and `seen`. A ref whose target is
`missing` or `unreachable` reports a problem: those refs list first, and
the command exits 1, so it can serve as a check. A `changed` target is
no problem. `board get` of a ref in Starlark
adds `foreign: {state, at, now}`, and `board refs` adds ` foreign=<state>`
to a `from` line that reaches one, with `foreign` in its JSON.

## Marking seen

`board foreign seen <path>...` records the blob each target holds now, in
one commit that expects each ref as it was read, and prints that commit;
a ref changed since then is `board::put::stale`. A ref whose target is
unchanged is left as it is. A path that is no foreign ref
(`board::ref::wrong_type`), or whose target is missing
(`board::foreign::not_found`) or unreachable (Board's code for why),
refuses the whole command, and nothing is written.

## Not covered

A target named by URL or by name alone, foreign referrers in the `to`
lines of `board refs`, fetching another board, and `board check` resolving
targets. A plugin that needs the records naming a target scans
`board/foreign/v1` records and reads `at`.
