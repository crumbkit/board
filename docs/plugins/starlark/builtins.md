# Builtins and limits

This file holds detail for docs/plugins/starlark.md. Besides the Starlark
standard library, plugin code sees `print`, `json`, `set`, `struct` and the
builtins below. `json` is Board's own, with serde_json under both words:
`json.encode` refuses a value whose JSON would pass the heap cap as it
writes it, and `json.decode` refuses text longer than a sixteenth of the
heap the run has left before it parses it, since parsing builds up to 16
bytes in Rust for each byte of text before the heap counts them. With the
64 MiB heap that is about 4 MiB of text, less what the run already holds,
such as the text itself: a run that builds 3 MB of JSON text decodes it,
and one that builds 3.6 MB is refused as `run_memory`. The cap
bounds the Starlark heap and the buffers it checks, not every Rust buffer.
`split`, `rsplit`, `splitlines`, `sorted`, `reversed`, a string slice with
a step and `tuple` of an iterable of unknown length count the Rust buffer
they build while it lives, so splitting 4 MiB of commas, which builds 64 MiB
of slices, is `run_memory`. A few buffers go uncounted until the heap
holds the result: the vector `reversed` returns, one copy of its list, and
the text of `upper`, `lower`, `title` and `capitalize`, at most three times
the input's bytes, since a case change can turn one character into three.
So a call can briefly hold up to about four times the cap. `crates/board-plugin-code` is the only crate that depends on
starlark; `board.rs` and `time.rs` there define these.

## board

| Builtin | Gives |
| --- | --- |
| `board.records(type = None, under = None, glob = None)` | each record of `type`, under the folder `under`, whose path matches the SQLite GLOB `glob`, in path order, with `path`, `type`, `repo`, `degraded` (Board's code for a degraded record, else None), a frozen `body` and its `blob` |
| `board.get(path)` | one record as `records` gives it, or None when no record is there, such as at a folder |
| `board.refs(path)` | the record's references, resolved with Board's mount rules, as `board refs` reports them; it also takes a record from `get` |
| `board.put(path, record, expect = None)` | queues a write; `expect` is a blob, `none` or `any`, as `board put --expect` takes it |
| `board.call(target, input)` | `(output, None)`, or `(None, error)` with the refusal's `code`, `message` and `hint`; a capability that writes commits at once (see below) |
| `board.clock()` | `now`, `utc_offset`, `day_start` and `today`, pinned when the call started |
| `board.context()` | `machine`, `session` (a valid `local_` id from `BOARD_SESSION` or `CLAUDE_CODE_HOST_SESSION_ID`), `remote` (the caller's `origin`), `tier` and `name`; the machine is found only when the code asks |
| `refuse(code, message, hint = None, fields = None)` | ends the call with the plugin's own refusal, naming `fields`; nothing queued is written |

A tier's refusal, and Board's refusal of a read, ends the call; only a refusal
of the called capability comes back as `board.call`'s error. A refusal whose
code is not under the plugin's own name is `board::plugin::bad_output`. Inside
a built-in plugin's call, Board's refusal reaches the caller as
`<plugin>::board::refused` with Board's code in `fields.code`. Each line
`print` writes is a `board::plugin::printed` warning. The printed text counts
against the 64 MiB heap cap, as queued writes do, so a print that would pass
it is refused as `run_memory` with its line.

A capability that `board.call` reaches runs and commits at once, before the
code goes on. Its commits carry the calling plugin's
`Board-Plugin: <name>@<blob>` trailer, unless the called plugin's own
starlark code traces them as its own. A process plugin that writes with its
own `board put` commits without the trailer. Such a commit stays when the
calling run is refused later, so code that calls a writing capability and
then refuses leaves that write in the board. Only the owner tier can call a
capability that writes.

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
| evaluation, not counting the time the host takes to answer a builtin | 2 s, raised by the `timeout` in the capability's manifest to at most 30 s | `run_deadline` |
| the whole call, the host's answers included, checked as each answer returns; a starlark call that `board.call` reaches shares what is left of it | 30 s | `run_deadline` |
| source | 256 KiB | `code_invalid` |
| nesting of the source: open brackets and prefix operators in a row (`-`, `+`, `~`, `not`), counted before it is parsed; then each level of the parsed syntax tree, `lambda` and `def` included, counted before it is compiled | 100 levels | `code_deep` |
| host data handed in, input included | 32 MiB | `run_host_data` |
| queued writes | 1,000 | `run_writes` |
| output, as compact JSON | 16 MiB | `run_output` |
| nesting of a value Board writes as JSON or as text (`str`, `repr`, `print`, `%`, `format`), or hashes (a dict key, `in` a dict, a set) | 128 levels of lists, dicts, tuples and structs | `run_depth` |
| nesting of a value `==`, `<` or `sorted` compares | starlark's own limit, 3,000 levels (200 in a debug build) | `run_failed` |
| call stack | 200 frames | `run_failed` |
| nested calls | 8, as for every plugin | `board::plugin::too_deep` |

Board writes the JSON of the output, of `json.encode`, and of what
`board.put`, `board.call`, `refuse` and `time.latest` take through a counter that stops at
the output limit, at the heap cap (counting the heap, the writes already
queued and the JSON so far) and at the deadline. A value that is small on
the heap but huge as JSON, such as nested references to one list, is
refused before its JSON is built: as `run_output` for the output and as
`run_memory` elsewhere. An input too large for the heap cap is
`run_memory`. The counter refuses a value nested past 128 levels before it
goes deeper, the limit serde_json applies when `json.decode` reads JSON, so
a deep value cannot overflow the stack. `depth.diff` gives the same limit
to starlark's text of a value (`str`, `repr`, `print`, `%` and `format`)
and to its hash. `run_depth` names the line of the builtin or operator that
went too deep, except for the output, which has no line. Equality and
comparison stop at starlark's own recursion limit as `run_failed`. Board
turns starlark's garbage collector off, because it copies values
recursively; the top level only defines functions, so it has little to
collect.

The ceiling is checked whenever the host returns an answer, so a call ends
once the answer that passes it returns, with the line of the builtin that
asked. A starlark capability that `board.call` reaches runs inside its
caller's answer and stops at the earlier of its own ceiling and its
caller's, so nested calls share one 30 s. A process plugin that
`board.call` reaches has its own time limit, so one such answer can still
carry a call past 30 s.

A Starlark error is `run_failed` and a syntax error `code_invalid`, each with
the line in `fields.line`. A refused run writes nothing it queued; a
writing capability it called keeps its commit. The output schema is checked
before the queued writes are committed, so `board::plugin::bad_output`
leaves them unwritten. The next run in the same process starts clean.
