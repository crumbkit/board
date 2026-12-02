# Builtins and limits

This file holds detail for docs/plugins/starlark.md. Besides the Starlark
standard library, plugin code sees `print`, `json`, `set`, `struct` and the
builtins below. `crates/board-plugin-code` is the only crate that depends on
starlark; `board.rs` and `time.rs` there define these.

## board

| Builtin | Gives |
| --- | --- |
| `board.records(type = None, under = None, glob = None)` | each record of `type`, under the folder `under`, whose path matches the SQLite GLOB `glob`, in path order, with `path`, `type`, `repo`, `degraded` (Board's code for a degraded record, else None), a frozen `body` and its `blob` |
| `board.get(path)` | one record as `records` gives it, or None |
| `board.refs(path)` | the record's references, resolved with Board's mount rules, as `board refs` reports them; it also takes a record from `get` |
| `board.put(path, record, expect = None)` | queues a write; `expect` is a blob, `none` or `any`, as `board put --expect` takes it |
| `board.call(target, input)` | `(output, None)`, or `(None, error)` with the refusal's `code`, `message` and `hint` |
| `board.clock()` | `now`, `utc_offset`, `day_start` and `today`, pinned when the call started |
| `board.context()` | `machine`, `session` (a valid `local_` id from `BOARD_SESSION` or `CLAUDE_CODE_HOST_SESSION_ID`), `remote` (the caller's `origin`), `tier` and `name`; the machine is found only when the code asks |
| `refuse(code, message, hint = None, fields = None)` | ends the call with the plugin's own refusal, naming `fields`; nothing queued is written |

A tier's refusal, and Board's refusal of a read, ends the call; only a refusal
of the called capability comes back as `board.call`'s error. A refusal whose
code is not under the plugin's own name is `board::plugin::bad_output`. Inside
a built-in plugin's call, Board's refusal reaches the caller as
`<plugin>::board::refused` with Board's code in `fields.code`. Each line
`print` writes is a `board::plugin::printed` warning.

## time

Times are Unix seconds.

| Builtin | Gives |
| --- | --- |
| `time.moment(text)` | the second an RFC 3339 `text` names, at any offset, or None |
| `time.utc(at)` | `at` as RFC 3339 in UTC to the second |
| `time.duration(text)` | the seconds of a duration such as `30m` or `1h30m`, or None |
| `time.date(at, utc_offset = 0)` | the date `YYYY-MM-DD` at `at`, `utc_offset` seconds east of UTC |
| `time.cron(expr, tz)` | `(cron, None)` for a five-field cron read in the IANA zone `tz`, or `(None, error)` with `field` (`cron` or `tz`), `never` (it matches no date) and `message` |
| `time.latest(cron, at)` | the cron's latest slot at or before `at` |

croner finds a cron's matches over wall times from jiff's zone database, so a
slot keeps its wall time across a change of daylight saving: a wall time the
clock skips falls at the jump, and one it repeats at its first instant.

## Limits of a call

| Limit | Value | Refusal |
| --- | --- | --- |
| heap, through the cap patch | 64 MiB | `board::plugin::run_memory` |
| evaluation | 2 s, raised by the capability's `timeout` to at most 30 s | `run_deadline` |
| source | 256 KiB | `code_invalid` |
| host data handed in, input included | 32 MiB | `run_host_data` |
| queued writes | 1,000 | `run_writes` |
| output | 16 MiB | `run_output` |
| call stack | 200 frames | `run_failed` |
| nested calls | 8, as for every plugin | `board::plugin::too_deep` |

A Starlark error is `run_failed` and a syntax error `code_invalid`, each with
the line in `fields.line`. A refused run writes nothing, and the next run in
the same process starts clean.
