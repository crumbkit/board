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
signing runs `board -C <the board's canonical root> changes signed-rounds`
and gives the owner both that command and the line it prints, because the
line names the folder the agent ran in. After the edit the owner runs that
command directly and checks that `state` is on and that `why` says the file
lists this board by its device and inode.

## Reading the setting

board-ops's `signed_rounds` module reads the setting on each run and
caches nothing. `Host::signed_rounds_file` gives the file's path and the
root's identity, and the changes plugin reads the board the run is in. A
host that names no file, a host that found no owner's home in the passwd
entry, and a host that names no board root read every board on. A process
can make its own passwd lookup fail, for example by denying itself the
lookup service under `sandbox-exec`, so a failed lookup reads on, naming
`changes::signed_rounds::unreadable`. Such a run has no signer either, so
its owner checks stay unmet.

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
4. When Board makes the host for a plugin call, before the plugin reads
   any record, it takes the identity of the root path the host reads the
   board through, which `Board::open` canonicalised: it canonicalises that
   path again, then opens it once with `O_NOFOLLOW` and takes `st_dev`,
   `st_ino` and the file system's name from that descriptor. `O_NOFOLLOW`
   covers only the path's last component, so a link put above the root
   between the canonicalisation and the open is followed. A path that no
   longer canonicalises to itself, because a link now stands at it or
   above it, or a root that cannot be opened, reads on while the file lists
   any board.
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
file or its folder can make that board read off, apart from the stated
limit below. Every write inside any
board, every Board command, every environment variable, the index cache, a
mount and a path alias leave it on, and every unreadable or ambiguous input
reads on. A leftover `/settings/signed-rounds` record from an earlier
design is ignored.

## The root checked twice

When the file lists any board, the first check is the identity taken when
Board makes the plugin call's host. For a top-level call that is before the
change record, its flow and `changes owed`'s queries are read. A nested
read-only call, such as the `changes.next` that `github.merge` runs, shares
its caller's snapshot of the board, which the caller may have taken before
the nested call's first check. After the gates' last read,
`signed_rounds::confirm` opens the same root path again the same way. When
the path no longer canonicalises to itself, no longer opens as a folder,
or opens to another device or inode, the run refuses with
`changes::signed_rounds::moved` and judges nothing. `confirm` also finds
again which board holds the change, and refuses with the same code when a
mount now reaches it that did not when Board read the setting, or the
other way round. `changes owed` judges each change with the setting of the
board that holds it and checks after each change.

Stated limit: Board's repository layer opens the board by its path, and
gix opens objects, refs and the index by path on every access, so Board
cannot read through the descriptor it checked. From `Board::open` to the
call's last write, the root path, and any mount at the change's path, may
lead to another folder at any moment other than the two checks, and Board
does not see it. Any process that can rename the folder at the root path,
or a folder above it, or put a link there, can do this, including in a
folder the agent owns. Two forms follow. A board put at the path after the
first check, with the first folder put back before the second, has its
records judged with the setting of the folder seen at the checks. A board
put at the path after `confirm` receives the call's writes, such as
`changes.advance`'s phase write, because Board writes through the root path
and does not check the root's identity when it writes. In a nested
read-only call, records the caller read before the nested call's first
check are judged with the setting of the folder seen at the nested call's
checks. A mount written and removed again between the reading and
`confirm` is not seen either. The owner accepted this limit
(/projects/board/answers/20261201T1258Z-b7a5).

## What each input can do

| Input | Who can write it | Missing | Unreadable, over 64 KiB, linked, malformed or over 1,000 entries | Edited |
| --- | --- | --- | --- | --- |
| signed-rounds.json | the owner (signing-files) | all off | all on, `changes::signed_rounds::unreadable` | the owner's file |
| `.config/board` folder | the owner | all off | all on | the owner's file |
| passwd entry | root; any process can make its own lookup fail | all on; no signer either | all on | not by agents |
| `HOME`, XDG variables, index cache, records in boards | the caller | not read | not read | no effect |
| run's root path, firmlinks, `/private/tmp` | the caller | refused | on | identity still matches |
| mount reaching the change | board writers | unused | on | on |
| root identity; a file system that is not local | the file system | on | on while any board is listed | path still matches |
| path flipped mid-run | the caller | n/a | a link at the path reads on; checked when the host is made and after the reads; a change refuses with `moved` | another folder at the path between the checks, or when the call writes, is not caught |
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
  output marks the old entry stale. Its gates therefore pass on labelled
  answers, and its commits can then be merged, pushed or synced into the
  listed board with git or `board sync`; a folder whose `.git` file names
  the listed board's git directory shares its branch, so its commits land
  there with no merge. A board moved within its volume keeps its identity
  and stays on, and a folder placed at the old path reads on by its path.
- A copy's gates, and the gates of any board the file does not list, pass
  on labelled answers for every effect they gate, including `board github
  push`, `pr-create` and `merge` of the same pull requests. `board github
  merge` run from a copy of a listed board merges the pull request on
  GitHub, and the merged code reaches every checkout of the repository.
  The setting protects only the listed board's own records.
- A run under another passwd home, such as in a container, reads that
  home's file.
- A dotfile manager that links the file or its folder reads every board
  on; the output names the link.
- The tests do not prove that agents leave the file alone.
