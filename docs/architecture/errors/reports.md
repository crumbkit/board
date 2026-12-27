# Reports and failures

This file holds detail for docs/architecture/errors.md: the shape of a report,
of an error, of its recovery, and what a report says about a degraded entry.

`--json` prints a command's report in crumbkit's envelope: `schema`
`board/<command>-report/v2`, the report as `data`, and `failures`, one failure
document for each path refused. A listing adds `total`, `truncated` and
`summary`, which holds what describes the whole listing, such as `query`'s
`columns`. `check`'s `summary` counts the entries checked and degraded, and,
when any is degraded, `folders`: the degraded entries under each top-level
folder (`/` for files at the root). Text prints the folders in parentheses
after the degraded count only when the limit leaves degraded entries out. The envelope has no field for notes, so they go to stderr. Text
prints a note before any failure.

Board prints an error in crumbkit's `board/failure/v1` shape: `code`,
`message`, `fields` and `recovery`. A failure inside a report's `failures` also
has `key`, the path asked for, and `index`, its position among the paths asked.
A command that fails as a whole prints the document alone and exits 1, or 2
for `board::cli::usage`.

`recovery` says what to try next. Its `kind` is `run`, with `call`, a command
line that runs as written; `hint`, with `text`, a sentence for a reader, used
when the next step needs a value only the reader has; or `none`, with
`reason`, such as `the plugin gave no hint` for a plugin's own code that has
none. A path refused only for its form, such as one without its leading `/`,
gets a `run` recovery holding the corrected line, with any word quoted that a
shell would split, and an `alternatives` array holding one `{kind: run, call}`
for `board <command> -h`. This holds for an optional path, such as `check`'s, too.
A path whose corrected line still does not parse, and a refused `--field`
pointer, get the recovery `board <command> -h` and no `alternatives`.

Three refused command lines name the command meant in place of clap's
suggestion. `put` given a second argument, such as `board put /notes/a.txt
a.txt`, says that put reads what it writes from stdin. Its hint gives the line
with the argument redirected to stdin and `--file` added before any `--`,
`board put /notes/a.txt --file < a.txt`, and the same line without `--file`
for a JSON record. When the line already has `--file`, or a word in it ends
`.md`, which `put` writes as a file or a record from its input alone, the hint
gives the line without the argument alone, such as `board put /notes/a.md <
a.md`.
Each word is quoted for a shell. A line that is still refused without that
argument, such as one with a second stray word, and a line with `--new`, keep
clap's refusal. A first word that is a common mistake, which is only `cat`
now, names the command meant, `get`, and the hint runs it with the same
words, or `board get -h` when none follow. An enabled plugin named or aliased
by that word still runs, because Board reads plugin commands first. All
keep the code
`board::cli::usage`, and `fields.value` holds the word at fault.

Text prints the same failure as `error: <message>`, then a `key:` line when it
has one, a `help:` line holding the call or the hint text, a `help:` line for
each alternative, and a `code:` line.
A `get` or `refs` run past its byte budget gives one failure, without a `key`,
whose `fields` hold `left_out` (each path not answered), `left_out_from` and
`budget`. Its recovery is `run` with `all` `left_out` and a `call` that
repeats the run's own words, such as `board -C sub get <PATH>... --json`: run
it with every path in `left_out`. Text prints that command with the paths
filled in, on stderr.

## Degraded entries

The check and put reports name a degraded entry's first failing pointer, why,
and how many more (`pointer`, `reason`, `failures`). `reason` is a predicate
about the entry, such as `holds a reference at "/project": nothing is at
/nowhere`. When a record's schema is
missing, cannot be read or does not compile, a check entry names that schema
file (`schema`), as a refused put does.
A check entry's reason for a file that does not parse is `is invalid:` and the
parser's message. For a schema it is `is invalid:` and why the schema does not
compile, or that it is in the `board` namespace, which is Board's own; for a
plugin manifest it is `is invalid:` and why the manifest does not read. The
index keeps the reason with the blob's code, so a warm check reads no file
again. `check` gives each degraded entry a `hint`, filled in with the path
at fault: the entry's own, the reference that dangles, the link or mount a
pointer fails at, or the schema. When that file is in a mounted board, which
Board cannot write, the hint says to fix it in that board's repository. Text
prints each hint on stderr as `hint: <path>: <hint>`.

## Plugin findings

`board/check-report/v3` lists each finding of an enabled plugin's check
(docs/plugins.md, Checks) after the degraded entries and before any
healthy one, as `{"kind": "finding", "plugin", "code", "path", "says",
"hint"}`, where `hint` is null when the plugin gave none. A check that
failed is one such item whose `code` is the call's, whose `path` is the
plugin's manifest and whose `says` is why. Text prints each as `finding
<code> <path> <says>`, with what the plugin wrote escaped, and its hint on
stderr as a degraded entry's prints. `summary` counts `findings` and
`plugins_failed` beside `checked` and `degraded`, and text adds the number
of findings when there are any. A finding makes `check` exit 1. `summary`
also counts `left_out`, the entries a `board/config/v3` leaves out, and
with `--left-out` lists each as `{path, code}` in `left_out_entries`
(docs/architecture.md, Leaving entries out of check).
