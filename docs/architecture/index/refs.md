# What `refs` prints

This file holds the output detail of `board refs` for
[../index.md](../index.md).

Each answer is what the path alone gives, with the limit applied to each, so
a run prints at most the number of paths times the limit reference lines,
plus a note or error for each path. A refused path does not stop the others and makes the run exit 1. Text
prints each path's lines under a `==> <path> <==` header, as `get` does, and
an error names its path on a `key:` line. JSON is always one `board/refs-report/v2`,
for one path too. `data` holds each path's references in the order asked, and
`failures` each refusal with the `index` of its path. Each mount pointer in a
location's `pointers` carries the `follow` ref its record names. One run takes at most 10,000
paths; more is `board::cli::usage`. A path that does not parse as a logical
path, such as `tasks/a`, refuses the whole run as `board::cli::usage`. As `get`
does, `refs` answers each path only while its output, counted in the format
printed, is under 64 MiB, always the first, and names every later path in the
`left_out` of one `board::output::over_budget` failure; the library's `Board.refs` asks
for those again.
