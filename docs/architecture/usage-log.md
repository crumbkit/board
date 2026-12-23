# The usage log

This file holds detail for docs/architecture.md. It says what Board records
about each of its own runs, where, and how to turn that off.

## Where the file is

Every `board` process appends one line to `usage.jsonl` in
`$XDG_STATE_HOME/board/`, which is `~/.local/state/board/` when
`XDG_STATE_HOME` is unset. crumbkit-usage writes it, as it does for other
tools built with crumbkit. Beside it are `usage.key`, which keys the hashes
below, and `usage.lock`, which serialises writers. The directory is created
with mode 0700 and the files with mode 0600, so only the user's account can
read them. Past 10 MB the next run keeps the newest 5 MB of lines.

Nothing is printed about the log. A run that cannot write its line, because
the directory is read-only or another run holds the lock for more than
100 ms, drops the line and keeps its output and exit code. Deleting the
directory is safe: the next run creates it again with a new key.

Setting `BOARD_USAGE_LOG=off` turns Board's log off, and so does any
non-empty value other than `1`, `on`, `true` or `yes`, in any letter case.
A run with the log off writes nothing and creates no directory. The
variable is Board's own: no variable turns off the logs of other tools.

## Reading it back

`board self usage` reports the patterns in the log where callers waste
effort, `board self figures list` gives each command's figures,
`board self runs list` lists each run grouped by session, and
`board self runs export` prints every stored record, or those after the
run that `--after` names. They run in any directory and open no board.
The help of `self usage` names the log's file and `BOARD_USAGE_LOG`.
`self runs export` streams to stdout as it reads, so its line records no
stdout size.

## What a line holds

A line holds the command's name, the names of the flags that were typed,
the exit code, the code of the failure the run reported, the time the run
took in milliseconds, the bytes it wrote to stdout, who called it (such as
`claude-code` for a Claude Code session or `person` at a terminal), Board's
version, random trace ids, and keyed hashes of the session and of the
arguments. It never holds an argument's value, a path, a record's content,
query text or anything read from stdin.

Two fields describe Board's index, and each is left out when it has
nothing to say:

- `lock_ms` is the time in milliseconds that the run waited for the
  index's write lock after another process held it, written when it is
  at least 1 ([index.md](index.md#a-busy-index)).
- `facts.labels.index_fallback` names why the run used an index in
  memory: `busy` when another process held the lock past the wait,
  `no_cache` when there is no cache directory, and `unusable` when the
  index file could not be used. Each label appears at most once.

## How runs are recorded

- `board call plans.waiting` records `"command": "call plans.waiting"`,
  because each capability is a command below `call`.
- The short form, `board plans waiting`, records the same command with
  `"alias": true`.
- A Starlark plugin that calls another capability runs in the same process,
  so only the command that was typed gets a line.
- A process plugin that runs `board call` starts another Board, which writes
  its own line. That line's `parent` is the outer line's `run`, and both
  have the same `trace`. Board passes `XDG_STATE_HOME`, `TRACEPARENT`,
  `TRACESTATE` and `BOARD_USAGE_LOG` to a process plugin for this, so the
  nested Board writes to the same log, or to none when the log is off.
  Board also passes every variable whose name is ASCII capital letters,
  digits and underscores ending in `_USAGE_LOG`, such as `TREW_USAGE_LOG`,
  so a plugin that is a tool of its own reads its own switch without its
  capability's `env` naming it. Board passes no other variable for the
  log.
- A run that SIGINT, SIGTERM or SIGHUP ends writes its line with
  `"interrupted": true`. SIGKILL ends a run with no line. A signal that was
  ignored when Board started, such as SIGHUP under `nohup`, stays ignored,
  and the run writes its line when it finishes.
