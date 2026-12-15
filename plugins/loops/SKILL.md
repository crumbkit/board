---
name: loops
description: 'Loops done on a cadence, and runs that name the loop revision they followed. Use it to see which loops are due or stale, to read a loop before a run, and to check loops and runs.'
---

# loops

A loop is a Markdown record, `loops/loop/v1`, that says what is done on a
cadence. Each run of it is a `loops/run/v1` record.

## Run a loop

1. Read the loop with `board loops show --loop /loops/<name>.md`. Keep its
   `blob`: it is the revision you follow.
2. Follow its steps.
3. Write one run record with
   `board put --new --var loop=<name> < run.json`, which names it
   `/loops/<name>/runs/<id>`:

   ```json
   {
     "$type": "loops/run/v1",
     "loop": "/loops/review/weekly.md",
     "loop_blob": "<the blob show gave>",
     "by": {"session": "local_<id>"},
     "started": "2026-12-15T07:00:00Z",
     "finished": "2026-12-15T07:20:00Z",
     "outcome": "done",
     "created": ["/tasks/fix-the-sync.md"],
     "changed": [],
     "summary": "What the run found."
   }
   ```

   List in `created` every record the run wrote, and in `changed` every
   record it changed. A `partial` or `skipped` run needs a `note`.

Never write a run's notes into the loop file. The loop file changes only
when the loop changes.

## See what is due

`board loops list` lists each loop with its latest run, whether a run is
due, and whether the loop is stale and should be reviewed.

## Check

`board check` reports a loop whose path names another cadence than its
frontmatter, a run whose `loop_blob` is no version of its loop, and a run
whose `loop`, `created` or `changed` path reaches nothing, and exits 1.
`board loops check` lists the first two alone and refuses with
`loops::check::found` when it finds one. The plugin's README describes
each field.
