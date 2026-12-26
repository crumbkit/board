# Errors

This file lists the codes and the values an error names.

## Codes

The codes, which change as STANDARDS.md 3 and 4 say. Class says what a
write does when the code applies: **harmful** and **cannot write** always
refuse, **warns** writes and warns as
[writes.md](writes.md), Warnings, says unless the put is strict or the
board's `refuse` list names the code, and **refuses** refuses although no
harm follows:

| Area | Reasons | Class |
| --- | --- | --- |
| `json` | `parse`, `merge_conflict`, `duplicate_key`, `too_large`, `not_utf8`, `lossy_number` | harmful: `merge_conflict`, `duplicate_key`, `too_large`, `lossy_number`; cannot write: `parse`, `not_utf8` |
| `frontmatter` | `parse`, `unsupported`; see docs/architecture/records/frontmatter.md | cannot write |
| `markdown` | `merge_conflict`: a line outside a fenced code block opens with `<<<<<<< `, `\|\|\|\|\|\|\| ` or `>>>>>>> `; `check` degrades the file | `put` neither warns nor refuses: it writes the file |
| `record` | `bad_type`, `unknown_type`, `invalid`, `not_a_record` | warns: `bad_type`, and `unknown_type` and `invalid` of a type outside the `board` namespace; harmful: `unknown_type` in the `board` namespace, `invalid` of Board's own types, `not_a_record` |
| `config` | `not_found`, `invalid`, `ambiguous`, `personal_elsewhere`, `board_id_changed` (a put or sync would change the board's id; cannot write) | harmful: `invalid`, `board_id_changed`, `board_too_old`, `min_board_unreadable`; cannot write: `not_found`, `ambiguous`, `personal_elsewhere` |
| `schema` | `invalid`, `differs` | warns: `invalid` for the schema of a record put; harmful: `invalid` for a schema in the `board` namespace; refuses: `invalid` for a schema put, `differs` for a batch's schema line that differs from the board's copy, stamped by a newer Board or not, which refuses the whole batch with `board::put::invalid` and leaves the copy unchanged; a different schema held through a symlink refuses as `board::put::symlink` |
| `ref` | `malformed`, `dangling`, `unreadable`, `wrong_type` | warns: `malformed`; written and reported: `dangling`, `unreadable`, `wrong_type` in a record's fields; cannot write: `dangling` for a write through a link to nothing |
| `path` | `malformed`, `shadowed`, `case_collision`, `not_found` | harmful: `malformed`, `shadowed`, `case_collision`; cannot write: `not_found` |
| `repo` | `unreadable`, `submodule`, `duplicate_remote`, `local_remote`, `invalid`, `path_mismatch`, `too_long` | warns: `unreadable` for a record's schema, and `duplicate_remote`, `local_remote`, `invalid`, `path_mismatch`, `too_long` of a repository record; cannot write: `unreadable` for input, `submodule` |
| `symlink` | `outside`, `loop`, `dangling`; see docs/architecture/paths/symlinks.md | harmful |
| `foreign` | `not_found`, `folder`, `unnamed_board`, `taken`; `foreign add` and `board.foreign` refuse before writing (cannot write); see docs/architecture/records/foreign.md | cannot write |
| `mount` | `invalid`, `repo_missing`, `commit_missing`, `remote_unsupported`, `follow_missing`, `not_ancestor`, `stale`, `cycle`, `no_remote` | cannot write |
| `resolve` | `cycle`, `too_many_hops` | cannot write |
| `index` | `failed`: the disposable index could not be used, even in memory | not a write |
| `query` | `invalid`: the SQL does not parse, would write, or is more than one statement | not a write |
| `query` | `timeout`: the statement spent 1 s of processor time or ran 5 s of wall-clock time (`board query`; for `board search`, across its statements), or ran 5 s (a Board command's own query); the message names the limit | not a write |
| `refs` | `target_changed`: with `--field`, a target's file changed after the check, so its values were not read | not a write |
| `put` | `stale`, `locked`, `through_mount`, `symlink`, `invalid`, `not_a_file` (a `--file` path names a directory or ends `.json`), `nul` (a file's text holds NUL), `no_identity`, `head_moved`, `failed` (the file could not be written), `credential` (a line the write adds holds what gitleaks finds; harmful, so it always refuses), `unscanned` (the credential scan could not finish, gitleaks skipped the input so its report lacks the check token, the run knows no cache folder, or no gitleaks is at Homebrew's fixed path, and nothing was written), `unchecked` (`put --as-is` stored bytes no check reads; docs/architecture/writes.md, Storing a file unchecked), and the `--new` and `--bulk` codes in architecture/paths/writes.md; docs/architecture/writes.md, Credentials, says when the scan runs | harmful: `stale`, `symlink`, `head_moved`, `credential`; warns: `invalid` for valid JSON with no `$type`, `nul`, `unchecked`; refuses: `unchecked` for an object with a `$type` under `--as-is`; cannot write: `invalid` for any other input, `locked`, `through_mount`, `not_a_file`, `no_identity`, `failed`, `unscanned`, `not_a_folder`, `no_folder`, `folder_unfilled`, `name_taken`; warns: `var_unused` (the extra `--var` changes nothing), `bulk_reason` (the commit has no `Board-Bulk:` trailer) |
| `rm` | `directory`, `referenced`, `changed` (files under the path kept changing while rm searched for referrers), and the warning `referenced_softly`; see architecture/writes/removing.md | harmful: `referenced`; cannot write: `directory`, `changed`; warns: `referenced_softly` |
| `sync` | `no_remote`, `failed` (git refused the fetch or push), `edited`, `gave_up`, `timeout` (past 60 s), `rewound`, `shallow`, `merging`; see docs/architecture/writes.md | cannot write |
| `attachment` | `missing`: `get --fetch` found nothing at the record's location; `mismatch`: the bytes there hash to another digest | not a write |
| `skills` | see docs/plugins.md | cannot write |
| `plugin` | see docs/plugins.md; for a plugin's starlark code: harmful, so always refused: `protected` (a read or write under `.board/`, or under `effects/` or `orders/` at the root or a mount's root), `undeclared_write` (a type the plugin does not declare), `code_exists` (a copy would replace the board's own); cannot write: `code_invalid`, `code_missing`, `run_memory`, `run_deadline`, `run_failed`, `run_output`, `run_host_data`, `run_writes`, `run_depth`, `undeclared_program` and `program_input` (a `board.run` that names no declared program or fills its placeholders wrongly), `program_failed` and `program_timeout` (a declared program that could not start or passed its timeout, which the code gets as `board.run`'s error and which refuse only when the code refuses with them); warns: `printed`, `customised`, `needs_missing` (an enabled plugin needs one the board does not enable); see docs/plugins/starlark.md | as Reasons says; for a call, warns: `schema_missing`, `schema_differs`, `schema_newer`; for a put, warns: `bad_manifest` |
| `github::merge`, `github::push` | `no_change`, `other_pull`, `default_branch`; each refuses before gh or git sends (cannot write) | cannot write |
| `lint::run`, `lint::query`, `lint::lint` | the lint plugin writes nothing, so each is cannot write: `lint::run::unknown_lint` refuses a `--lint` that names no lint record before any lint runs, and `lint::query::failed` refuses `lint.handoffs` when `board query` exits non-zero or does not start, and `lint.run` when `board plugin find` does; a glob that puts `;` in the SQL is refused by Board's placeholder check before any process starts and reaches the caller as `lint::board::refused` with `board::plugin::program_input` in `fields.code`; `lint::lint::invalid` and `lint::run::bad_findings` refuse nothing and appear only in a lint's entry; see plugins/lint/README.md | cannot write |
| `plans::ask` | `bad_option`: an option is not `<id>=<text>` or repeats an id; `no_author`: nothing names who asks; `no_blocks`: `blocked_work` is given without `blocks`; each refuses before writing (cannot write); see plugins/plans/README.md | cannot write |
| `plans::decide` | `no_author`: neither a session nor a person is given; `other_board`: the decision's first ref is in another board that enables the plans plugin; both refuse before writing (cannot write); see plugins/plans/README.md | cannot write |
| `tasks` | `add::no_context`, `add::names_taken`, `edit::nothing`, `next::no_queue`, `next::invalid_queue`, `path::not_located` and every other `tasks::` code refuse before writing (cannot write), except in `migrate`, whose earlier commits of 500 tasks stay, and `sync::failed`, which comes after the other repos are synced; a write Board itself refuses, such as one to a clone that moved past its mount's pin, reaches the caller as `tasks::board::refused` with Board's code in `fields`; see plugins/tasks/README.md | cannot write |
| `settings` | `from_plugin`: a plugin's write reaches `.board/`, a non-ASCII path, a link or a mount; harmful, so always refused | harmful |
| `autosync` | `run::failed`: a board failed its round; the run exits 1 after every board's round, and the tasks it wrote through `tasks.add`, `tasks.edit` and `tasks.done` stay, since each call commits on its own; `state::no_home` (`HOME` is unset) and `agent::failed` (plutil or launchctl failed) refuse before anything is written (cannot write); `board::invalid`, `board::missing`, `board::nested`, `origin::not_allowed`, `scan::scanner_missing`, `scan::board_config`, `scan::found`, `scan::failed` and `push::failed` refuse nothing and appear only in a board's round and its task; see plugins/autosync/README.md | as Reasons says |
| `output` | `over_budget`: the output reached 64 MiB, or `BOARD_OUTPUT_BUDGET` bytes when that variable is smaller. `get` and `refs` leave the paths in `left_out` unanswered and exit 1. `query` stops before the next row, carries this code beside its rows and exits 0; it refuses a first row or one value longer than the budget and exits 1. Any other result that is not a listing that can be cut to fit is refused and exits 1. `unheld`: the CLI prints it in place of a refusal's own code when that code is not three valid segments; the message still names what was refused | not a write |
| `check` | `plugin_not_run`: `board check` warns that it did not run an enabled installed plugin's check and the index keeps no current findings of it; `board plugin findings` runs it | not a write |
| `cli` | `usage`: the command line was refused, exit 2 | cannot write |
| `run` | `unshown`: a failed run whose output Board could not scan prints this in place of its output, with the run's exit code | not a write |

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
