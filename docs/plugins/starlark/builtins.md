# Builtins and limits

This file holds detail for docs/plugins/starlark.md. Besides the Starlark
standard library, a plugin sees `print`, `json`, `set`, `struct`,
`TREE_CODES` and the builtins below. `crates/board-plugin-runtime` is the
only crate that depends on starlark; `board.rs`, `put.rs`, `json.rs`,
`time.rs` and `codes.rs` there define these.

`TREE_CODES` is the frozen list `["board::ref::dangling",
"board::ref::unreadable", "board::ref::wrong_type",
"board::ref::through_mount"]`: the codes of a record whose own fields are
valid but one of whose references is broken, so code can still read it, as
in `row["degraded"] == None or row["degraded"] in TREE_CODES`. A module
that defines its own `TREE_CODES` reads its own.

## board

| Builtin | Gives |
| --- | --- |
| `board.records(type = None, under = None, glob = None, paths = None)` | each record of `type`, under the folder `under`, whose path matches the SQLite GLOB `glob` and, when `paths` is given, is one of those logical paths, in path order, with `path`, `type`, `repo`, `board` (the mount of the board that holds it, `/` for this board, or None for a record reached another way, such as through a link), `degraded` (Board's code for a degraded record, else None), a frozen `body` and its `blob`. `type = "board/mount/v1"` alone gives the mounts and the links, of this board and of the boards it mounts: each with Board's code for one it cannot follow as its `degraded`, and its pointer's own type, which is `board/repo/v1` for a repo record's `checkout`. A mount has None as its `body` and a link an empty dict, which tells them apart. A pointer that is malformed, and so may be either, has None as its type, an empty dict as its `body` and `board::mount::invalid` as its `degraded`. `board.get` gives the pointer of a mount that Board cannot read, and ends the call at a link that it cannot follow |
| `board.get(path, dangling = False, folder = False)` | one record as `records` gives it, with `text`, a Markdown record's whole file, and `prose`, the text after the frontmatter that claims its `$type`, both None for a JSON record; or None when no file is there, such as at a folder; with `folder = True`, a folder is a row with `board::record::not_a_record` as its `degraded` and None as every other field but `path`, so code can tell a folder or a mount from nothing without `board.refs`, which reads the whole board, and every row adds `board`: `{root, path}` when `path` is in another board, reached through a mount, that enables the calling plugin, with that board's root and the path there, else None. A file that is no record, such as Markdown that claims no `$type`, has None as its `type` and `body` and `board::record::not_a_record` as its `degraded`, with its `text` and `blob`. `records` leaves out `text` and `prose`, so a scan stays within the host-data limit. `get` does not check the record against its schema, so a record that `records` marks `board::record::invalid` has None as its `degraded` here. A foreign ref adds `foreign`, its target's `state`, `at` and `now`. A symbolic link to nothing ends the call with `board::symlink::dangling`; with `dangling = True` it is a row with None as every field but `path` and `board::symlink::dangling` as its `degraded` |
| `board.locate(path, missing = False)` | `(location, None)` or `(None, error)`: where `path` resolves through any link or mount (`{display, path, repository, commit, mounts, exists}`, with `commit` the pinned commit hex in a mounted repository or None in the working tree), or `(None, None)` when nothing is there; with `missing = True`, falls back to Board's resolution for a path with nothing there yet (`exists = False`), a folder or an oversized file |
| `board.entries(under = None, glob = None, recursive = True, text = False)` | each indexed entry under the folder `under` (recursively unless `recursive = False`), whose path matches the SQLite GLOB `glob`, in path order, dropping protected paths, with `path`, `file` (its path in its tree) and `size` (or None when Board does not know it), plus `text` (its indexed prose, cut at 64 KiB, or None) when `text = True` |
| `board.log(path)` | `(history, None)` or `(None, error)`: commits that changed `path`, newest first, walked from `HEAD`: `{path, entries: [{blob}], complete}` |
| `board.capabilities()` | a dict mapping each enabled built-in plugin's `<plugin>.<capability>` to `{read_only}` |
| `board.refs(path)` | the record's references, resolved with Board's mount rules, as `board refs` reports them: `from`, each reference it makes with its `pointer`, `link`, `target` as written, `resolves`, `code` (Board's code for a broken reference, else None) and `foreign` (as `get` gives it, or None), and `to`, each record that names it with its `path` and `pointers`; it also takes a record from `get` |
| `board.foreign(target, into)` | `{path, foreign, written}`: the path a record at `into` stores for `target`, whether it is a foreign ref's, and whether the ref is queued; the queued write needs no declared type (docs/architecture/records/foreign.md) |
| `board.put(path, record = None, text = None, expect = None, strict = False)` | queues a write: `record` alone as a JSON record, `text` alone as the whole Markdown file, or `record` as the file's frontmatter with `text` after it (below); `text` is named, and a path given it ends `.md`; `expect` is a blob, `none` or `any`, as `board put --expect` takes it; with `strict = True` the write is refused where Board would write it with a warning, and otherwise each warning reaches the call's `warnings` |
| `board.absent(path)` | queues a check that nothing is at `path` when the queued writes commit (below) |
| `board.call(target, input)` | `(output, None)`, or `(None, error)` with the refusal's `code`, `message` and `hint`; a capability that writes commits at once (see below) |
| `board.run(program, stdin = None, **placeholders)` | runs `program`, a `programs.<name>` its manifest declares, filling each placeholder by keyword, and gives `(out, None)` with `exit`, `stdout` and `stderr`, or `(None, error)` when it could not start or passed its timeout; docs/plugins/starlark.md, Programs, says the rest |
| `board.run_each(program, inputs)` | runs `program` once for each dict of placeholders in `inputs`, up to 8 at a time, each under its own timeout, and gives a list of `(out, error)` pairs in the order of `inputs`, each as `board.run` gives one, and ends the call with `run_deadline` when the call's ceiling stops any of them; a dict that does not fill the program ends the call before any program starts |
| `board.quote(text)` | `text` as sh, bash, zsh and fish each read it back as one word, to put in a command that a hint or a brief prints, or None when `text` holds a control character, a format character or U+2028 or U+2029, which Board prints as an escape, or a backtick, which would end the code span around the command; a quoted part joins the text beside it into one word, as in `'/changes/a b'/plan.md` |
| `board.clock()` | `now`, `utc_offset`, `day_start` and `today`, pinned when the call started |
| `board.context()` | `machine`, `session` (a valid `local_` id from `BOARD_SESSION` or `CLAUDE_CODE_HOST_SESSION_ID`, else `local_` and the id in `CLAUDE_CODE_SESSION_ID`), `remote` (the caller's `origin`), `root` (the board's repository path, as `board -C` takes it, or None when the host has none) and `name`; the machine is found only when the code asks |
| `json.encode(x)` | `x` as compact JSON, as starlark's own `json.encode` gives it |
| `json.decode(text, default = ...)` | the value the JSON `text` holds; for text that is not JSON, or nests deeper than serde_json reads, `default` when given, as Bazel's `json.decode` does, else the run fails with `run_failed`. Starlark cannot catch an error, so the default lets code refuse malformed text, such as an agent's answer, with its own code |
| `refuse(code, message, hint = None, fields = None)` | ends the call with the plugin's own refusal, naming `fields`; nothing queued is written |

`board.put`'s three forms queue the line `board put --batch` takes. The
`text` form writes every byte as given, so a comment or a key order in the
frontmatter survives; the reach check reads the text's `$type`, and text
that claims none may be written only under the plugin's own
`/plugins/<name>/data/`. The `record` with `text` form writes
`$type` first and every other key in key order, one per line as
`key: <compact JSON>`, quoting a key that is not a plain name; YAML 1.2
reads each line back as the same value, and comments and block scalars are
not written. `text` on a path not ending `.md`, or neither argument, ends
the run with `run_failed`, and frontmatter that does not parse with
`board::frontmatter::parse`; a rendered record its schema refuses is
`board::record::invalid` when the writes commit, and nothing is written.

`board.absent` is for a write that rests on a record not being there, such
as a withdrawal of a question that has no answer. `expect` cannot say that,
since it compares only the path it writes. A file at `path` when the writes
commit refuses them all, and the hint says to run the command again. The
check queues the removal line that expects `none`, which Board refuses while
a file is there, so it never removes one. It may name any path the plugin may
read, through a mount too, and it counts as one queued write.

A reach refusal ends the call; Board's refusal of a read ends the call for
`board.records`, `board.entries`, `board.get` and `board.refs`, while
`board.locate`, `board.log` and `board.call` return a refusal as the second
element of their `(value, error)` pair. A refusal whose
code is not under the plugin's own name is `board::plugin::bad_output`. Inside
a built-in plugin's call, Board's refusal reaches the caller as
`<plugin>::board::refused` with Board's code in `fields.code`. Each line
`print` writes is a `board::plugin::printed` warning.

A capability that `board.call` reaches runs and commits at once, before the
code goes on. Its commits carry the calling plugin's
`Board-Plugin: <name>@<blob>` trailer, unless the called plugin's own
starlark code traces them as its own. A process plugin that writes with its
own `board put` commits without the trailer. Such a commit stays when the
calling run is refused later, so code that calls a writing capability and
then refuses leaves that write in the board.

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
| evaluation, not counting the time the host takes to answer a builtin | 2 s, raised by the `timeout` in the capability's manifest to at most 30 s | `run_deadline` |
| the whole call, the host's answers and programs included, checked as each answer returns; a starlark call that `board.call` reaches shares what is left of it | 30 s, or the capability's `timeout` up to an hour | `run_deadline` |
| source | 256 KiB | `code_invalid` |
| host data handed in, input included | 32 MiB | `run_host_data` |
| queued writes | 1,000 | `run_writes` |
| output, as compact JSON | 16 MiB | `run_output` |
| nesting of a value Board converts to JSON: the output, `board.put`'s record, `board.call`'s input, `refuse`'s fields and `time.latest`'s cron | 128 levels of lists, dicts, tuples and structs | `run_depth` |
| call stack | 200 frames | `run_failed` |
| nested calls | 8, as for every plugin | `board::plugin::too_deep` |

These limits stop honest mistakes, such as a loop over a huge range, a
scan of the whole board, a loop of cheap host asks or a write loop that
never stops. They are not a security boundary: code written to break them,
such as `list(range(2147483647))`, can still exhaust memory and crash the
one board command that runs it; review before install is the guard.

Board counts the levels of a value it converts to JSON before it descends
into each one, the limit serde_json applies when `json.decode` reads JSON,
so such a value nested too deep is refused instead of overflowing the
stack. Starlark's own `str`, `repr`, `print`, `%`, `format`, `json.encode`
and hashing do not count levels, so a value nested a few hundred levels deep
can still overflow the stack there.

The ceiling is checked whenever the host returns an answer, so a call ends
once the answer that passes it returns. A starlark capability that
`board.call` reaches runs inside its caller's answer and stops at the
earlier of its own ceiling and its caller's, so nested calls share one
30 s. A process plugin that `board.call` reaches has its own time limit, so
one such answer can still carry a call past 30 s. A nested call that
committed keeps its commit when the ceiling then passes. A refusal raised
as a host answer returns names no line in `fields.line`, because the bridge
raises it with `starlark::Error::new_other` (`Bridge::ask` in
`crates/board-plugin-runtime/src/serve.rs`), which carries no span, and the
line comes only from the error's span. When a `timeout` makes the deadline equal the
ceiling, a run that passes both while evaluating is refused with the
deadline's message.

A Starlark error is `run_failed`. A syntax error, a failed typecheck such
as a misspelt `programs.<name>`, and an error at the module's top level are
`code_invalid`, each with
the line in `fields.line` when starlark gives one. A refused run writes
nothing it queued; a writing capability it called keeps its commit. The
output schema is checked before the queued writes are committed, so
`board::plugin::bad_output` leaves them unwritten. The next run in the same
process starts clean.
