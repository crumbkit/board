# A board's own id

This file holds detail for docs/architecture/records/ids.md: the id that
names a board, where it is written, and its lifecycle.

A board's id is 26 lowercase Crockford base32 characters that spell 128
random bits, spelled as a record id is (`BoardId` in
crates/board-model/src/id/board.rs). It holds no folder name, path or time.
It is `board_id` in the `min_board` object of `.board/board.json`, beside
`version`, `built` and `ids` (docs/architecture/writes/minimum.md). The
config is committed and pushed, so every clone of a board holds the same
id. `Config::board_id` reads it, and a built-in plugin reads it through
`Host::board_id`, or another board's through `Host::board_id_at`.

A Board from before the key reads a `min_board` that holds it as one it
cannot read. It still reads the board, and refuses every write and sync
with `board::config::min_board_unreadable`. This Board reads a `board_id`
that is not an id, such as one a hand edit broke, the same way: reads
work, and every write and sync is refused with
`board::config::min_board_unreadable` until the file is restored.

## Who names boards by it

- Autosync matches each board's status entry by its id, or by its canonical
  path when it has none, and a failing board's task ends with `Board id:
  <id>`, or `Board path: <path>` (plugins/autosync/README.md).
- A URI `board://~<id>/<path>` resolves to the board that holds the id, as
  below.

## The `board_id` key

An object `min_board` that holds only `board_id` names no floor. The put
that raises `min_board` keeps the key, and so does every other writer of
the config, since the put check below refuses one that drops it. A Board
from before the key reads it as a `min_board` it cannot read
(docs/architecture/writes/minimum.md), as it reads `ids`.

## URIs by id

A URI `board://~<id>/<path>` names the board by its id in place of its
origin (docs/architecture/paths/uris.md). A `~`
begins no GitHub owner and no host name, so such a URI never reads as an
origin. It resolves to the board whose id is `<id>`, read in the same
rounds as a URI by origin, and two clones of one board are ambiguous as
two clones of one origin are.

| Code | When |
| --- | --- |
| `board::uri::not_found` | no board read holds the id the URI names |
| `board::uri::invalid` | the text after `~` is no board id |

## States of a board

| State | Meaning | Entered by | Left by |
| --- | --- | --- | --- |
| no id | `min_board` holds no `board_id`; the board matches nothing that names boards by id, and autosync names it by its canonical path | every board made before the key | `board init` for a new board, or a put of `/.board/board` that adds the key |
| id held | `min_board` holds `board_id`, which never changes | init or a put that adds the key | nothing in Board: a put and a sync whose merge would change it are refused; a hand edit can change it, which Board does not detect unless the id is malformed |

Owners: `board init` (crates/board-ops/src/init.rs) writes the id. Every
other config writer, such as `plugin enable`, keeps it, and the put check
enforces that: a put of `/.board/board` that drops or changes a held
`board_id` is refused with `board::config::board_id_changed` before it
commits, whichever writer sends it (`Board::keep_board_id`, called from
`write_all`).

## States of a machine's Board for a board with an id

| State | Meaning | Recovery |
| --- | --- | --- |
| reads the key | reads and writes as usual | none |
| predates the key | reads work; every write and sync is refused with `board::config::min_board_unreadable` | install the release that reads the key |

## Events

- `board init` writes `{"min_board": {"board_id": "<id>"}}` into each new
  board. When the system's random source cannot be read, it makes a board
  without one and says so in a note.
- Another clone pulls the config through autosync. An older Board there
  reads the board and refuses writes until it is upgraded.

## Crash points

| Crash point | State left | Recovery | Fault test |
| --- | --- | --- | --- |
| The commit lands and the push does not | the id exists on one Mac; nothing elsewhere refers to it yet | autosync pushes it on its next round | none in this change |
| Two clones each add an id before either pulls | each commit holds a different id; the second clone to sync would merge to the id pushed first | a plain sync is refused before HEAD moves with `board::config::board_id_changed`, naming both ids; a guarded sync, which autosync runs, is refused first with `board::sync::conflicted`, because both sides changed `.board/board.json` and a sync takes a JSON file whole; either way HEAD, the index, the working tree and the remote-tracking ref stay as they were; in the clone whose id should go, take the remote's `.board/board.json` with `git checkout <remote>/<branch> -- .board/board.json`, commit it with git and sync again | `a_sync_that_would_change_the_board_id_its_clone_holds_is_refused_naming_both_and_moves_nothing` and `a_guarded_sync_where_both_clones_changed_the_settings_is_refused_as_a_conflict` in crates/board-tree/src/tests/merging.rs |
| The other Mac, on an older Board, changes the settings before it pulls the id | the remote's `.board/board.json` holds no id, and the clone that holds one would merge to none | a plain sync takes the remote's file and puts the held id back: `min_board` is the clone's when the remote left it as the merge base held it, and the remote's with `board_id` added when the remote changed it to an object; any other `min_board` is refused with `board::config::board_id_changed`, and the recovery is the one above, with the held id put back into `min_board` before the commit; a guarded sync is refused with `board::sync::conflicted` when both sides changed the file, and a plain sync then merges it | `a_sync_that_brings_settings_with_no_board_id_keeps_the_id_its_clone_holds` and `a_sync_that_brings_settings_with_no_board_id_and_a_changed_text_floor_is_refused` in crates/board-tree/src/tests/merging.rs |
| A hand edit leaves `board_id` malformed | reads work; every write and sync is refused with `board::config::min_board_unreadable` | `board log /.board/board` names the last good commit; `git checkout <commit> -- .board/board.json` restores it | `a_malformed_board_id_keeps_reads_and_restoring_the_file_from_its_log_lets_writes_run` in crates/board-cli/src/tests/id.rs |
| A writer drops or changes the id | nothing written, `board::config::board_id_changed` | keep the key | crates/board-ops/src/put/tests/board_id.rs |

## Invariants

- A board holds at most one id, and Board never changes a held one: a put
  and a sync whose merge would change it are refused, and a merge that
  takes settings holding no id keeps the held one, as a clone with no id
  takes the remote's.
- A board with no id matches nothing that names boards by id.
- A clone of a board holds the same id, because it is the same board.

## What is not built yet

Preferences that name boards by id, an id inside `autosync/board/v1`, and a
command that gives a copied board a fresh id are later changes.
