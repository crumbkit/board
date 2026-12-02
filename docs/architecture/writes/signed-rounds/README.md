# Signed rounds setting

This file holds detail for [rounds](../rounds/README.md). It says how Board
decides whether a board's owner checks need signed rounds, and what the
changes plugin reads to decide.

## The owner's file

The owner lists the boards whose owner checks need signed rounds in one
file, `.config/board/signed-rounds.json` in the home the passwd entry names,
beside the allowed signers file. board-cli's config module derives its path
as it derives the allowed signers file's, so `HOME` and the XDG variables
never move it. No Board command writes the file.

```json
{"$type": "changes/signed-rounds/v1", "boards": [
  {"path": "/Users/owner/Code/board", "device": 16777234, "inode": 4519021}
]}
```

| Field | Meaning | Type |
| --- | --- | --- |
| `$type` | Shape version | const `changes/signed-rounds/v1` |
| `boards` | Boards whose owner checks need signed rounds | array of at most 1,000 entries |
| `boards[].path` | The board's canonical root when it was listed; matched exactly and shown | `HostPath` (absolute, normalised) |
| `boards[].device` | `st_dev` of the root | integer, 0 to 2^64-1 |
| `boards[].inode` | `st_ino` of the root | integer, 0 to 2^64-1 |

Unknown fields are refused. `board changes signed-rounds` prints the run's
board's state, why, the listed boards whose folder moved away (`stale`),
and this board's entry as one JSON line (`line`). The owner turns a board
on by adding that line to `boards` in an editor, and off by deleting the
line or the file. Neither direction needs a signature: the file's place
protects it, as it protects the allowed signers file, and an agent that can
rewrite it can already replace the owner's key. An agent asked to switch
signing prints the line and asks the owner.

## Reading the setting

board-ops's `signed_rounds` module reads the setting on each run and
caches nothing. `Host::signed_rounds_file` gives the file's path, and the
changes plugin reads the board the run is in.

1. Board opens `.config/board` with `O_NOFOLLOW`, then the file in it with
   `O_NOFOLLOW` through that folder's descriptor, and reads the file's size
   and bytes through the file's own descriptor
   (`board_plugin::descriptor`). A rename or a link made after the open
   changes nothing read.
2. A missing file or folder reads every board off, and so does a file that
   lists no board.
3. Any doubt about the file reads every board on, naming
   `changes::signed_rounds::unreadable`: a link at the folder or the file,
   a file that is not a regular file, is over 64 KiB, cannot be read, does
   not parse, has another `$type` or an unknown field, lists more than
   1,000 boards or a path that is not absolute and normalised.
4. Board canonicalises the run's root, opens it once and takes `st_dev`,
   `st_ino` and the file system's name from that descriptor. A root that
   cannot be opened reads on while the file lists any board.
5. The board reads on when an entry's `device` and `inode` equal its root's,
   or an entry's `path` equals its canonical root.
6. A board the file does not list reads on when its root is on a file
   system other than apfs, hfs, ext4, xfs, btrfs, zfs or tmpfs, whose
   device and inode Board cannot trust, while the file lists any board.
7. Otherwise the board reads off.

The changes plugin reads the setting of the board that holds the change. A
change reached through a mount reads on while the file lists any board
(`SignedRounds::through_mount`), and the detail says to run
`board -C <holding root>`, which reads that board's own setting.

Invariant: once the owner lists a board in the file, only an edit of that
file or its folder can make that board read off. Every write inside any
board, every Board command, every environment variable, the index cache, a
mount and a path alias leave it on, and every unreadable or ambiguous input
reads on. A leftover `/settings/signed-rounds` record from an earlier
design is ignored.

## The root checked twice

When the file lists any board, observe reads the setting before it reads
the gates' records, and `signed_rounds::confirm` opens the root again after
them. When the root's device or inode changed, or the root no longer opens,
the run refuses with `changes::signed_rounds::moved` and judges nothing.
`changes owed` reads the setting once, before every change's records, and
checks the root after each change.

Stated limit: Board's repository layer opens the board by its path, and
gix opens objects, refs and the index by path on every access, so Board
cannot read through the descriptor it checked. A swap of the board folder
and a swap back, both between the two checks, is not caught. The owner
accepted this limit (/projects/board/answers/20261201T1258Z-b7a5). To use
it, a process must rename the owner's board folder twice within one Board
run, and the swapped-in board can only make a listed board read off for
that run.

## What each input can do

| Input | Who can write it | Missing | Unreadable, over 64 KiB, linked, malformed or over 1,000 entries | Edited |
| --- | --- | --- | --- | --- |
| signed-rounds.json | the owner (signing-files) | all off | all on, `changes::signed_rounds::unreadable` | the owner's file |
| `.config/board` folder | the owner | all off | all on | the owner's file |
| passwd entry | root | all off; no signer either | all off | not by agents |
| `HOME`, XDG variables, index cache, records in boards | the caller | not read | not read | no effect |
| run's root path, firmlinks, `/private/tmp` | the caller | refused | on | identity still matches |
| mount reaching the change | board writers | unused | on | on |
| root identity; a file system that is not local | the file system | on | on while any board is listed | path still matches |
| path flipped mid-run | the caller | n/a | checked before and after the reads; a change refuses with `moved` | a swap and swap back between the checks is not caught |
| another passwd home | a container | its own file | its own file | stated limit |

## On a board that is off

On a board that is off, owner checks count what they counted before signed
rounds: an attached answer whose `written_by` or `by.person` is set, and a
decision whose `by.person` is set and that no hook wrote, each for every
record its typed fields name, read without a digest
(`signed_rounds::labelled`). A labelled answer to a `plans/question/v1`
still approves, clears and waives nothing. Signed rounds and a signed
`changes.approve` count in both states. `changes round` lists a record
whose board is off under `not_required` and asks nothing for it, `changes
round --unsigned true` lists nothing for such a board, and the plans mod
drops those answers from its round without a message. A missing owner
check's detail and remedy name the board's state.

## Limits

- A copy, clone or worktree of a board at another path, or a board moved to
  another volume, has another identity and path, so it reads off; the
  output marks the old entry stale. A board moved within its volume keeps
  its identity and stays on, and a folder placed at the old path reads on
  by its path.
- A run under another passwd home, such as in a container, reads that
  home's file.
- A dotfile manager that links the file or its folder reads every board
  on; the output names the link.
- The tests do not prove that agents leave the file alone.
