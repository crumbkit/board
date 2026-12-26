# What an error names


A `board/failure/v1` document carries `fields` when the error knows any value at
fault. Each key appears only when Board knows its value. The table lists the
keys of Board's own codes; [docs/plugins.md](../../plugins.md) says what a
plugin's own code carries.

| Key | JSON type | Codes that carry it | Meaning |
| --- | --- | --- | --- |
| `path` | string | a code about one path, such as one from resolving it (`path::not_found` or `mount::commit_missing`), reading it with `get`, writing to it with `put` (for `put --new`, the folder), updating the mount there, or syncing a change to it (`sync::edited`, `sync::kept`, `put::symlink`) | the logical path at fault: a dangling link, a mount for a mount's code or for `put::through_mount`, or the file that a refused `put` reaches for `record::not_a_record` |
| `ancestor` | string | `path::not_found` | the deepest ancestor of the missing path that exists. The hint lists it, unless the path ends `.json` and the path without `.json` resolves; then the hint names that path |
| `blob` | string | a code `get` gives for a file whose bytes it read (`json`, `record`, and `schema::invalid` for a schema in the reserved `board` namespace); `put::stale` | the blob the path holds |
| `pointer` | string | `record::invalid`, `ref::malformed`, `plugin::bad_input`, `put::credential` for a record; `schema::invalid` from `put`, as `/$type` | a JSON pointer into the record or the call's input |
| `faults` | array of objects | `record::invalid` from `put --strict` (a warned `put`'s warning leaves it out and states only the first fault), and `plugin::bad_input` from `call` and `plugin run` | each place the schema refuses, up to 8 in pointer order, with its `pointer` and `fix`, the sentence that says what to do there; `pointer` stays the first fault's |
| `type` | string | `record::unknown_type`, `repo::unreadable` and `schema::invalid` from a `put` whose record's schema is missing, cannot be read or does not compile; `plugin::schema_missing` and `plugin::schema_differs` from `call`; each batch schema line refusal but a failed write | the record's type |
| `schema` | string | as `type`, but batch schema lines set it only on `schema::differs` and a `json` code for the board's copy | that type's schema file, by its path from the board's root |
| `directory` | string | a code that a directory has of its own, such as `path::case_collision`, refusing a `put` beneath it | that directory, by its path from the board's root, without a leading `/` |
| `plugin` | string | `plugin` codes from `call` that name one plugin; every plugin's own code | the plugin |
| `capability` | string | `plugin::no_capability`, `plugin::ambiguous`, `plugin::bad_input` | the capability called |
| `offered` | array of strings | `plugin::no_capability` when the named plugin lacks the capability, also when a former name offered it until a release removed it | each capability that plugin offers |
| `nearest` | string, or array of strings for `path::not_found` | `plugin::no_capability` when no plugin offers the capability and one offered name is near; `path::not_found` when the deepest ancestor that resolves holds at most 10,000 entries and one is near the segment that missed | the nearest offered name; for a path, up to 5 segments in `ancestor`, nearest first: each that starts with the missed segment, then each within an edit distance of a third of its length, then each sharing a prefix of at least that third. A `.json` at the end of the missed segment is left out before ranking, a segment that starts with `.` is offered only when the missed segment starts with `.` too, and an entry git ignores is never offered. The hint names them, then still says to run `board ls` on `ancestor` for all |
| `plugins` | array of strings | `plugin::ambiguous` | each enabled plugin that offers the capability |
| `needed_by` | array of strings | `plugin::schema_differs` from `call` when records keep Board from refreshing a built-in plugin's schemas | the first 10 records, by logical path, that the board's copy admits and the shipped schema refuses |
| `needed` | number | as `needed_by` | how many records in the board's own tree need an older copy |
| `stderr` | string | `plugin::failed`, `plugin::timeout`, `plugin::too_large`, `plugin::bad_output`; every plugin's own code; `sync::failed` | the end of the plugin's stderr, or of git's, with bytes that are not UTF-8 replaced |
| `tables` | array of strings | `query::invalid` for a missing table | every table and view |
| `columns` | object of string arrays | `query::invalid` for a missing column | each table or view the statement names, mapped to its columns; `{}` when it names none |
| `found` | string or null | `put::stale` | the blob the path holds, or `null` for nothing |
| `target` | string | a `symlink` code; `ref::dangling` | the symlink's text, cut to 100 characters and its length when longer, with backslashes and the characters a logical path may not hold escaped; for a dangling link, the missing path it points to |
| `uri` | string | `uri::invalid`, `uri::not_found`, `uri::read_only` | the board URI the command was given |
| `alias` | string | `plugin::alias_conflict` | the alias that more than one enabled plugin declares |
| `file` | string | `config::not_found` when the known boards file names no personal board | that file |
| `var` | string | `put::folder_unfilled`, `put::var_unused` | the placeholder, or the `--var` |
| `offset` | number | `put::nul` | the byte offset of the first NUL in the text, which the hint names |
| `refusals` | array of objects | `put::invalid` and `put::stale` for a batch | each refused line, in order, with its `line` (from 1), `code`, `message` and, when it names any, its own `fields` |

A stale put's hint gives the `--expect` that matches. When `columns` is `{}`,
the hint points at `sqlite_master`. Text output prints, after the `code:` line,
one `line <n>: <code>: <message>` line for each of a batch's `refusals`, then
the plugin's stderr.
