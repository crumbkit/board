# Signed rounds setting

This file holds detail for [rounds](../rounds/README.md). It says how each board
chooses whether its owner checks need signed rounds, and what the changes
plugin reads to decide.

## The setting

A board keeps the setting at `/settings/signed-rounds`, a
`changes/signed-rounds/v1`:

| Field | Meaning | Type |
| --- | --- | --- |
| `$type` | Record type | const `changes/signed-rounds/v1` |
| `state` | Whether owner checks need signed rounds | `on` or `off` |
| `set` | When the owner was asked; orders the owner's approvals | timestamp |

A board with no record is off.

`board changes signed-rounds` says the board's state and why.
`board changes signed-rounds --state on|off` asks the owner through
Board's `decide`, for the capability `changes.signed-rounds` at
`/settings/signed-rounds`, showing the record it would write. The pending
effect goes to the personal board, as every decide's does, and names the
board's root. Once the owner approves with Touch ID, the same command run
again finds that effect, because it reuses the newest record already asked
for that state, and writes the record. Any agent may ask; only the owner's
approval writes. A pending `off` whose `set` is later than the time Board
asked is never reused, because it would never count. Both directions need
the owner: turning on, because a
board that needs rounds passes no owner check without a signer, and
turning off, so that an agent cannot switch a board off to make its own
answers count. A refused request is asked again with a new record. The
command adds no statement layout and no signing namespace.

## Reading the state

The reading keeps one invariant: Once the owner's approved "on" exists for
a board, only a record the owner signed can make that board read off, and
every unsigned or ambiguous input reads on. The exceptions are edits of the
owner's own files outside Board, which Limits lists. The module doc of
`signed_rounds.rs` lists every input the reading consumes and how each
keeps it.

`signed_rounds::reading::read` reads the state on each run and caches
nothing. A board is on when either:

- its record says `on`; or
- the newest approved `changes.signed-rounds` effect for its root, ordered
  by the `set` its record shows, says `on`. Each effect is confirmed with
  Board's `decided`, which checks the owner's signature.

So rewriting, removing or replaying the record leaves an approved `on` in
force, and only a newer approved `off` turns the board off. A board with no
record whose newest approval says `off` is off. An `off` does not count
when its `set` is more than 10 minutes after the reading clock, or later
than the time Board asked the owner about it (the effect's `asked`), or
when the effect names no such time. The command sets the record before it
asks, in the same run, so an `off` it wrote is never later. Neither the
effect's id nor the owner's signature covers `asked`, so this check holds
only for an effect Board wrote (see Limits). An approval of `off` Board
cannot confirm is passed over and named in the reason. An answered approval
of `on` that Board does not confirm makes the board read on unless a newer
confirmed `off` outranks it. That covers an approval Board cannot confirm
(the allowed signers file is missing, the key was replaced or the signature
check timed out), one `decided` neither confirms nor refuses (for example
because a link at `/settings` moves where `/settings/signed-rounds` lands,
so the effect id no longer matches), a refusal `decided` reports for
another effect id than the stored approval's, which needs no signature and
so cannot be tied to the owner, an answered effect for this board, or
naming no board, that does not parse as an effect of this plugin, and an
answered `on` whose named board cannot be found. An approved `on` whose
`set` does not parse is doubted too, and no `off` outranks it, since
neither can be ordered. These rules make Board fail closed when it cannot
read or confirm an approval. They do not catch an agent that edits the
owner's files on purpose (see Limits).

Any `<id>.json` file under `effects/answered/` in the personal board that
is not an effect Board can read is read as an approval of `on` Board cannot
confirm, whatever board or capability it was for: a file that is not a
plain file or holds more than 8 MiB, more than the largest effect Board
writes, one that is not valid JSON (cut short,
or holding merge conflict markers), a record of another type than
`board/effect/v1`, or an effect that does not parse. This fails closed on
purpose: one such file makes every board read through that personal board
read on, with the unreadable code, until the file is fixed or removed.

An effect belongs to this board when the board it names and this board
are the same directory, by device and inode, so the same directory
reached by another path, such as macOS's `/System/Volumes/Data` firmlink,
still finds its approvals. When the named board cannot be found, an
answered `on` may be this board's, so it reads on; a board the owner
turned on and later deleted therefore keeps every board read through the
same personal board on. Turning that board off before deleting it does
not help, because an `off` for a board that cannot be found is not read.
The owner clears it by removing the approval's file from
`/effects/answered/`, or by making a board at the deleted path again,
which then holds the approval itself and can be turned off there.

`--state` refuses with `changes::signed_rounds::moved` when `/settings` or
`/settings/signed-rounds` is a link or a mount, or when `settings` or
`settings/signed-rounds.json` in the board's folder is a symbolic link,
before it writes any pending effect, so the owner never approves a record
that would land elsewhere.

The owner's approvals are read from the files under `effects/answered/` and
`effects/pending/` in the personal board's folder, as `decided` reads the
owner's answers. They are never read from Board's index, the SQLite cache
kept in the run's cache folder (`XDG_CACHE_HOME`, or `~/.cache`), because a
caller who points `XDG_CACHE_HOME` at a folder it owns can edit that cache.
The personal board is read only when it is the one that
`.config/board/config.json` in the home the passwd entry names also names,
the folder that holds the allowed signers file. `HOME` and the XDG
variables never move that file. So a caller who sets `HOME`,
`XDG_CONFIG_HOME` or `XDG_CACHE_HOME` cannot hide the approvals. Editing
the known boards file itself can (see Limits).

A record Board cannot read (degraded, the wrong type, or not parsing), and
approvals Board cannot read, make the board read on, and the reason names
`changes::signed_rounds::unreadable` with Board's refusal. The approvals
cannot be read when no personal board is named, for the run or in the
owner's known boards file, when the two name different boards, when the
personal board cannot be opened, or when its effect folders cannot be read
or hold more than 100,000 files together. So a machine with no personal
board reads every board on. `--state` then asks nothing and refuses with
`changes::signed_rounds::unasked`.

## What changes with the state

Observe reads the state once with the owner's rounds, whenever an owner
check runs (`phases::observe::covered`). `changes owed` reads it once for
every change it observes. Rounds the owner signed and signed
`changes.approve` approvals count in both states.

On a board that is off, `signed_rounds::apply` adds to what owner checks
count each attached or accepted answer whose `written_by` or `by.person`
is set, and each decision whose `by.person` is set and that no hook wrote,
as before rounds. Each counts for every record its typed fields name,
without a digest. What an answer means is still read only from the typed
fields of the option it chose, so an answer to a `plans/question/v1`
counts as the owner's but approves, clears and concerns nothing, on every
board. A waiver reads the text of the chosen option, so on a board that is
off it does not count a labelled answer to a `plans/question/v1` that no
round covers; a labelled answer to a `plans/question/v2` waives as a
signed one does. `signed_rounds::labelled` is the one place that decides
which labelled records count.

On a board that is on, nothing differs from rounds alone.

A missing owner check's detail and remedy say whether the board is on and
why. `changes round` asks nothing for a record whose board is off and lists
it under `not_required`, and the questions pane drops those answers
without a message. `changes round --unsigned true` lists nothing for a
board that is off.

The gates read the setting of the board that holds the change. `changes
round` reads the setting of the board that holds each record, so a record
kept in a mounted board that is off is not asked for even when the change's
board is on; turn the mounted board on to sign it.

## Crash points

1. The command stops after `decide` writes the pending effect. A rerun
   finds the same record and asks with the same effect id.
2. The rerun stops after the owner approves and before the record is
   written. If the approval says `on`, the board already reads on. If it
   says `off`, the record still says on, so the board reads on until a
   rerun writes the record. Every crash leaves the stricter state.
3. The record is written in one commit, whole or not at all.
4. A read writes nothing; the next run reads again.

## Limits

An agent that can write the owner's files can make a board read off: by
deleting the answered approval, or the effect folders, by a one-field edit
of the answered approval or its seen record (such as `answer` set to
`refuse` in the seen record, or the `op` or `board` of the answered
effect, while the file stays a valid effect), or by
rewriting `personal` in `~/.config/board/config.json` in the passwd home,
once it has also removed the board's record, which needs no signature. A
commit that reaches the personal board through git or `board sync` does the
same. This is the first place where removing an approval loosens a control:
everywhere else in [effects](../effects.md), removing an approval revokes
what it allowed. An agent that writes a pending effect by hand with an
`asked` time it chose, and has the owner approve it, can also date an `off`
ahead. An `on` the owner approves by its id, such as one an agent planted
with `board decide`, counts only by the `set` it shows, so one dated before
a newer approved `off` counts for nothing. Deleting only the seen record
reads on, because `decided` then neither confirms nor refuses the
approval.

The known boards file is an ordinary file that no rule forbids an agent to
write. Pointing its `personal` at a scratch board makes the run and the
owner's file name the same board, which holds no approvals, so the board
reads off with no unreadable code. A Board run under another account,
container or virtual machine that shares the board's folder reads that
home's known boards file, which the agent may own, with the same effect
as rewriting the owner's.

Protection belongs to one board root. Any other board, including a new
board an agent creates that mounts the same repository, counts labelled
answers until the owner turns it on. A copy or clone of a board at
another path, such as `cp -R`, `git clone`, a workspace clone or the same
board at another path on another Mac, holds none of its approvals, so once
its record is removed it reads off. A board whose folder is moved or
renamed keeps approvals that name the old path. When another folder is
left at the old path, the board reads off once its record is removed.
When nothing is left there, its approved `on` names a board that cannot be
found, so it reads on, as does every other board read through the same
personal board, until the owner removes the approval or makes a board at
the old path again. A board copied back to the same path keeps its
approvals. A second view of the same folder with its own device and
inode, such as an SMB, NFS or FUSE loopback mount, also holds none of its
approvals and reads off once the record is removed. Binding approvals to
the board's id is a follow-up.

The reading opens every `<id>.json` file under `effects/answered/` and
`effects/pending/`, every plugin's, because any answered file may hide an
approval. More than 100,000 such files make the approvals unreadable, so
every board read through that personal board reads on and `--state` refuses
with `changes::signed_rounds::unasked`. Board never removes answered
effects, so the owner's own approvals of every plugin count towards the
bound, as do pending effects an agent writes with `board decide`. When it
is reached, the owner removes answered and pending effects no plugin still
needs. This fails closed. A symbolic link at `effects/`,
`effects/answered/` or `effects/pending/` also reads on, because `decided`
does not follow it.

Matching by device and inode through macOS's `/System/Volumes/Data`
firmlink is tested only on macOS; CI runs on Linux, so CI does not run
that test.

A Board older than this setting ignores the record (`board check` lists it
as an unknown type), so a Mac that has not upgraded passes an on board's
checks with labelled answers until it upgrades. A board receives the
schema when Board's upgrade re-enables the changes plugin; until then
`--state on` is refused with `record::unknown_type`.
