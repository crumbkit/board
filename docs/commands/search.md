# board search

`board search '<query>'` prints the entries of the board and its mounts that
match a query, one per line: the entry's path, its short type and its title.
An entry is a record or any other file, such as a Markdown note. The query
uses the search syntax Flare uses, so the same text finds records in Board and
flares in Flare.

```text
$ board search 'budget type:question'
/plans/questions/q1  question  Which budget line pays for the review?
/plans/questions/q2  question  Can the budget review wait a week?
```

## The syntax

A query is a list of parts separated by spaces. An entry matches when every
part matches.

| Part | Matches |
| --- | --- |
| `budget` | A word. It matches an entry whose path, title, body or text holds it, in any ASCII case. A word of three or more characters matches a text in any Unicode case. |
| `"budget review"` | A phrase in double quotes. It matches as one string, spaces included. |
| `type:question` | The kind of record, by a short name. Each short name matches every version of its type. |
| `type:doc` | An entry with no `$type`, such as a Markdown note or an image. |
| `from:erin` | Who wrote the record: the `by.person`, `by.agent` or `by.program` of its body, in any ASCII case. |
| `from:me` | The owner that `owner` names in `$XDG_CONFIG_HOME/board/config.json`. |
| `path:/notes` | An entry whose logical path starts with the characters `/notes`, so it also matches `/notes-old`. The value must start with `/`. |
| `type:decision,answer` | A comma inside a filter means any of the values. |
| `-type:task` | A leading minus excludes what the part matches. It works before a word, a phrase or a filter. |

The short type names are:

| Name | Matches `$type` |
| --- | --- |
| `task` | `tasks/task/*` |
| `question` | `plans/question/*` |
| `answer` | `plans/answer/*` |
| `decision` | `plans/decision/*` |
| `change` | `changes/change/*` |
| `plan` | `changes/plan/*` |
| `eval` | `evals/eval/*` |
| `run` | `runs/run/*` |
| `artifact` | `artifacts/artifact/*` |
| `rule` | `rules/rule/*` |
| `doc` | no `$type` |

`type:` also reads a short name's plural, such as `changes` or `tasks`, as
the name, and prints `note: type:changes is read as type:change` on stderr.
A `type:` value that names no short type, such as `type:review`, does not
refuse the search. When it is the filter's only value, Board drops the filter,
searches for the value as a word, and prints `warning: type:review names no
type, so it is searched as the word review; board search --filters lists the
types`. Beside other values, as in `type:task,quesiton`, the value is dropped
and not searched, so the search still finds every task, with a warning that
says so. An excluded value that names no type, such as `-type:review`, is also
dropped and not searched. The canonical `query` in the JSON is the query as
Board read it, such as `type:change` or `review`.

A record's title is its `title` field. A record with no `title` uses the
first of `summary`, `decision`, `words` and `question` that it has, so a
question's title is its question and a decision's title is its decision. An
entry with no `$type` is titled by its first heading, or by its file name
when it has none.

Words match by substring, so `run` also matches `running` and `prune`. Word
boundaries come in a later version of the syntax. A word matches a path, a
title and a record's body in any ASCII case, so `budget` matches `BUDGET`
there but `été` does not match `ÉTÉ`. A word of three or more characters
matches a text in any Unicode case, so `été` matches `ÉTÉ` in a Markdown
file. A shorter word matches a text in any ASCII case. The body a word matches is
the record's JSON, so a word can also match a field's name, such as `status`.
A Markdown file's text is its prose after any frontmatter, and a JSON file
with no `$type` has its whole text. The index keeps the first 64 KiB of each,
and a word matches only there. A Markdown record matches by its frontmatter
fields and by its prose. Any other file, such as an image, and a file that is
not UTF-8 match by their path only.

Any other filter, such as `updated:7d` or `in:/tasks`, is refused. The rest
of Flare's syntax (dates, `in:`, `sort:` and the fields only Flare has) comes
in later versions. `path:`, `type:doc` and the `relative_path` code are
Board's own. Flare refuses them until it adopts them, and the case file
Board shares with Flare holds no case for them.

## Mounts of one repository

When the board and a board it mounts both mount one repository at different
commits, a file both commits hold shows once, at its shorter logical path in
characters, which is usually the outer board's mount. The outer board is the
repository's home. The copy shown is the shorter one even when the two differ,
so a word that only the nested copy holds finds nothing without a `path:`
part.
A file only the nested mount's commit holds still shows at its nested path.
Two mounts of one repository whose paths are equally long, such as
`/a` and `/b` mounted side by side, both show their files. Copies are matched
by the clone they come from, so two clones of one repository at different
paths both show.

A query with a `path:` part, with or without a minus, hides no copy, so
`board search 'path:/inner/lib quokka'` finds the nested mount's files.
`board get` and `board ls` read a hidden copy as before.

## Order and pages

Results come in this order: first the entries whose title holds the most of
the query's words and phrases, then those whose body or text holds the most,
then the newest, then by path. Newest means the time the board's working tree
last changed the file, as the index's `worktree` table keeps it. A query of
filters alone lists the newest first. An entry of a mount has no such time
and comes after the board's own, by path. An excluded word does not count.

`--limit` sets how many results one page holds: 50 when it is left out, and
at most 1000. When more entries match, the text ends with a line that gives
the command for the next page, with `--limit` when the page used one other
than 50, and `--json` gives the cursor in `next`. Pass
the cursor to `--after` for the following page. A cursor holds the last
result's place in the order, so an entry written between two pages can be
missed or shown twice.

## JSON

`board search --json '<query>'` prints `board/search-report/v1`. Its `data`
holds the same fields as Flare's `GET /api/search`:

- `query` is the canonical text: the parts joined by one space, field names
  in lower case, and values quoted only when they hold a space or a comma.
- `parsed` lists the parts, each with its `kind` (`word`, `phrase` or
  `filter`), its `text` or its `field` and `values`, whether it is `negated`,
  and its `span`. A span counts Unicode characters from 0, and its `end` is
  exclusive.
- `results` lists each entry's `path`, `type` and `title`. An entry with no
  `$type` has a `type` of `null`, and the text output prints `doc`.
- `next` is the cursor for the next page, or `null` when this page is the
  last.

## Filters

`board search --filters` lists the filters and the short type names, so a
builder that writes queries for a person can offer them. With `--json` it
prints `board/search-report/v1`, whose `data` holds `fields`, each with its
`name`, `kind`, `values` and `about`, and `types`, each with its `name` and
`prefix`. The `doc` type's `prefix` is `null`.

## Errors

A query that does not parse is refused before Board reads the board, with
`board::cli::usage` and exit code 2. The message names each error, and the
JSON failure's `fields` hold the `query` and an `errors` list. Each error has
a `code`, a `span` and a `message` that says how to fix it. The codes are the
ones in the case file that Board shares with Flare:

| Code | Cause |
| --- | --- |
| `unknown_field` | A filter the syntax does not have, such as `updated:`. |
| `unclosed_quote` | A quote with no closing quote. |
| `empty_value` | A filter with no value, or an empty value in a comma list. |
| `empty_phrase` | A phrase with nothing between its quotes. |
| `nothing_to_exclude` | A minus with nothing after it. |
| `too_long` | More than 1000 characters. |
| `unknown_person` | `from:me` when the configuration names no owner. |
| `relative_path` | A `path:` value that does not start with `/`. |

To use `from:me`, add the owner's name to the known boards file, such as
`{"owner": "olive"}` beside its other keys. A Board build older than the one
that added `board search` refuses a file that holds `owner`.

## How it runs

Board compiles the query to one SQL statement over the `resolved` view of
the index, the entries of the current tree. It joins each entry to the
`main.blobs`, `main.bodies` and `main.texts` rows of its blob and to the
`main.worktree` row of its working-tree path, and runs through the same
snapshot as `board query`. A word or phrase of three or more characters
finds its texts through `texts_fts`, a trigram index of the texts, so it
reads no prose, and the ranking counts each word's texts from that index
too. Such a word with no `"`, `\` or control character in it, when it is
not excluded and at most a quarter of the bodies and texts hold it, also
narrows the entries through `bodies_fts`, a trigram index of record bodies,
to those that may hold it, before any body is read. The results and their
order are the same as without it. A shorter word, which a trigram index
cannot answer, reads the prose of each text the filters leave. Every value
from the query goes into the statement as a blob literal of its bytes in
hex, so no text from the query reaches the SQL as text. A search may
spend one second of processor time and wait five seconds in all, as every
query an agent types may, and is refused with `board::query::timeout`, naming
the limit, when it passes either. It asks the index for one result past the
page, so the index sorts only that many. The refusal's hint says to add
a filter, such as `type:task` or `from:erin`, or to use a longer or less
common word, because a word that most entries hold makes the search read
and rank most of the board, and a word of one or two characters reads every
text. The statement checks the filters before the words, so a filter also
saves reading the bodies and texts of the entries it rules out.

## Examples

These ten examples run against a board with twelve records, and a test checks
that each returns the paths its comment names, in that order.

```sh
# Records that mention budget, best title matches first.
board search 'budget'
# /plans/answers/a1, /plans/questions/q1, /plans/questions/q2,
# /tasks/budget-review, /plans/decisions/d1, /changes/budget-report

# A phrase matches as one string.
board search '"the budget"'
# /plans/questions/q2, /plans/decisions/d1

# Questions about the budget, of any version of the question type.
board search 'budget type:question'
# /plans/questions/q1, /plans/questions/q2

# Questions Erin asked.
board search 'type:question from:erin'
# /plans/questions/q1, /plans/questions/q2

# Records the board's owner wrote.
board search 'from:me'
# /plans/answers/a1, /plans/decisions/d1, /plans/questions/q3

# Budget records that are not tasks.
board search 'budget -type:task'
# /plans/answers/a1, /plans/questions/q1, /plans/questions/q2,
# /plans/decisions/d1, /changes/budget-report

# Decisions and answers about the budget.
board search 'type:decision,answer budget'
# /plans/answers/a1, /plans/decisions/d1

# Hiring records that someone other than the owner wrote.
board search 'hiring -from:me'
# /tasks/hiring-plan, /plans/decisions/d2

# Records written by either of two programs.
board search 'from:claude-code,codex'
# /plans/decisions/d2, /suites/gates/runs/r1

# Changes that do not mention budget.
board search '-budget type:change'
# /changes/passkey-login
```
