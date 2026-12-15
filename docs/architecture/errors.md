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
| `schema` | `invalid`, `differs` |
| `ref` | `malformed`, `dangling`, `unreadable`, `wrong_type` |
| `path` | `malformed`, `shadowed`, `case_collision`, `not_found` |
| `repo` | `unreadable`, `submodule`, `duplicate_remote`, `local_remote`, `invalid`, `path_mismatch`, `too_long` |
| `symlink` | `outside`, `loop`, `dangling`; see docs/architecture/paths/symlinks.md |
| `foreign` | `not_found`, `folder`, `unnamed_board`, `taken`; `foreign add` and `board.foreign` refuse before writing (cannot write); see docs/architecture/records/foreign.md |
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
| `skills` | see docs/plugins.md |
| `plugin` | see docs/plugins.md; for a plugin's starlark code: harmful, so always refused: `protected` (a read or write under `.board/`, or under `effects/` or `orders/` at the root or a mount's root), `undeclared_write` (a type the plugin does not declare), `code_exists` (a copy would replace the board's own); cannot write: `code_invalid`, `code_missing`, `run_memory`, `run_deadline`, `run_failed`, `run_output`, `run_host_data`, `run_writes`, `run_depth`, `run_customised`, `undeclared_program` and `program_input` (a `board.run` that names no declared program or fills its placeholders wrongly), `program_failed` and `program_timeout` (a declared program that could not start or passed its timeout, which the code gets as `board.run`'s error and which refuse only when the code refuses with them); warns: `printed`, `customised`, `needs_missing` (an enabled plugin needs one the board does not enable); see docs/plugins/starlark.md |
| `github::merge`, `github::push` | `no_change`, `other_pull`, `default_branch`; each refuses before gh or git sends (cannot write) |
| `lint::run`, `lint::query`, `lint::lint` | the lint plugin writes nothing, so each is cannot write: `lint::run::unknown_lint` refuses a `--lint` that names no lint record before any lint runs, and `lint::query::failed` refuses `lint.handoffs` when `board query` exits non-zero or does not start, and `lint.run` when `board plugin find` does; a glob that puts `;` in the SQL is refused by Board's placeholder check before any process starts and reaches the caller as `lint::board::refused` with `board::plugin::program_input` in `fields.code`; `lint::lint::invalid` and `lint::run::bad_findings` refuse nothing and appear only in a lint's entry; see plugins/lint/README.md |
| `plans::ask` | `bad_option`: an option is not `<id>=<text>` or repeats an id; `no_author`: nothing names who asks; both refuse before writing (cannot write); see plugins/plans/README.md |
| `tasks` | `add::no_context`, `add::names_taken`, `edit::nothing`, `next::no_queue`, `next::invalid_queue`, `path::not_located` and every other `tasks::` code refuse before writing (cannot write), except in `migrate`, whose earlier commits of 500 tasks stay, and `sync::failed`, which comes after the other repos are synced; a write Board itself refuses, such as one to a clone that moved past its mount's pin, reaches the caller as `tasks::board::refused` with Board's code in `fields`; see plugins/tasks/README.md |
| `settings` | `from_plugin`: a plugin's write reaches `.board/`, a non-ASCII path, a link or a mount; harmful, so always refused |
| `autosync` | `run::failed`: a board failed its round; the run exits 1 after every board's round, and the tasks it wrote through `tasks.add`, `tasks.edit` and `tasks.done` stay, since each call commits on its own; `state::no_home` (`HOME` is unset) and `agent::failed` (plutil or launchctl failed) refuse before anything is written (cannot write); `board::invalid`, `board::missing`, `board::nested`, `origin::not_allowed`, `scan::scanner_missing`, `scan::board_config`, `scan::found`, `scan::failed` and `push::failed` refuse nothing and appear only in a board's round and its task; see plugins/autosync/README.md |
| `output` | `over_budget`: the output reached 64 MiB, or `BOARD_OUTPUT_BUDGET` bytes when that variable is smaller. `get` and `refs` leave the paths in `left_out` unanswered and exit 1. `query` stops before the next row, carries this code beside its rows and exits 0; it refuses a first row or one value longer than the budget and exits 1. Any other result that is not a listing that can be cut to fit is refused and exits 1 |
| `cli` | `usage`: the command line was refused, exit 2 |
| `run` | `unshown`: a failed run whose output Board could not scan prints this in place of its output, with the run's exit code |

## Reports and failures

[errors/reports.md](errors/reports.md) gives the shape of a report, a
`board/failure/v1` error and its `recovery`.

## What an error names

[errors/fields.md](errors/fields.md) lists the keys a `board/failure/v1`
document's `fields` carries for Board's own codes, and what each means.

[errors/reports.md](errors/reports.md) says what check and put report about a
degraded entry, and how `check` lists a plugin's own codes, such as
`loops::loop::cadence_mismatch`, which an enabled plugin's check reports
beside Board's.
