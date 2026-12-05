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

A variable that makes the dynamic loader load other code into Board could
move the file all the same: an interposed library can answer the passwd
lookup with another home. So when Board's own environment sets any `DYLD_`
variable, `LD_PRELOAD`, `LD_AUDIT` or `LD_LIBRARY_PATH`, every board reads
on, naming the variable and `changes::signed_rounds::unreadable`
(`SignedRoundsFile::loaded_by`). This covers only a library named in a
variable that is still set when Board reads its environment: code that
unsets its own variable first, and a Board binary the agent built or
changed itself, are beyond what any check inside Board can see. The same
lookup names the allowed signers file and the signer; the signature checks
do not look at these variables.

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
board's state, why, the listed boards whose folder moved away or did not
answer within 2 seconds (`stale`),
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

1. Board opens the folder above the owner's home, then the home, `.config`,
   `.config/board` and the file, each with `O_NOFOLLOW` through the
   descriptor of the folder above it, and reads the file's size and bytes
   through the file's own descriptor (`board_plugin::descriptor::read_below`).
   A rename or a link made after the open changes nothing read. Board
   compares each one's `st_dev`, and on Linux its mount id from `statx`,
   with the folder above it, so a disk image, another file system or a
   bind mount over the home, `.config` or `.config/board`, which an
   unprivileged user can attach with `hdiutil` or in a user namespace,
   cannot hide the file. On Linux, a run whose `/proc/self/uid_map` is not
   the first user namespace's map, or cannot be read from procfs, reads
   every board on, since that namespace's own mounts could hide the file.
2. A missing file or folder reads every board off, and so does a file that
   lists no board. A missing folder or file reads off only when every
   folder above it lies on its parent's device.
3. Any doubt about the file reads every board on, naming
   `changes::signed_rounds::unreadable`: a link at the home, `.config`,
   `.config/board` or the file, one of them on another device than the
   folder above it (the detail names that mount point), a file that is not
   a regular file, is over 64 KiB, cannot be read, does not parse, has
   another `$type` or an unknown field, lists more than 1,000 boards or a
   path that is not absolute and normalised.
4. When Board makes the host for a plugin call, before the plugin reads
   any record, it takes the identity of the root path the host reads the
   board through, which `Board::open` canonicalised, and the identity of
   the common git directory of the repository Board opened there, the
   folder that holds its objects and branches: it canonicalises the root
   path again, then opens it once without following a link at any
   component of the path and takes `st_dev`, `st_ino` and the file system's
   name from that descriptor (`board_plugin::descriptor::identity`). On
   macOS the open passes `O_NOFOLLOW_ANY`; elsewhere Board opens `/` and
   then each component with `O_NOFOLLOW` through the descriptor of the
   folder above it. A path that no longer canonicalises to itself, a link
   at any component when it is opened, or a root that cannot be opened,
   reads on while the file lists any board. It canonicalises the git
   directory's path and opens it the same way.
5. The board reads on when an entry's `device` and `inode` equal its root's,
   or an entry's `path` equals its canonical root.
6. Otherwise, while the file lists any board or Board cannot trust it,
   every board reads on in a call of `board github push`, `github
   pr-create` or `github merge`, and in every call such a call makes, such
   as the `changes.next` that merge runs (`signed_rounds::SENDS`,
   `SignedRoundsFile::called`). These sending effects send work to GitHub,
   which every checkout of the repository trusts. Only `github merge`
   judges owner approval; `push` and `pr-create` are sending effects so
   that the calls they make read on. In a sending effect that reads on:
   - the owner-approval check that a later phase carries from plan counts
     only approvals the owner signed (`gates::revision::carried`);
   - the change's gate also holds a `signed-approval` check, whatever
     checks its flow declares (`gates::revision::signed`). It passes only
     when the owner signed an approval of the change's current plan
     revision, through a round that covers his approving answer or decision
     or his Touch ID `changes.approve`, or of an earlier revision that the
     plan phase's lapse rules keep: a change to the answers, Outcome, Out
     of scope, UX or Data, or an added path that is not a test, doc or
     CHANGELOG path, lapses it. So a change on the `small` flow, one
     reflowed to it, or one on a stored flow version without an owner
     check cannot merge without his signature;
   - `github merge` without `--change` refuses with
     `github::merge::no_change` before gh runs, since it reads no gate,
     and with `--change` a `--number` the change's pull requests do not
     name refuses with `github::merge::other_pull` before gh runs;
   - `github push` and `pr-create` refuse with
     `github::push::default_branch` before git pushes when the branch is
     the default branch on GitHub of the repository origin names, or the
     branch that `git ls-remote --symref origin HEAD` reports as `HEAD`
     after any `insteadOf` rewrite, or when gh or git cannot say which
     branch that is. The lookup and the push are separate git sessions,
     so the lookup asks the repository the push reaches only while git's
     transport is plain (see Limits).

   With no board listed, the sending effects read as every other call
   does, and all three behave as before.
7. Otherwise the board reads on when its repository's common git directory
   is a listed board's: a linked worktree of a listed board, and a folder
   whose `.git` file names a listed board's git directory, read and write
   that board's repository and branches (`signed_rounds::git`). Board finds
   each listed board's common git directory from the entry's path as git
   does: `.git` when it is a folder, or else the folder a `.git` file names
   after `gitdir: `, and then the folder a `commondir` file there names. It
   compares device and inode, so a listed board whose `.git` folder was
   moved and replaced by a `.git` file still matches. It also compares the
   device and inode that `refs`, `refs/heads`, `packed-refs` and `objects`
   in the run's git directory lead to with those in each listed board's
   (`signed_rounds::PARTS`), so a git directory of its own whose branches
   or objects are links or hard links to a listed board's reads on. A run
   whose git directory holds any of those four as a symbolic link reads on
   in doubt, wherever the link leads. A run whose common git directory
   lies directly in a listed board's folder, as the listed board's own git
   directory renamed there does, reads on as well. A run whose own git
   directory Board cannot find reads on while the file lists any board,
   naming
   `changes::signed_rounds::unreadable`. A listed board still at its path
   whose git directory Board cannot find reads every other board on. Board
   checks the entries on another thread and waits at most 2 seconds
   (`signed_rounds::MOST_WAIT`); an entry not checked by then, such as one
   on a network volume that does not answer, reads every other board on.
   The listed board itself matches at step 5 and waits for none of this.
8. A board the file does not list reads on when its root is on a file
   system other than apfs, hfs, ext4, xfs, btrfs, zfs or tmpfs, whose
   device and inode Board cannot trust, while the file lists any board.
9. Otherwise the board reads off.

The changes plugin reads the setting of the board that holds the change. A
change reached through a mount reads on while the file lists any board
(`SignedRounds::through_mount`), and the detail says to run
`board -C <holding root>`, which reads that board's own setting.

Invariant: once the owner lists a board in the file, only an edit of that
file or its folder can make that board's own root read off, apart from the
stated limits below. Every write inside any board, every Board command,
every environment variable, the index cache, a mount and a path alias leave
it on, and every unreadable or ambiguous input reads on. A linked worktree
of the board, and a folder whose `.git` file names the board's git
directory, read on while Board finds that git directory from the entry's
path as git does, or it lies directly in the board's folder, or its
`refs`, `refs/heads`, `packed-refs` or `objects` are the run's. While the
file lists any board, every board reads on in `board github push`,
`pr-create` and `merge`, Board merges a pull request only for a named
change whose current plan the owner signed, and it pushes no default
branch. A leftover `/settings/signed-rounds` record from
an earlier design is ignored.

## The root checked twice

When the file lists any board, the first check is the identity taken when
Board makes the plugin call's host. For a top-level call that is before the
change record, its flow and `changes owed`'s queries are read. A nested
read-only call, such as the `changes.next` that `github.merge` runs, shares
its caller's snapshot of the board, which the caller may have taken before
the nested call's first check. After the gates' last read,
`signed_rounds::confirm` opens the same root path again the same way, and
canonicalises and opens the common git directory's path again. When the
root path no longer canonicalises to itself, no longer opens as a folder,
or opens to another device or inode, or the git directory's path leads to
another folder, the run refuses with `changes::signed_rounds::moved` and
judges nothing. `confirm` also finds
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
| a mount on the home, `.config` or `.config/board`, a bind mount included | any user (`hdiutil`, a user namespace) | n/a | all on, `changes::signed_rounds::unreadable`, names the mount point | all on |
| a Linux user namespace other than the first | any user (`unshare -U`) | n/a | all on, `changes::signed_rounds::unreadable` | all on |
| passwd entry | root; any process can make its own lookup fail | all on; no signer either | all on | not by agents |
| `DYLD_` variables, `LD_PRELOAD`, `LD_AUDIT`, `LD_LIBRARY_PATH` | the caller | file read | all on, `changes::signed_rounds::unreadable` | all on |
| `HOME`, XDG variables, index cache, records in boards | the caller | not read | not read | no effect |
| run's root path, firmlinks, `/private/tmp` | the caller | refused | on | identity still matches |
| run's `.git` file or folder, linked worktree | the caller | on while any board is listed | on while any board is listed | on when the git directory is a listed board's or lies directly in a listed board's folder |
| run's `refs`, `refs/heads`, `packed-refs`, `objects` | the caller | not compared | on while any board is listed | on when one leads to a listed board's, or is a symbolic link |
| a listed board's `.git` and `commondir` | board writers | every other board on | every other board on | git directory still matched by device and inode; one moved out of the board's folder is another repository |
| the effect run: `github push`, `pr-create`, `merge` | the caller | n/a | n/a | every board on while any board is listed |
| change's flow or stored flow version | board writers | n/a | n/a | `signed-approval` judged in a sending effect |
| `github merge` input without `--change` | the caller | refused, `github::merge::no_change`, before gh | n/a | n/a |
| `github merge --number` of a pull request the change does not record | the caller | n/a | n/a | refused, `github::merge::other_pull`, before gh |
| default branch from GitHub, and the `HEAD` that `git ls-remote --symref origin HEAD` reports after any `insteadOf` rewrite | GitHub; the caller writes the rewrite and git's transport | push refused, before git | push refused | push of that branch refused, before git; a customised transport can report another repository's `HEAD` (a stated limit under Board's security model, /projects/board/decisions/20261203T2223Z-b36a) |
| mount reaching the change | board writers | unused | on | on |
| root identity; a file system that is not local | the file system | on | on while any board is listed | path still matches |
| path flipped mid-run | the caller | n/a | a link at the path reads on; checked when the host is made and after the reads; a change refuses with `moved` | another folder at the path between the checks, or when the call writes, is not caught |
| another passwd home | a container | its own file | its own file | stated limit |

## Owner answers read inside another plugin's call

A plugin call that another plugin's call makes runs as the outer plugin,
as `board call` sets `BOARD_PLUGIN` for a child, so the `changes.next`
that `github merge` runs asks as the github plugin. The owner's answer to
an effect names the plugin that asked it. So `Host::decided`, which only
reads an answer and asks nothing, reads the answers to the effect the
calling plugin asked and to the effect the built-in whose code runs asked,
such as the changes plugin's `changes.round` (`host/asking.rs`). It reads
both before either counts: a refusal of either refuses, and else the
calling plugin's approval, then the running built-in's, counts. The calling
plugin is the one `BOARD_PLUGIN` names when it is set, which the caller
chooses, and the running built-in otherwise, so a caller chooses whose
answer is read, the plugin the capability names included. Every approval it
reads is still the owner's signature over the same plugin, op, path, board
and content. Without this,
no round and no `changes.approve` the owner signed counted inside `github
merge`, and no change in a listed board could merge. `Host::decide`, which
writes a pending effect, still asks as the calling plugin, so a boundary
override asked inside `github push` is still found there.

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
check's detail and remedy name the board's state. When the owner's file
lists another board and not this one, `github push`, `pr-create` and
`merge` still read this board on, but `changes round` asks nothing for its
records, so only a signed `changes.approve` can clear owner-approval and
signed-approval there. The remedy of each then names only `changes.approve`
(`signed_rounds::rounds_ask_nothing`).

## Limits

- A copy or clone of a board at another path, which has its own git
  directory, or a board moved to another volume, has another identity,
  path and git directory, so its other commands read off; the output marks
  the old entry stale. Its gates pass on labelled answers for `changes
  advance` and the effects other than `github push`, `pr-create` and
  `merge`, and its commits can be merged, pushed or synced into the listed
  board with plain git or `board sync`. A board moved within its volume
  keeps its identity and stays on, and a folder placed at the old path
  reads on by its path. A board moved within its volume no longer matches
  its entry's path, so Board cannot find its git directory, and a linked
  worktree of it reads off until the owner lists it again.
- An agent that moves a listed board's git directory out of the board's
  folder and points the board's `.git` file at another git directory makes
  the moved directory another repository as far as Board can tell: a
  worktree of it reads off, as a copy does, while the listed board itself
  stays on by its identity.
- A run under another passwd home, such as in a container, reads that
  home's file.
- A dotfile manager that links the file or its folder reads every board
  on; the output names the link.
- The loader-variable check sees only a variable still set when Board
  reads its environment. Code that unsets its own variable first, and a
  Board binary that the agent built or changed itself, are beyond what any
  check inside Board can enforce. So are the older release binaries a Mac
  keeps in `~/.local/share/board/releases` and as `board.prev`: they
  predate signed rounds and count labelled answers for every gate,
  `github merge` included, unless the board's `min_board` refuses them.
- A link two levels down in a run's git directory, such as
  `refs/heads/x` leading to a listed board's `refs/heads`, or each
  `objects/<xx>` leading to a listed board's, is not compared: Board
  compares only `refs`, `refs/heads`, `packed-refs` and `objects`
  themselves. Such a run reads off outside the sending effects, and its
  advances cannot be merged by Board on unsigned answers.
- A mount at or above the folder that holds the owner's home is not seen,
  because Board opens that folder, the walk's first, by its path and
  compares only the folders below it with their parents; the tests stub
  device numbers and mount ids and attach no disk image or bind mount. On
  Linux, the uid map check compares only the whitespace-separated fields
  of the procfs file it reads, so another procfs file whose text a process
  controls, such as another process's `comm`, bind-mounted over
  `/proc/self/uid_map` inside a user and mount namespace, can show the
  first namespace's map. That needs a deliberate namespace setup, and is a
  stated limit under Board's security model
  (/projects/board/decisions/20261203T2223Z-b36a). The mount id check
  still sees a bind mount over the home, `.config` or `.config/board`.
- `gh` and `git` run directly, outside Board, are logged in as the owner
  and can push to the default branch or merge a pull request whatever
  signed rounds say. Only a GitHub ruleset on the default branch closes
  that. Board itself runs the first `gh` and `git` on `PATH`, so one placed
  earlier on `PATH` answers Board's lookups and does its pushes as it
  chooses.
- `git ls-remote` and `git push` are separate transport sessions. A
  transport the checkout's config or Board's caller customises, such as
  `core.sshCommand`, `GIT_SSH_COMMAND`, `GIT_SSH`, `ssh.variant`, a
  `<helper>::` or `ext::` URL, or a proxy or TLS override, can answer the
  default-branch lookup from one repository and take the push to another,
  so `github push` and `pr-create` can push the listed repository's
  default branch. This is a stated limit under Board's security model
  (/projects/board/decisions/20261203T2223Z-b36a).
- A process that confines Board, such as with `sandbox-exec` or a seccomp
  filter, can make the open of the owner's file fail as if it were
  missing, and so every board reads off. The owner accepted this limit
  (/projects/board/decisions/20261203T2047Z-7863).
- The owner's signature binds the plan revision, not the head that
  merges or the pull request merged: in land, `changes attach --head` can
  move the change's head, `changes attach --ref` can attach another pull
  request record, and `github merge` merges a pull request the change
  records at that head with gh's `--match-head-commit`.
- The tests do not prove that agents leave the file alone.
