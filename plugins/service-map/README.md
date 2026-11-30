# service-map

A Board plugin that publishes what each repository needs from other
repositories, and what it provides to them, as records in the board.
`publish` reads each checkout's declarations with `mxv needs` and writes them,
and `list` prints each need with whether its provider is published and
provides what it names.

mxv owns the `[needs.*]` and `[provides.*]` tables of `mxv.toml` and their
one parser. This plugin never reads `mxv.toml` or a starmap file itself, and
Board takes no dependency on mxv's code.

## Enabling

Board has the plugin built in, so nothing is installed:

    board plugin enable service-map

- Enabling writes the two schemas it ships to `.board/types/service-map/`.
- `publish` needs mxv 0.10.0 or later on the PATH, the first release with
  `mxv needs`. `list` runs nothing.

## Records

Each record lives under its repository's remote in Board's identity form,
the form a `board/repo/v2` record holds. mxv prints the host and path of the
checkout's `origin` remote, such as `github.com/example-org/harness`, and
`publish` turns it into the identity form: `example-org/harness` for a
GitHub remote, or the host and path for any other host, such as
`gitlab.com/example-org/harness`. A record's name is the last segment of its
path.

`service-map/need/v1` is one need, at
`/service-map/repos/<remote>/needs/<name>`:

```json
{
  "$type": "service-map/need/v1",
  "consumer": "example-org/harness",
  "file": "mxv.toml",
  "line": 9,
  "provider": {"repo": "example-org/dispatcher"},
  "from": "http",
  "variables": [
    {"name": "DISPATCHER_URL", "unit": "runner", "file": "starmap.toml", "required": true}
  ]
}
```

- `provider` is `{"repo": <remote>}` or `{"contract": <name>}`.
- `from` is the port, route, unit or socket of the provider that the need
  uses.
- `variables` lists each provided variable of the repository's starmap files
  whose bind names the need, with its process, its file and whether local
  mode requires it.

`service-map/provide/v1` is one thing a need's `from` can name, at
`/service-map/repos/<remote>/provides/<name>`:

```json
{
  "$type": "service-map/provide/v1",
  "repo": "example-org/dispatcher",
  "kind": "socket",
  "unit": "dispatcher",
  "socket": {"path": "run/db.sock", "file": "mxv.toml", "line": 21}
}
```

- `kind` is `port`, `route`, `unit` or `socket`.
- `unit` is the unit that listens on it, is it, or serves it; a port no unit
  listens on has none.
- `socket` is present for a socket only.
- When mxv lists two provides of one name, such as a port and a route, the
  first is kept and `service-map::provides::duplicate` warns of the second.

No record holds a variable's value or a secret reference. mxv prints
neither, and the plugin reads only the fields above from each row, so a
field a later mxv adds never reaches a record.

## Capabilities

`publish [--repo <dir>]... [--mounted]`:

- Reads each `--repo` directory, made absolute from the caller's directory;
  with `--mounted`, also the checkout of each repository the board mounts at
  `/repos/<name>`; with neither, the caller's directory.
- Runs `mxv needs --repo <dir>... --json` once, through the host's child
  runner, in an empty directory, with no variable beyond Board's own.
- Writes every repository it read in one put. Each repository then holds
  exactly the needs and provides mxv printed for it: a changed record is
  replaced, a record it no longer declares is removed, and an unchanged one
  is left alone. Each write expects what the board held when the call read
  it.
- Prints `repos`, each with its `origin`, `dir`, counts of `needs` and
  `provides`, and how many records it `written` and `removed`; `unread`, each
  directory mxv could not read, with a null `dir` for a failure that names
  no directory; and the `commit`, or null when nothing
  changed.

`list [--repo <remote>]`:

- `--repo` takes the remote in identity form or as mxv prints it, such as
  `example-org/harness` or `github.com/example-org/harness`.
- Prints `needs`, each with its `path`, `consumer`, `name`, `provider`,
  `from` and `status`, in path order, and `unclaimed`, each provide no need
  names.
- `status` is `met`, `unknown_from`, `unpublished` or `contract`. A
  provider is published when any record of it, need or provide, is.
- Writes nothing and runs nothing.

## Refusals and warnings

| Code | When | Written |
| --- | --- | --- |
| `service-map::mxv::missing` | mxv is not on the PATH | Nothing |
| `service-map::mxv::too_old` | mxv has no `needs` command; `release` names the first that has | Nothing |
| `service-map::mxv::failed` | mxv refused the command, did not start, or ran past 60 s | Nothing |
| `service-map::mxv::unexpected` | mxv printed no JSON, a document of another `schema`, or a row this plugin cannot read | Nothing |
| `service-map::publish::no_directory` | No directory is named and the caller has none, or a `--repo` is relative with no caller | Nothing |
| `service-map::board::refused` | Board refused the query, the references or the put | Nothing |

Each of these is a warning, and the call still publishes the rest:

- `service-map::mxv::unread`: mxv lists the directory in `failures`, such as
  `mxv::needs::not_a_checkout` or `mxv::needs::no_origin`. Its `dir` and
  `code` are mxv's. That repository's records are unchanged.
- `service-map::mxv::warned`: one of a row's `warnings`, such as
  `mxv::needs::service_keys`, with mxv's `code`, `file` and `line`.
- `service-map::mount::no_checkout`: a mount `--mounted` read has no
  checkout on this machine.
- `service-map::repo::twice`: two directories are checkouts of one origin;
  the first is read.
- `service-map::repo::bad_origin`, `service-map::repo::bad_name` and
  `service-map::repo::no_provider`: mxv printed an origin key, or a need's
  repo, that has no identity form or makes no board path, a name that makes
  no board path, or a need with no repo or contract; it is left out.
- `service-map::provides::duplicate`: see Records.
- `service-map::record::unreadable` (from `list`): a record under
  `/service-map/` that the plugin cannot read is left out.
