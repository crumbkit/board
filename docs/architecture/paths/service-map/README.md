# The service map's paths

This file holds detail for docs/architecture/paths.md. It says where the
service-map plugin keeps the needs and provides it publishes, and what
crosses the boundary between mxv and Board when it publishes them.

## Layout

Every record sits under `/service-map/repos/`, beneath the repository's
remote in identity form, the form a `board/repo/v2` record holds. mxv prints
an origin key, the host and path of the checkout's `origin` remote, such as
`github.com/example-org/harness`; `publish` passes it through Board's
`repo_identity` (`crates/board-model/src/repo.rs::repo_identity`), so a
GitHub remote is stored as `example-org/harness` and any other host keeps
its host, such as `gitlab.com/example-org/harness`. A need's provider repo
goes through the same function. A key with no identity form is left out
with `service-map::repo::bad_origin`
(`crates/board-plugin-service-map/src/publish/build.rs::identified`):

- `/service-map/repos/<remote>/needs/<name>` holds one
  `service-map/need/v1`, one `[needs.<name>]` table of that repository's
  `mxv.toml`.
- `/service-map/repos/<remote>/provides/<name>` holds one
  `service-map/provide/v1`, one port, route, unit or socket that another
  repository's need can name with `from`.

A remote holds slashes, so a record's path is read back from its end:
the last segment is the name, the one before it is `needs` or `provides`,
and the rest after `/service-map/repos/` is the remote
(`crates/board-plugin-service-map/src/paths.rs::read`). A path that does not
read back to the same remote, side and name is never written, so a name
holding a `/` is left out with `service-map::repo::bad_name`.

The records carry no name field of their own; the path names them.

## What crosses from mxv

`publish` runs `mxv needs --repo <dir>... --json` once through the host's
child runner (`crates/board-plugin-service-map/src/mxv.rs::needs`). mxv's
document is `mxv/needs/v1`, whose schema mxv commits at
`crates/mxv/tests/golden/schemas/mxv-needs-v1.json` in the multiverse
repository. The plugin reads each row of `data` into structs that name only
the fields it stores, so a field that a later mxv adds is dropped at this
boundary. mxv prints no value of a variable and no secret reference, and no
record field could hold one.

Each entry of `failures` is a directory mxv could not read, keyed by the
directory made absolute; it becomes a warning, and that repository's records
are left as they were. An entry with no key is a failure of mxv's run and is
reported with a null `dir`. Each entry of a row's `warnings` becomes a warning
with mxv's code.

## One put per publish

`publish` compares, for each repository it read, the records the board holds
under that remote with the records mxv's row gives
(`crates/board-plugin-service-map/src/publish.rs::replace`). It writes the
new and changed ones, removes the ones the row no longer gives, and sends
every line for every repository in one put. Each line expects the blob it
read, or no entry for a new path, so a concurrent writer makes the put
refuse and nothing is written. A repository the call did not read is never
in the put, so its records stay.

`list` reads the same paths with one query and writes nothing.
