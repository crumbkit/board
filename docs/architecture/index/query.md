# Query

This file holds the `board query` detail for [../index.md](../index.md).

`board query '<sql>'` runs one read-only statement against the index. Rows return as
JSON, at most 100 unless `--limit` (at most 10,000) or `--all` says
otherwise, with `truncated` set when rows were left out. Rows also stop
before one that would take them past 64 MiB as printed, even with `--all`.
That cut adds the code `board::output::over_budget` to the report's `summary`
and exits 0. A first row or value past 64 MiB is refused with that code
and exits 1. Each value is counted as the row is read, so a wide row
stops at the value that passes the budget. The report is `rows`, each
row an array in column order, and a `summary` holding `columns`. SQL that does not parse, would write, or holds more than one statement
is `board::query::invalid`; ATTACH, DETACH and PRAGMA statements count as
writes, while table-valued pragma functions such as `pragma_table_info` are
admitted. A query that has spent 1 s of its thread's processor time, or is still running after 5 s of wall-clock time, is `board::query::timeout`, and the message says which limit it passed. A query
sees each fact table filtered to what the current tree reaches, so it answers
the same warm as cold; `main.<table>` is the whole cache, which keeps facts for
other branches.
