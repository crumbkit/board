# artifacts

A plugin built into Board that records the owner's claude.ai artifacts: the
link, the account that published it, the records it belongs to, what it
shows, where the owner's review stands, and a copy of each version's page
from the time the board-artifacts mod is enabled. An artifact belongs to the
account that published it, and switching accounts in claude.ai hides it, so
the board keeps what the account would hide. The records live in the
personal board. Each schema's descriptions hold the meaning of every field.

## The artifact record

`/artifacts/<id>.json`, where `<id>` is the last segment of the link.

```json
{
  "$type": "artifacts/artifact/v1",
  "url": "https://claude.ai/artifact/AbCdEf0123456789xyzQ",
  "account": {"person": "owner@example.com"},
  "first_seen": "2026-10-31T18:20:00Z",
  "subject": ["/changes/flows-editor"],
  "shows": "The step list that replaces the flow graph.",
  "state": "agreed",
  "agreed_by": "/projects/flows/decisions/20261101T0900Z-step-list",
  "area": ["dashboard/flows"]
}
```

- `url`, `account`, `first_seen` and `state` are required.
- `account` is the `Actor` `{"person": <email>}`, the email of the claude.ai
  account that published the artifact.
- `first_seen` is the first publish or read the mod saw, or for an import
  the listing row's `updatedAt`, or the import time when the row has none.
- `subject` references what the artifact belongs to: any record, Markdown
  file or folder, such as a change, a task, a project or a research note.
- `state` is `draft`, `shown`, `agreed` or `superseded`. A new artifact is
  `draft`. The schema requires `agreed_by`, a `plans/decision/v1`, on an
  agreed one. `superseded_by` names the artifact that replaced a superseded
  one.
- `area` holds tags of lowercase parts joined by `/`, such as
  `dashboard/flows`.

## The version record

`/artifacts/<id>/versions/<key>.json`, with the page beside it as
`<key>.html` or `<key>.md`. Each is written once. The newest version record,
by `at`, is the artifact's current version.

```json
{
  "$type": "artifacts/version/v1",
  "version": "1793473476-1c42",
  "title": "Release plan",
  "description": "The plan for the next release.",
  "sha256": "sha256:9f2c…",
  "source": "/tmp/scratch/plan.html",
  "by": {"program": "claude-code", "session": "local_0b8a7c6e-1f2d-4c3b-9a8e-7d6c5b4a3f21"},
  "at": "2026-10-31T18:20:00Z"
}
```

- `by` and `at` are required: the `Actor` that published or read the
  version, and when. The mod writes `{"program": "claude-code"}` and adds the
  session's `local_` id in the desktop app. Outside it, the session's own id
  names no `local_` session, so the mod adds it as the `agent`.
- `<key>` is `version`, the version id the Artifact tool returned, or, when
  it returned none, the first 16 hex digits after `sha256:` in `sha256`, a
  `Digest` of the page, and the record
  leaves `version` out.
- `description` is recorded only when the publish passed one. `source` is
  the local file a publish sent; a version recorded from a read has none.
- A version with no local page, such as one written through an Artifact
  type, says `copy: "none"` and has no `sha256`. The schema refuses a
  version that has neither, or both.

## Capabilities

`board --personal artifacts list` returns the artifacts, newest first
by their newest version, or by `first_seen` for one with none, each with its
fields and every version's `path`, `version`, `title` and `at`, newest
first. `--account`, `--state` and `--area` keep the artifacts with that
value. `--subject <path>` keeps those whose `subject` names the path or
reaches it, which `board refs` decides, so a link to a change finds its
artifacts too, and a subject that holds nothing any more still finds the
artifacts that name it. A folder finds the artifacts that name it by its own
path, and a link to a folder finds none.
`--unfiled true` keeps those with no subject or no `shows`. `--limit` is 1 to
200 (50 by default). `total` counts every artifact that matched, `truncated`
says whether the limit left some out, and `unreadable` counts the records
left out because Board marks them degraded for more than a broken reference
or they hold a field this plugin does not know. A version belongs to the artifact
whose path is its own up to `/versions/`, so a mounted board's artifacts list
the same way.

`artifacts.import` takes `{account, listing}` on stdin, where `listing` is
the Artifact tool's `list` result unchanged: `{artifacts: [{url, title,
updatedAt?}], truncated?, total?}` and the tool's other fields. It writes a
`draft` artifact record for each link the board does not have, in one
commit, without a version. It returns the paths `written`, how many were
`known`, and `truncated`: null for a whole listing, or how many were listed,
the account's `total` and a message saying the rest were not imported. Board
refuses with `board::plugin::bad_input` a listing that is not that shape,
holds more than 200 rows, has a link that is not an artifact's, or has a
`scope` other than `mine`.

`artifacts.record` takes `{url, account, subject?}` on stdin; the mod calls
it after each publish and read. It writes the artifact record in `draft` when
it is missing, and gives a held record with no subject the one passed. It
returns the record's `path`, whether it was `created`, its `subject`,
`shows` and `state`, and `may_replace`: for a new artifact, the other `shown`
or `agreed` artifacts whose subject reaches one of its own.

`artifacts.set --path <artifact>` adds `--subject` or `--area` when the
record lacks it, replaces `--shows`, and sets `--state` to `draft` or
`shown`. `--supersedes <artifact>` marks that artifact `superseded`, with
`superseded_by` naming this one, in the same commit. It refuses a call with
nothing to change with `artifacts::set::nothing`, a `--supersedes` that names
the artifact being set with `artifacts::set::supersedes_itself`, a path that
holds no
artifact with `artifacts::artifact::not_found`, and a `--state` on an agreed
or superseded artifact with `artifacts::state::settled`.

`artifacts.agree --path <artifact> --decision <decision>` sets `state` to
`agreed` and `agreed_by` to the decision once the owner approves it. The
decision must be a `plans/decision/v1`, or the agree is refused with
`artifacts::agree::no_decision`; a superseded artifact is refused with
`artifacts::state::settled`.

Soft limit: the schema requires only that an agreed artifact names an
`agreed_by`, so a direct `board put` of the record with `"state": "agreed"`
also marks it agreed. A gate that must trust the agreement reads the
decision `agreed_by` names.

A refusal by Board, such as `board::put::stale` when another session changed
a record first, is `artifacts::board::refused` with Board's code in
`fields.code`, and nothing is written. Like every plugin written in Starlark,
this one reads nothing under `/orders/`, `/effects/` or `.board/`, so a path
there is refused with `board::plugin::protected`.

## Keeping the records current

The board-artifacts mod in `claude-code/` writes the records as a session
works. docs/plugins/claude-code/artifacts.md says what it records and when.
SKILL.md says how an agent files an artifact, and has the `artifacts sync`
step that brings in artifacts published outside Claude Code.
