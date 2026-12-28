# journeys

A Board plugin, shipped as the Starlark folder `plugins/journeys/`, that
keeps user journeys as records and runs them. A journey is one flow a
person or an agent goes through in an app, with the steps they take and what
they should see at each. A program decides each exit status, output pattern,
JSON value and accessibility-snapshot line; the agent judges the rest.
`SKILL.md` says how to write, run and record journeys.

Run `board plugin enable journeys` in a board, beside `runs`, whose run
records it reads and gives, and `plans`, which files approval questions. It
writes four schemas:

- `journeys/journey/v1`: a journey's frontmatter, at `/journeys/<app>/<name>.md`.
- `journeys/steps/v1`: a sequence of steps several journeys share, at
  `/journeys/<app>/steps/<name>.md`, with `params`. A journey includes one
  with a line `use: <path> key=value` in its Steps; the steps take that
  line's place with each `{key}` filled from the line or the parameter's
  `default`. A steps record uses no other.
- `journeys/pin/v1`: a pin's frontmatter, at
  `/journeys/<app>/pins/<journey>/<pin-id>.md`, what one run showed, kept as
  the journey's expected results (Pins, below).
- `journeys/evidence/v1`: the steps record `record` writes for one journey
  run, described below.

A run of an app's journeys is a `runs/run/v1` in the suite
`/suites/journeys-<app>`, one result per journey, whose `case` is the
journey's file name without `.md`. Its evidence is each journey's
`steps.json` under `/suites/journeys-<app>/evidence/<run>/<case>/`, stored
as a `journeys/evidence/v1`. The journey never holds its own result.

## Capabilities

| Capability | Writes | Does |
| --- | --- | --- |
| `check --path <journey>` | nothing | The journey's steps after `use:` lines expand, and each problem: a malformed `json:`, `keep:` or `see:` line, a `use:` line that names no steps record, misses a parameter or names an unknown one, a steps record that uses another, a frontmatter reference that does not resolve, a shot name that is not a plain word (ASCII letters, digits, `-` and `_`, starting with an ASCII letter or digit), and a step heading that has no ASCII letter or digit or is named Before or After. |
| `run --path <journey> --out <dir>` | `<dir>/steps.json` | Runs Before, Steps and After. Each step's console commands run in one `bash --noprofile --norc`, with `set -o pipefail`, each with stdin from `/dev/null`, its stdout and stderr kept to 64 KiB each. Output lines are matched against the command's stdout lines, then its stderr lines. A step fails on any failed line, is blocked on an unbound `{name}`, a filled shot name that is not a plain word, a missing snapshot or screenshot, or a shell that Board cannot run or that stops before the first command, and waits as `unjudged` on an `expect:` line. After a failed step a `reads` journey goes on; a `writes` or `destroys` one skips the rest and runs After. Running into the same `<dir>` merges, so `--parts` splits a web journey around the agent's browser work. |
| `judge --out <dir> --step <id>` | `<dir>/steps.json` | Records `--verdict` on the step's `expect:` lines with `--why`, and `--cause` (product, journey or environment) for a failure. |
| `record --outs <dir>... --suite <suite>` | nothing | The lines of one `board put --batch`: each journey's evidence files and steps.json, then the run record. A step's accessibility snapshot goes in as `<step>.aria.diff`, a diff from the step before that has one, or as the whole `<step>.yml` when the step failed, and its `snapshot` field in steps.json names that file. Each screenshot of a failed step is in `shots`. Refused while an `expect:` line is unjudged. |
| `tree --app <app>` | nothing | The app's journeys by `entry`, then by each steps record they use (always a branch), then by step headings two or more share at the same place; a run of headings only one journey has is left out. Each journey carries its newest result. With `--entries`, `gaps` lists the entry points no journey has as `entry` or names in `covers.commands`, leaving out the root command and each command with subcommands. |
| `affected --paths <path>...` | nothing | The journeys whose `covers.files` name a changed path, whose `covers.paths` hold one, that use a changed steps record or that changed themselves, and the changed paths none covers. With `--approver`, `reapprove` lists each journey the approver approved whose own text or used steps record the change edits, and `approval` gives what a merge question adds to re-approve them in the same answer: with `ready`, its `text` names each journey's newest pin taken from the journey as it is now, with the pin's blob, and `refs` names each journey and pin; without, `missing` gives the commands that run and pin each journey that has no such pin. |
| `pin --out <dir>` | nothing | The lines that save the run in `<dir>` as a pin, and its screenshots in `shots` (Pins, below). |
| `request-approval --pin <pin>` | a question, through `plans.ask` | Files the question that asks the approver to approve the pin, with the options `approve` and `changes`. |
| `status --app <app> --approver <person>` | nothing | Each journey's review state (Approval, below). |
| `tidy --app <app> --approver <person>` | nothing | The lines that remove each pin the approver never approved, taken `--days` (14) days ago or earlier, with its files. A pin whose question waits for an answer stays. |

## What run reaches

`run` records in steps.json each steps record the journey used with its
blob (`uses`), and how long each command and each step with commands took
in milliseconds (`ms`), timed with `perl -MTime::HiRes` in the step's bash;
`ms` is null when perl is missing.

`run` saves each `--var` value and each value a `keep:` line takes in
`vars` and wherever a command, its output or a check line holds it, and
`record` copies steps.json into the board. A `--secret name=value` fills
`{name}` like `--var`, but before steps.json and the summary are written
each secret value, longest first, becomes `{name}` in every string and
number the run saved from a command, its output, a check line or `vars`,
and in each key of an object a `json:` or `keep:` line read from output.
The run's own fields and field names, such as step ids and verdicts, keep
their text. A secret that a command prints as a JSON number may be saved
in another form, such as `1.5` for `1.50`, so print it as a string.
`vars` never holds a secret, so a later `--parts` run without it is
blocked on the unbound `{name}`. A `keep:` value that is exactly a secret
value is saved as `{name}`, but a token a step gets for itself, such as
one a sign-in command prints, is saved as kept, so give a token the
journey needs with `--secret`. Encoded forms of the value (base64, URL
encoding) are saved as printed. A very short value also replaces matching
text in the saved commands and output, so give distinctive values. The
value is also replaced in the forms it takes inside JSON text and in the
text it decodes to as a JSON string, so a value made mostly of escapes
such as `\n` or `\u0041` also replaces the shorter text it decodes to. Each
command's output is cut at 64 KiB before the values are replaced, so a
value printed across the cut keeps its first part, and when two secrets
overlap without one holding the other, the part of the shorter one past
the longer one stays. A kept value that holds a secret is saved with
`{name}` in it, and a later `--parts` run uses that text as saved. A
`--secret` is always `name=value`: text before the first `=` that is a
good name is taken as the name, so never give a value alone. A
`--secret` with a bad name, no `=` or no value is refused with
`journeys::run::bad_secret`, which shows the name only when it is a good
one. A run given
`--secret` ends with `review`: each picture a shot line or a pinned shot
saved (a shot's `<name>.png` and a pinned shot's `<name>.diff.png`, on a
passing step too) and each `<step>.yml`
in its folder, which are saved as the page looked, to look at before
recording or pinning the run. A shot named with a secret is not listed,
because its file name holds the value.

`run` executes the shell commands a journey holds, as the person who calls
it, with only the variables Board passes a program. It refuses a journey
reached through a mount, and one that uses a steps record reached through
a mount (`journeys::run::mounted`), since a mount brings data, never
commands to run. A step whose bash cannot start is blocked; one that passes
its time limit fails. It reads and writes files only in the folder
`--out` names, through `/bin/sh`. A step's commands stop at 600 seconds,
and the whole call at an hour.

`run` sets each value a step's commands use as a bash variable, and puts a
reference to it where the `{name}` stands: `"${…}"` outside quotes and
inside `$( )` or backticks, the bare reference inside double quotes and
inside `(( ))`, and `'"${…}"'` inside single quotes. So a value is always
one word, and bash takes its `$`, backticks, quotes and backslashes as
text. steps.json shows each command with its values filled in. Another
interpreter that reads a value reads it as its own code: a script for
another shell (`bash -c '… {x} …'`, `eval`, `ssh`, `trap`, `PS4`,
`BASH_ENV`), a jq program, and bash arithmetic, which bash runs in
`$(( ))`, `(( ))`, `let`, `declare -i`, an array index, a substring offset
and beside `-eq` in `[[ ]]`. Bash also reads a value given as a variable
name, as in `read {x}`, `declare {x}=1` or `unset {x}`, and that name may
hold an array index. A program may take a value that starts with `-` as an
option, so put `--` before it. A command that opens a heredoc (`<<`, not
`<<<`, and not in a comment) and holds a `{name}` is blocked, with a reason
that names the command; give the value with `printf`. Bash drops a NUL byte
in a value.

## Pins

A pin is immutable and holds no approval. `pin --out <dir>` reads a run
and refuses it with `journeys::pin::stale_run` when the journey or a steps
record it uses changed since the run, and with `journeys::pin::not_passing`
when it did not pass. For a journey whose own console blocks lack the
run's output, it first gives `rewrite`: the journey's whole text with each
command's output written from the run, an expected line that matches kept
and the run's `{run}` id as `[..]`. The agent puts that text, runs again
and pins that run. A steps record's console blocks are not rewritten.

A pin records the journey's blob and each used steps record's blob. For
each web step it keeps the accessibility snapshot as `<step>.aria.md` and
the screenshot of its first `shot:` line as `<shot>.png`, both in
`<pin-id>/`; the snapshot keeps the browser tool's YAML and is named `.md`
because Board gives a plugin the text of a Markdown file. Put each of
`shots` with `board put --file`, then the lines with `board put --batch`.
`--platform`, `--threshold` (0.002) and `--mask <shot>=<role> "<name>"`
describe the screenshots, and with `--approver`, `supersedes` names the
newest pin the approver approved.

`run --pin <pin>` compares each web step with the pin. A node of the
pinned snapshot, its role and name without the `[ref=…]`, that the step's
snapshot lacks fails the step as `pin: <role> "<name>"`. A missing pin
file blocks the step, and so does a pinned snapshot or screenshot whose
blob is not the one the pin holds, since that file was edited after the
pin was taken.

Starlark cannot decode images, so a screenshot whose blob equals the
pin's is the same, and one that differs is judged by the ratio in
`<out>/<shot>.diff.json`. Neither the plugin nor the browser tool writes
that file: the author writes it, with the difference image
`<out>/<shot>.diff.png`, before running again. The file holds one number,
`{"ratio": <the share of the screenshot's pixels that differ, 0 to 1>}`.
With ImageMagick 7, for the pin `<pin>` and the shot `home`, these commands
write both files; they were checked with ImageMagick 7.1.2 on Alpine Linux,
for two identical images (ratio 0) and for two that differ (ratio 0.01):

```bash
board get <pin-folder>/home.png > pinned.png   # <pin-folder> is the pin's path without .md
differ=$(magick compare -metric AE pinned.png "$out/home.png" "$out/home.diff.png" 2>&1 >/dev/null | awk '{print $1}')
total=$(magick identify -format '%[fx:w*h]' "$out/home.png")
jq -n --argjson d "$differ" --argjson t "$total" '{ratio: ($d / $t)}' > "$out/home.diff.json"
```

Past the threshold the step `looks` different and `record` gives the new
image and the difference image in `shots`. With no ratio file the step
`looks` `not measured`, and its check's `note` says the look was not
checked and how to write the file: `not measured` never means the look
passed. Neither fails the step.

## Approval

`status` gives each journey one review state, read from the newest pin
that has a question: `unreviewed` when no pin has one, `awaiting_review`
while that question has no answer from the approver, `approved`,
`changes_asked`, and `approval_stale` when the approved pin's journey blob
or a used steps record's blob differs from the board's now, or the pin or
one of its snapshots or screenshots is no longer the blob it was when
approved, with `changed` naming each. The question names the pin's blob
as `<pin> at blob <blob>`, and an approval counts only for that blob: an
answer to a question that names no blob for the pin never approves it.
One question can name several pins this way, and one approve answer then
approves each. Only a `plans/answer` whose `by.person` equals `--approver`
counts, so an agent's own answer, with a session and no person, never
approves. The plugin names no approver. Any caller can write `by.person`
with `plans.answer --person`, as for the owner-approval rule; signed
answers close that.

## Codes

`journeys::journey::not_found`, `wrong_type` and `invalid`;
`journeys::run::mounted`, `both` and `other_pin`;
`journeys::pin::stale_run` and `not_passing`; `journeys::approval::asked`
and `refused`; `journeys::judge::no_step` and `no_expect`;
`journeys::record::unjudged`; `journeys::out::not_run`,
`other_journey`, `unreadable` and `unwritable`.
