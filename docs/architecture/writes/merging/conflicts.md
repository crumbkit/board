# Conflict records and the merge lifecycle

For each path where the merge could not keep both sides, the merge commit also holds a `board/conflict/v1` record at
`conflicts/<name>.json`, where `<name>` is the hash of the path and of the
three blobs in dispute (the ancestor's and each side's, or `-` for none),
with the two sides' ids in sorted order, so two clones that merge the same
pair with the sides swapped make one name. The
same conflict has the same name, so a record already in the merge is kept as
it is. A later conflict at the same path, over other content, replaces any
earlier `board/conflict/v1` receipt for that path instead of accumulating
duplicates. During a sync merge, Board also removes prior `board/conflict/v1`
receipts under `conflicts/` when their target path is cleanly resolved
(including clean mount-pin resolution or a clean merge) or when the receipt is
stale (the file in the resulting tree was deleted cleanly or no longer matches
either `local.blob` or `remote.blob`). Non-conflict or malformed files under
`conflicts/` are left alone. The record holds:

- `path` and `kind`, one of `both_changed`, `edit_delete` or `file_directory`.
- `kept`, `local` or `remote`, the side whose content is in the file.
- `base`, the ancestor's blob, or null when the ancestor had no file.
- `local` and `remote`, each with the `blob` (null when that side held no
  file), the `commit` that last changed the path on that side, and its `author`
  as `Name <email>`.

After the merge tree is built, `kept` in each record under `conflicts/` is
set to the side whose blob the merged tree holds at the record's path. This
matters when two clones merged each other's conflict, so the record that
survived came from the other clone's point of view. A record whose path holds
neither side's blob, for example after a frontmatter merge, keeps the `kept`
it was written with.
Correcting `kept` changes nothing else in the record. The correction runs
only on a merge the sync goes on to write, so a guarded sync that refuses
corrects no record.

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
| merging a pin | either commit missing from the child | remote pin taken | sync |
| merging a text file with frontmatter | only one side changed the frontmatter | that side's frontmatter, body line-merged | sync |
| merging a text file with frontmatter | both sides changed the frontmatter differently | remote frontmatter, body line-merged, conflict record | sync |
| merging any file | both sides added the path with different content, and either starts with frontmatter | remote file, conflict record | sync |
| merging a text file | both sides added the path with different content, and neither starts with frontmatter | both texts, remote first | sync |
| merge tree built | a conflict record's path holds one side's blob | the record's `kept` names that side | sync |
| conflict found | no record at its path | record written | sync |
| checking | git state reports a merge, rebase, cherry-pick or revert | refused (`board::sync::merging`) | a person finishes or aborts it |
| `tasks.sync` | sync refused `merging` | the other clones are synced, then refused (`tasks::sync::failed`), naming the clone's mount with `board::sync::merging` | a person finishes or aborts the operation, then syncs again |

Every decision above is made while the merge tree is built in memory, before
integrate writes a file, so the clone is left as [merging.md](../merging.md) describes it after a kill.

## Listing and clearing conflict records

`board conflicts list` lists the `board/conflict/v1` records under `/conflicts/`
with each target `path`, `kind`, `kept` side, record path, and per-path counts,
with optional `--path <path>` filtering. `board conflicts clear` removes chosen
conflict records (by record path, `--path <path>`, or `--all`) in one commit
through Board's normal write path, leaving malformed or non-conflict files alone.
