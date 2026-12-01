# Errors

This file lists the codes and the values an error names.

## Codes

The codes, which change as STANDARDS.md 3 and 4 say:

| Area | Reasons |
| --- | --- |
| `json` | `parse`, `merge_conflict`, `duplicate_key`, `too_large`, `not_utf8`, `lossy_number` |
| `frontmatter` | `parse`, `unsupported`; see docs/architecture/records/frontmatter.md |
| `record` | `bad_type`, `unknown_type`, `invalid`, `not_a_record` |
| `id` | `malformed`, `missing`, `duplicate`, `changed`, `taken`, `exhausted` |
| `config` | `not_found`, `invalid`, `ambiguous`, `personal_elsewhere`, `board_id_changed` (a put or sync would change the board's id; cannot write) |
| `uri` | `no_board_id` (`--by-id` on a board without one; cannot write) |
| `schema` | `invalid`, `differs` |
| `ref` | `malformed`, `dangling`, `unreadable`, `wrong_type` |
| `path` | `malformed`, `shadowed`, `case_collision`, `not_found` |
| `repo` | `unreadable`, `submodule`, `duplicate_remote`, `local_remote`, `invalid`, `path_mismatch`, `too_long` |
| `symlink` | `outside`, `loop`, `dangling`; see docs/architecture/paths/symlinks.md |
| `mount` | `invalid`, `repo_missing`, `commit_missing`, `remote_unsupported`, `follow_missing`, `not_ancestor`, `stale`, `cycle`, `no_remote` |
| `resolve` | `cycle`, `too_many_hops` |
| `index` | `failed`: the disposable index could not be used, even in memory |
| `query` | `invalid`: the SQL does not parse, would write, or is more than one statement |
| `query` | `timeout`: the statement ran past 1 s (`board query`, `board search`) or 5 s (a Board command's own query) |
| `refs` | `target_changed`: with `--field`, a target's file changed after the check, so its values were not read |
| `put` | `stale`, `locked`, `through_mount`, `symlink`, `invalid`, `not_a_file` (a `--file` path names a directory or ends `.json`), `nul` (a file's text holds NUL), `no_identity`, `head_moved`, `failed` (the file could not be written), `credential` (a line the write adds holds what gitleaks finds; harmful, so it always refuses), `unscanned` (the credential scan could not finish, gitleaks skipped the input so its report lacks the check token, the run knows no cache folder, or no gitleaks is at Homebrew's fixed path, and nothing was written), and the `--new` and `--bulk` codes in architecture/paths/writes.md; docs/architecture/writes.md, Credentials, says when the scan runs |
| `rm` | `directory`, `referenced`, `changed` (files under the path kept changing while rm searched for referrers), and the warning `referenced_softly`; see architecture/writes/removing.md |
| `sync` | `no_remote`, `failed` (git refused the fetch or push), `edited`, `gave_up`, `timeout` (past 60 s), `rewound`, `shallow`, `merging`; see docs/architecture/writes.md |
| `attachment` | `missing`: `get --fetch` found nothing at the record's location; `mismatch`: the bytes there hash to another digest |
| `plugin`, `skills` | see docs/plugins.md |
| `changes::round` | `empty`, `too_many`, `unread`, `not_owner_record`, `repeated_option`, `too_long`, `hidden_character`, `unbound`; each refuses before anything is written (cannot write); see docs/architecture/writes/rounds/README.md |
| `changes::approve` | `too_long`, `hidden_character`: the answer the approval follows cannot be read whole; `unshown`: its option sets `clears`, or `refs` naming a record the statement does not list; each refuses before the owner is asked (cannot write); see docs/architecture/writes/rounds/README.md |
| `rules::owed` | `orphan` (a marker names no obligation that lists its file, or gives no next step) and `unmarked` (a file an obligation lists holds no marker): findings in `rules check`'s `owed` section that set `passed` false and refuse no write (warns); `not_adopted`, the warning for a repository that holds no marker yet; see plugins/rules/README.md, Owed markers |
| `share::to` | `other_board` (cannot write); see plugins/share/README.md |
| `plans::ask` | `unread_reference`, `wrong_reference`, `unknown_difference`, `repeated_difference`: an option's `approves`, `clears` or `refs` names no record, a record of another type, a difference id its conformance record does not list, or one it gives to two differences; refuses before writing (cannot write); see plugins/plans/README.md |
| `settings` | `asked`, `refused`, `from_plugin`, `no_personal`, `not_found`, `unsigned`; see docs/architecture/writes/effects.md |
| `ui`, `serve` | see docs/architecture/ui/views.md and serve.md |
| `output` | `over_budget`: the output reached 64 MiB, or `BOARD_OUTPUT_BUDGET` bytes when that variable is smaller. `get` and `refs` leave the paths in `left_out` unanswered and exit 1. `query` stops before the next row, carries this code beside its rows and exits 0; it refuses a first row or one value longer than the budget and exits 1. Any other result that is not a listing that can be cut to fit is refused and exits 1 |
| `cli` | `usage`: the command line was refused, exit 2 |

## Reports and failures

[errors/reports.md](errors/reports.md) gives the shape of a report, a
`board/failure/v1` error and its `recovery`.

## What an error names

A `board/failure/v1` document carries `fields` when the error knows any value at
fault. Each key appears only when Board knows its value. The table lists the
keys of Board's own codes; [docs/plugins.md](../plugins.md) says what a
plugin's own code carries.

| Key | JSON type | Codes that carry it | Meaning |
| --- | --- | --- | --- |
| `path` | string | a code about one path, such as one from resolving it (`path::not_found` or `mount::commit_missing`), reading it with `get`, writing to it with `put` (for `put --new`, the folder), updating the mount there, or syncing a change to it (`sync::edited`, `sync::kept`, `put::symlink`) | the logical path at fault: a dangling link, a mount for a mount's code or for `put::through_mount`, or the file that a refused `put` reaches for `record::not_a_record` |
| `ancestor` | string | `path::not_found` | the deepest ancestor of the missing path that exists. The hint lists it, unless the path ends `.json` and the path without `.json` resolves; then the hint names that path |
| `blob` | string | a code `get` gives for a file whose bytes it read (`json`, `record`, and `schema::invalid` for a schema in the reserved `board` namespace); `put::stale` | the blob the path holds |
| `pointer` | string | `record::invalid`, `ref::malformed`, `plugin::bad_input`, `put::credential` for a record; `schema::invalid` from `put`, as `/$type` | a JSON pointer into the record or the call's input |
| `type` | string | `record::unknown_type`, `repo::unreadable` and `schema::invalid` from a `put` whose record's schema is missing, cannot be read or does not compile; `plugin::schema_missing` and `plugin::schema_differs` from `call`; each `type add` or batch schema line refusal but a failed write | the record's type |
| `schema` | string | as `type`, but `type add` and batch schema lines set it only on `schema::differs` and a `json` code for the board's copy | that type's schema file, by its path from the board's root |
| `directory` | string | a code that a directory has of its own, such as `path::case_collision`, refusing a `put` beneath it | that directory, by its path from the board's root, without a leading `/` |
| `plugin` | string | `plugin` codes from `call` that name one plugin; every plugin's own code | the plugin |
| `capability` | string | `plugin::no_capability`, `plugin::ambiguous`, `plugin::bad_input` | the capability called |
| `offered` | array of strings | `plugin::no_capability` when the named plugin lacks the capability | each capability that plugin offers |
| `nearest` | string, or array of strings for `path::not_found` | `plugin::no_capability` when no plugin offers the capability and one offered name is near; `path::not_found` when the deepest ancestor that resolves holds at most 10,000 entries and one is near the segment that missed | the nearest offered name; for a path, up to 5 segments in `ancestor`, nearest first: each that starts with the missed segment, then each within an edit distance of a third of its length, then each sharing a prefix of at least that third. A `.json` at the end of the missed segment is left out before ranking, a segment that starts with `.` is offered only when the missed segment starts with `.` too, and an entry git ignores is never offered. The hint names them, then still says to run `board ls` on `ancestor` for all |
| `plugins` | array of strings | `plugin::ambiguous` | each enabled plugin that offers the capability |
| `stderr` | string | `plugin::failed`, `plugin::timeout`, `plugin::too_large`, `plugin::bad_output`; every plugin's own code; `sync::failed` | the end of the plugin's stderr, or of git's, with bytes that are not UTF-8 replaced |
| `tables` | array of strings | `query::invalid` for a missing table | every table and view |
| `columns` | object of string arrays | `query::invalid` for a missing column | each table or view the statement names, mapped to its columns; `{}` when it names none |
| `found` | string or null | `put::stale` | the blob the path holds, or `null` for nothing |
| `target` | string | a `symlink` code | the symlink's text, cut to 100 characters and its length when longer, with backslashes and the characters a logical path may not hold escaped |
| `effect` | string | `settings::asked`, `settings::refused` | the pending effect's id, which `board answer` takes |
| `var` | string | `put::folder_unfilled`, `put::var_unused` | the placeholder, or the `--var` |
| `offset` | number | `put::nul` | the byte offset of the first NUL in the text, which the hint names |
| `refusals` | array of objects | `put::invalid` and `put::stale` for a batch | each refused line, in order, with its `line` (from 1), `code`, `message` and, when it names any, its own `fields` |

A stale put's hint gives the `--expect` that matches. When `columns` is `{}`,
the hint points at `sqlite_master`. Text output prints, after the `code:` line,
one `line <n>: <code>: <message>` line for each of a batch's `refusals`, then
the plugin's stderr.

[errors/reports.md](errors/reports.md) says what check and put report about a
degraded entry.
