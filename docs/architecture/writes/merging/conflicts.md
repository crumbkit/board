# Conflict records and the merge lifecycle

For each path where the merge could not keep both sides, the merge commit also holds a `board/conflict/v1` record at
`conflicts/<name>.json`, where `<name>` is the hash of the path and of the
three blobs in dispute (the ancestor's and each side's, or `-` for none),
with the two sides' ids in sorted order, so two clones that merge the same
pair with the sides swapped make one name. The
same conflict has the same name, so a record already in the merge is kept as
it is, and a later conflict at the same path, over other content, has a record
of its own that leaves the earlier one alone. The record holds:

- `path` and `kind`, one of `both_changed`, `edit_delete` or `file_directory`.
- `kept`, `local` or `remote`, the side whose content is in the file.
- `base`, the ancestor's blob, or null when the ancestor had no file.
- `local` and `remote`, each with the `blob` (null when that side held no
  file), the `commit` that last changed the path on that side, and its `author`
  as `Name <email>`.
- `$id`, a fresh record id, in a board whose ids are on. board-ops gives the
  root repository the draw puts use when it opens a board whose ids are on
  (crates/board-ops/src/board.rs::Board::give_ids), and sync writes no `$id`
  without that draw or when the draw gives none. The name ignores the `$id`.
  Sync does not look the drawn id up: a fresh id is held elsewhere about once
  in 2^64 draws, and `board check` reports one that is as
  `board::id::duplicate`.

After the merge tree is built, `kept` in each record under `conflicts/` is
set to the side whose blob the merged tree holds at the record's path. This
matters when two clones merged each other's conflict, so the record that
survived came from the other clone's point of view. A record whose path holds
neither side's blob, for example after a frontmatter merge, keeps the `kept`
it was written with.
Correcting `kept` keeps the record's `$id` exactly as it was, and changes
nothing else. A malformed `$id` is kept too, for `board check` to report as
`board::id::malformed`. When the board's ids are on, correcting a record
that holds no `$id` gives it a fresh one, as a put of that record would.
The correction runs only on a merge the sync goes on to write, so a
guarded sync that refuses corrects no record and draws no id.

Entries under `conflicts/` are never the subject of a conflict. When both
sides hold different bytes at one `conflicts/` path, the remote's are kept,
and when one side changed or deleted a record and the other did not, the
change is taken; neither writes a record. Two clones that make the same
conflict, then merge each other's work, therefore stay at one record.

## Lifecycle

| From | Event | To | Owner |
| --- | --- | --- | --- |
| merging a pin | remote pin descends from local | remote pin taken | sync |
| merging a pin | local pin descends from remote | local pin taken | sync |
| merging a pin | neither descends | remote pin taken | sync |
| merging a pin | either commit missing from the child | remote pin taken, conflict record | sync |
| merging a text file with frontmatter | only one side changed the frontmatter | that side's frontmatter, body line-merged | sync |
| merging a text file with frontmatter | both sides changed the frontmatter differently | remote frontmatter, body line-merged, conflict record | sync |
| merging any file | both sides added the path with different content, and either starts with frontmatter | remote file, conflict record | sync |
| merging a text file | both sides added the path with different content, and neither starts with frontmatter | both texts, remote first | sync |
| merge tree built | a conflict record's path holds one side's blob | the record's `kept` names that side | sync |
| conflict found, ids on | no record at its path | record written with a fresh `$id` | sync |
| conflict found, ids off | no record at its path | record written without `$id` | sync |
| `kept` corrected, ids on | the record holds no `$id` | record rewritten with a fresh `$id` | sync |
| checking | git state reports a merge, rebase, cherry-pick or revert | refused (`board::sync::merging`) | a person finishes or aborts it |
| note write | sync refused `merging` | write fails with `notes::board::refused` (`code` field `board::sync::merging`) | a person finishes or aborts the operation, then writes again |
| task write | sync refused `merging` | the put refuses, and the write fails with `tasks::board::refused` (`code` field `board::put::locked`) | a person finishes or aborts the operation, then writes again |
| `notes.daily` | sync refused `merging` | the note is returned as the clone holds it, with `unsynced` set to `board::sync::merging` | a person finishes or aborts the operation |

Every decision above is made while the merge tree is built in memory, before
integrate writes a file, so the clone is left as [merging.md](../merging.md) describes it after a kill.
