---
name: artifacts
description: 'The claude.ai artifacts the owner reviews, each with the work it belongs to and every version. Use it to find an artifact, to file one, or to sync artifacts published outside Claude Code.'
---

# artifacts

Find the owner's claude.ai artifacts in the personal board, file each one
against its work, record the owner's agreement, and bring in the artifacts
published outside Claude Code.

The board-artifacts mod records every artifact this session publishes or
reads. You never write the version records yourself.

## Find an artifact

    board --personal artifacts list --subject /changes/<name>

It lists each artifact's link, subject, `shows`, `state` and every version,
newest first; `artifacts list --help` gives the other filters. A version's
`path` names its record, and the page is beside it as `<path>.html` or
`<path>.md`, which `board --personal get` reads.

## File an artifact

The mod fills `subject` from the change your brief names, or else the task
you claimed, and reminds you in the same turn of each field still missing,
with the `artifacts.set` command that fills it. Run that command in the same
turn. After the owner has seen the page, set `--state shown`.

When the mod says the subject already has a shown or agreed artifact,
judge whether the new one replaces it before you mark it superseded.

## Record the owner's agreement

Agree an artifact only through `artifacts.agree`, which needs the owner's
Touch ID. Never write `"state": "agreed"` with `board put`: the schema admits
it, but it carries no approval, and a gate that checks the owner's approval
will not count it. When the owner
accepts an artifact, record a `plans/decision/v1` that says so, then run:

    board --personal artifacts agree --path /artifacts/<id> --decision <decision>

The first run refuses with `artifacts::agree::asked`, writes nothing, and
names the approval Board waits for. Ask the owner to give it with Touch ID,
then run the same agree again.

## artifacts sync

Run this step when the owner asks to sync artifacts, or to backfill an
account the owner has just signed in to.

1. Run the Artifact tool's `list` action with `limit` 200 and no `scope`
   or `type`. The mod passes the listing to `artifacts.import`, which
   writes an artifact record for each link the board does not have. The
   mod then tells you which artifacts are new.
2. Read each new artifact with the Artifact tool's `read` action and its
   `url`. The mod records the version that comes back. You need not read
   the page yourself.

Tell the owner how many artifacts were new, and pass on what the mod says
about a truncated listing.

## Limits

- The `list` action returns at most 200 artifacts, most recently updated
  first, and has no way to ask for more. A regular sync still catches every
  artifact updated since the last one, because those sort first. A backfill
  of an account with more than 200 artifacts records only the 200 most
  recent, and the mod says how many the account has.
- A `read` returns only an artifact's current version. Versions published
  before the mod was enabled are not copied, and the first version record
  of an imported artifact is its version at the import.
