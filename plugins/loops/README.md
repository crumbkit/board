# loops

A plugin built into Board for loops: things done again on a cadence, such
as a weekly review. A loop is one record that says what the loop does, and
each run of it is its own record, which names the revision of the loop it
followed and every record it created or changed. Nothing here schedules a
run; whatever starts a run, such as a scheduled task, reads the loop with
`board loops show` and writes the run with `board put --new`.

## The loop record

A loop is a Markdown record at `/loops/<name>.md`, or at
`/loops/<name>/<cadence>.md` when the loop has a version for each cadence,
such as `/loops/review/daily.md` and `/loops/review/weekly.md`. Its
frontmatter is `loops/loop/v1`:

```markdown
---
$type: "loops/loop/v1"
cadence: "weekly"
owner: "agent"
runs_by: "a scheduled task, Mondays 07:00"
status: "active"
reviewed: "2026-12-15"
---

# Review

## Purpose
...
```

- `cadence` is `daily`, `weekly` or `monthly`. A loop at
  `/loops/<name>/<cadence>.md` names the same cadence in its path, and
  `board check` and `board loops check` report one that does not with
  `loops::loop::cadence_mismatch`.
- `owner` is who the loop belongs to, a person's name or `agent`.
- `runs_by` says what starts a run.
- `status` is `active` or `retired`. A retired loop is never due.
- `reviewed` is the day someone last confirmed the file is true.
- The body holds the loop's purpose, its steps and what its owner decides.

## The run record

A run is a JSON record at `/loops/<name>/runs/<id>.json`, for every loop of
that name whatever its cadence. `board put --new --var loop=<name>` names
it with a UTC timestamp and a short suffix. It is `loops/run/v1`:

- `loop` is the path of the loop file the run followed. Required.
- `loop_blob` is the git blob of the loop file the run read, as
  `board loops show` and `board get --json` give it. Required.
- `by` is who ran it, an Actor. Required.
- `started` and `finished` are UTC times; `started` is required.
- `outcome` is `done`, `partial` or `skipped`, and required. A `partial`
  or `skipped` run needs a `note`.
- `created` lists every record the run created, and `changed` every
  existing record it changed.
- `summary` says what the run found.

`board check` reports a `loop` that reaches no record, and each `created`
or `changed` path that reaches nothing, as `board::ref::dangling`, and a
`loop` that reaches another type as `board::ref::wrong_type`.

## Capabilities

| Command | Gives |
| --- | --- |
| `board loops list` | each loop in this board and the boards it mounts, with its cadence, owner, status, reviewed date and latest run; `due` when an active loop has no run that started within a day, 7 days or 30 days, by cadence; `stale` when `reviewed` is more than 14 days ago for a daily loop or 45 for a weekly or monthly one |
| `board loops show --loop <path>` | the loop's fields, its whole text, its `blob` and its latest run |
| `board loops check` | each loop whose path names another cadence, `loops::loop::cadence_mismatch`, and each run whose `loop_blob` is no version of its loop's path, `loops::run::unknown_revision`; refused with `loops::check::found` when it finds one |
| `board loops findings` | lists the problems `board loops check` refuses on, with a hint for each, and exits 0 even when it lists some; `board check` calls it, lists them and exits 1 when there are any |

A run's latest is the one with the latest `started`. `check` and
`findings` find the same problems with the same code. `check` reads a loop's
past versions with `board log`, so a version that was never committed is
known only while it is the current file. When `board log` stops before the
start of a loop's history, at its bound of 100,000 commits or at a shallow
commit, `check` cannot tell whether a blob it did not find is an older
version, and refuses with `loops::check::history_cut_short`, naming the loop
and the run.

`check` and `findings` may run for up to 300 seconds, where `list` and
`show` have 30. The time limit covers every `board log` it runs, one for each loop with a run
that names an older blob, and one such log takes several seconds on a
board with a long history.

The manifest's `check` names `findings`, so on a board that enables loops
`board check` calls it and lists the loops plugin's two codes beside
Board's own. Board keeps the findings until a loop or a run changes or the
board's current commit changes, so after a history rewrite the next
`board check` finds them again. For a run that names its loop's current
blob, the check does not need to read the loop's history with `board log`.
