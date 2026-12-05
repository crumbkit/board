# Released interfaces

Board's types, `--json` reports and codes change in place until a release or
a second user, and every reader on the machine moves in the same step
(STANDARDS.md 3 and 4). After a release, a reader built against one release
must read the records and reports of a later one, so:

- a changed type is a new version, `<namespace>/<kind>/v<n+1>`, and the old
  version's schema stays readable;
- a reference's `x-board-type` list may gain a type in place, since every
  stored record still validates; an older binary or installed type copy
  refuses the new reference until it is upgraded or its plugin re-enabled;
- an `enum` that `if`, `not` or `oneOf` cannot reach may gain a value, never
  lose one; a plugin reads a record holding a value it does not know, and
  decides conservatively;
- a report or capability keeps every field, and a capability field its type;
  no input becomes required; a field may be added;
- a code is never renamed or removed; a code may be added;
- `plugin enable` reports each schema it replaced, in `replaced`, and
  stamps each schema it writes with `x-board-release` once `min_board` is at
  or above 0.1.10; a Board that finds a schema stamped by a newer release
  runs the call against it with `board::plugin::schema_newer`
  ([released/upgrading.md](released/upgrading.md)).

## released.json

`released.json` at the repository root lists the last release's interfaces
and main's since, which a release tag then freezes:
each schema under `plugins/<name>/types/` or `crates/board-plugin-<name>/types/`,
as the blob id of its canonical JSON with those enums emptied, and their values
by JSON pointer; each document `board schemas list` names, and each built-in
capability, with the field paths (`[]` for every array element) their JSON
Schemas declare and sample runs print; and Board's and each built-in plugin's
codes. `.board/types/` is not listed.

The `released` test in `board-cli` refuses a listed schema whose shape changed,
and a listed enum value, field or code that is gone. Of `query` and `call`
only the envelopes are listed; a call's output is under its
capability.

A release writes the file with that test under `SNAPSHOTS=overwrite`,
then checks it under `RELEASED=all`, which fails unless the file lists
everything the checkout ships. It lists 0.1.12 and main's additions,
except the [unstable interfaces](released/unstable.md).
