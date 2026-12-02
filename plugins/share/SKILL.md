---
name: share
description: 'Copies a record into a mounted board, such as a team''s, with what it references and the schemas of its types, so a reader there can open it. Use it when someone else needs to read your record.'
---

# share

Copy a record you wrote into a board other people read.

## Steps

1. Find the mount of the board to share into. `board -C <board> ls /` lists
   the board's entries; a mount is a `board/mount/v1` record such as
   `/team`. The mounted repository needs a checkout on the branch the mount
   follows, as any write through a mount does. Run
   `board -C <board> mount update /<mount>` first if the mount's repository
   has moved on since its pin.
2. Run `board -C <board> share to --path /<record> --to /<mount>`. This is
   the preview, and it writes nothing. It prints `copied`, the schemas the
   destination lacks in `types`, `extras` (each record or file outside
   `/<record>` that goes with it), `wholes` (each record the shared one is
   part of), `not_copied` (each target the share does not copy, with its
   `reason`) and `next`, the command that writes. The README says what each
   field holds.

   Read `extras`, `wholes` and `not_copied` and agree to them before you go
   on, or change the records so the set holds what you mean to share.
   Board's checks for a write through a mount run only in step 4.
3. Fix what it refuses; each refusal's message names the fix. These need
   judgement:
   - `share::target::differs`: share is a copy, never a merge. Rename your
     record, or ask the destination's owner which copy is right.
   - `share::attachment::local`: pass `--local_attachments true` only when
     every reader shares the attachment's location.
   - `share::closure::uncopied`: run the `--allow-uncopied` command `next`
     printed only when the reader can do without what `not_copied` lists.
4. Run the command `next` printed, which adds `--yes`. It writes the copies
   through the mount as one commit in the mounted repository and moves the mount's pin
   to it. It does not push. A refusal with `share::board::refused` carries
   Board's own code, and for a refused batch `refusals` names each path and
   its code: fix what it names and run the call again.
5. Run `board -C <repository> sync` to push, where `<repository>` is the
   `repository` the call printed. A reviewer opens the record at its path in
   that repository at the printed `commit`.
6. Give the reader the record's URI from `uris`, such as
   `board://acme/team-board/evals/x`. A reader whose known boards list a
   clone of the destination runs `board get <uri>` from any directory. When
   `uris` is empty, the destination has no origin; give its path instead.

A second call writes only what the destination still lacks, so after a
refusal or a killed call, fix what the message names and run the call
again. A kill after the pin was written and before this board committed it
leaves the mount's record, such as `team.json`, modified, and a second call
writes nothing. Commit it with `git -C <board> commit -m "Move the pin" --
team.json`.
