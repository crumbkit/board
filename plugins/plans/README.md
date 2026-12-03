# plans

A plugin built into Board for the questions an agent session asks the owner, the owner's
answers, and the decisions sessions record. Each schema's descriptions hold
the meaning of every field.

## Records

Each schema declares its folder, so `board put --new --var project=<project>`
names a new question or decision there; `plans.ask` files a question and
`plans.decide` records a decision without building the record by hand. An answer takes its question's id,
so it is written at its path. Its schema declares its folder too, so
`put --new` can write an answer that has no question id.

- `plans/question/v1` at `/projects/<project>/questions/<id>`. `<id>` is a
  sortable UTC time and a short suffix, such as `20261024T1830Z-k3`.
  `question`, `by` (an `Actor` that names the asking session's `local_` id
  in `session`, or the person who asked without a session in `person`),
  `asked` and `status` (`open` or `withdrawn`) are required. A `by` that
  names only a `program` or an `agent` is refused.
  `options`, `recommendation`, `why`, `blocks`, `blocked_work`, `mount`,
  `context_path`, `note`, `also_by` and `withdrawn_reason` are optional.
  `also_by` lists the other askers, as `Actor`s, that `plans.ask` merged
  into the question. `blocks` is the
  path of the change or task that cannot proceed until the question is
  answered.
  `blocked_work` says what cannot proceed in words, when no change names it or
  the change needs more detail. A question is answered when a `plans/answer/v1`
  names it in `question`; answering leaves its status `open`. `board get` of an
  open question prints one line on stderr that names the answer at the
  question's id under `answers/`, with its time, choice and first 80 characters
  of words, or says that nothing is there and to run `board refs <question>`
  for an answer at another path (docs/architecture/records/get.md, Notes beside
  a record). A reference is read from the root of the board it is in, so an
  answer in a mounted board names its question by the question's path in that
  board. `plans.answer` on a question that already has an answer succeeds when
  the stored answer has exactly the same option and words, as when an agent
  retries after a timeout: it writes nothing and returns the stored answer with
  `outcome: already_answered` and a `line` that says so. Any other answer to a
  question whose one answer is at the question's id under `answers/` replaces
  it: the record keeps the new option, words and time, and its `earlier` list
  holds each answer it replaced, oldest first, with that answer's choice,
  words, time, `by`, `evidence` and `written_by`. The time is kept in UTC: a
  time written with another offset, such as `+00:00`, becomes the same moment
  ending in `Z`. Readers see the newest
  answer, because it is the record at that path. A question with an answer at
  another path, or with more than one answer, is refused with
  `plans::answer::already_answered`, which names the stored answers.
- `plans/question/v2` at the same path is a `plans/question/v1` whose
  options may carry three typed fields, which owner checks read in place
  of the option's text: `approves`, the `changes/plan/v1` revision choosing
  the option approves; `clears`, a list of `{conformance, difference}`
  entries naming each UX difference it accepts by its
  `changes/conformance/v1` record and the difference's `id`; and `refs`, the
  `changes/understanding/v1`, `changes/flow/v1`, `evals/eval/v1` and
  `artifacts/version/v1` records it concerns. `plans.ask` writes v2. An
  option of a v1 question has none of these fields, so an answer to it
  approves, clears and concerns nothing.
- `plans/answer/v2` at `/projects/<project>/answers/<id>` answers a question
  of either version and has the fields of a `plans/answer/v1`;
  `plans.answer` and the questions pane write it. Board keeps reading v1
  answers.
- `plans/answer/v1` at `/projects/<project>/answers/<id>`, with its question's
  id. `question` references the question; `choice` names an option's `id`, and
  is left out when the owner's words choose no option; `words` holds the owner's words verbatim; `answered` is when.
  `by`, optional, is the `Actor` who recorded it. `written_by` names the
  plugin and hook, or the client and surface, that wrote the answer, such as
  `plans/pane-answer` or `board-app/phone`.
- `plans/decision/v1` at `/projects/<project>/decisions/<id>`. `decision`,
  `why`, `by` (the deciding `Actor`) and `decided` are required;
  `alternatives`, `refs`, `decides`, `urls`, `review` (`wanted`, or left out
  when no review is wanted) and `written_by` are optional. `refs` lists
  board entries the decision concerns, such as an answer; `decides` names
  the one board entry the decision decides, such as the plan revision it
  approves or the understanding check it signs off, and the owner's reply
  to a question, such as the one `changes ask` files, is an answer that
  `plans answer` writes, not a decision; `urls` lists web pages, such as a pull request.

```json
{
  "$type": "plans/decision/v1",
  "decision": "Ship the plans types unchanged.",
  "why": "Records already in the personal board must stay valid.",
  "by": {"session": "local_335a90f9-0c1d-4e2f-8a9b-7c6d5e4f3a2b"},
  "decided": "2026-10-25T12:00:00Z",
  "review": "wanted"
}
```

`why` must not be empty, except in a stub that a hook wrote without an agent.
Such a stub names its plugin and hook in `written_by`, such as
`runs/pr-create`, and the agent fills in `why` on its next turn.

On a board whose signed rounds are on, the changes plugin's owner checks
count an answer or a decision only when the owner signed it, in a round of
`changes round` that names it with its current content. A signed
`changes.approve` counts only as the owner's approval of the plan revision
it names. Any writer can set `by.person` and `written_by`, so no gate there
reads them. Signed rounds are on only for a board the owner lists in the
signed-rounds file beside the allowed signers file; on any other board an
answer with `written_by` or `by.person` and a decision with `by.person`
count too. The questions
pane asks one round of the answers it recorded when its list empties or the
owner presses "Sign answers". An option that names `<change>#<check id>` names a check,
not the change, so it waives that check and asks for no approval. A
decision approves a change's plan only when its `decides` is the plan
revision it approves and its `refs` name the change; what its words say never decides
it. An agent that records an approval the owner gave in chat names the
owner as `person`, quotes the owner's words in `why`, and then asks the
owner to sign the decision in a round:

```json
{
  "$type": "plans/decision/v1",
  "decision": "The owner approves the plan /changes/timeout/plans/1.",
  "why": "Asked whether he approves the plan, the owner answered \"Approve\".",
  "decides": "/changes/timeout/plans/1",
  "refs": ["/changes/timeout"],
  "by": {"person": "pat", "session": "local_335a90f9-0c1d-4e2f-8a9b-7c6d5e4f3a2b"},
  "decided": "2026-11-15T22:30:00Z"
}
```

## A project's plan

The plugin has no plan record. A project with no mounted repository keeps
its plan in the Markdown body of its `projects/project/v1` record at
`/projects/<project>.md`, which `board projects new --name <project>
--title <title> --brief <plan>` writes. Its decisions and questions are the
records under `/projects/<project>/`, so `board projects show` lists them.
`board put /projects/<project>.md --expect <blob>` with the new Markdown on
stdin revises the plan, and git keeps the earlier ones. A change to a
mounted repository keeps its plan as a `changes/plan/v1`.

On a board that enables projects, `ask` and `decide` warn
`plans::project::no_record` when `/projects/<project>.md` holds no project
record, with a hint that names
`board projects new --name <project> --title '<title>'`, and still write.

## Capabilities

`board plans open [--path /projects/<project>] [--limit <n>]` lists the
questions below the path whose `status` is `open` and that no answer names,
with their options, recommendation and what each blocks. Each question
carries `project`, the folder above its `questions/` folder, and `critical`,
true when `blocks` names a change whose phase is not `done` or `dropped`, or
a task whose status is `open`. A mounted question's `blocks` is read from its
own board's root. Each question carries `session` when a session asked it
and `person` when the asker named a person; a question a person asked
without a session has no `session`. The questions come grouped by project. Within a project
the critical ones come first, then the rest, each oldest first. Projects
come in the order of their first question, so a project holding a critical
question comes before one that holds none. The limit keeps the first
ones. It returns at most 100 by default, with `total`, which counts the
readable ones, and `truncated`. `unreadable` counts
open questions Board marks degraded or this plugin cannot read. Each question
also carries `why`, `note`, `mount` and `context_path`, null when the record
leaves them out.

`board plans waiting [--path /projects/<project>]` counts the questions
`plans open` lists and returns `total`, `blocking` (how many of them are
critical), `unreadable` and `line`, one sentence an agent can end its reply
with, such as "3 questions are waiting for you, 2 of them blocking work. Run
/ask to answer them." The board-plans mod's Waiting button draws `total`
and `blocking`, less the questions that block a change its Ready to land
button counts.

`board call plans.ask` with `{"project": "<project>", "question": {...}}` on
stdin files a question, the record as a `plans/question/v2` holds it, under
`/projects/<project>/questions/`, open and asked now unless it says when.
`board plans ask --project <project> --stdin` with the question on stdin
merges the flag with it; without `--stdin`, Board does not read stdin. The question's fields may also sit at the top level beside
`project`, as `{"project": "<project>", "question": "<text>", "by": {...}}`:
when `question` is not an object, every field but `project` is read as the
question's, `recommended` as `recommendation` unless `recommendation` is
also given, and a field `plans/question/v2` does not hold is dropped. The
call's warnings name each field moved or dropped. A flat question without
`question` text or `by` is refused with `board::plugin::bad_input` naming
the missing field and each field dropped. It first looks in
the project for a question that asks the same words, matched as
`plans.sweep` matches them:

- An open one takes the asker into its `also_by` unless that asker already
  asked it, and nothing is filed. An asker is matched by session when it
  names one, and by person otherwise. `outcome` is `merged` and `path`
  names it.
- Otherwise, one that an answer names gives `outcome` `answered`, its `path`,
  the `answer` (`path`, `choice`, `words`) and `decisions`, the decisions
  whose `refs` name the question or the answer. Nothing is filed.
- Otherwise the question is filed: `outcome` is `filed` and `path` is new.

Before it reads or writes, `plans.ask` checks each option's typed fields
against the board: an `approves` must name a `changes/plan/v1`, a `clears`
entry a `changes/conformance/v1` that lists a difference with that `id`, and
a `refs` entry a record of one of the four types `refs` takes. It refuses
with `plans::ask::unread_reference` when Board reads no record at a named
path, `plans::ask::wrong_reference` when the record is of another type, and
`plans::ask::unknown_difference` when the conformance record lists no
difference with that id, and `plans::ask::repeated_difference` when it
gives that id to more than one difference; each names the field and the
path, and nothing is written.

Each output carries `line`, one sentence that says what happened. A
question its schema refuses, such as one whose `by` names neither a session
nor a person, is refused with `plans::board::refused`, carrying Board's code,
before any question is read, and nothing is written. The refusal's text lists
each refused line with Board's code and the field at fault, such as
`line 1: board::record::invalid: ... fails its schema at "/by": ...`; with
`--json` the lines are in `refusals`. A board that enabled plans before
questions could name a person keeps a schema that requires a session until
`board plugin enable plans` runs again. When the open question is
answered or withdrawn before the merge writes, the call is refused with
`plans::ask::<reason>`, for the reasons `plans.withdraw` gives, and a hint
to ask again. `plans.open` lists each question's merged sessions in
`also_asked`.

`board plans decide --project <project> --decision <text> --why <text>
--session <local_ id>` writes a `plans/decision/v1` under
`/projects/<project>/decisions/`, named as `put --new` names a new record.
It fills in `$type`, `decided` with the time of the call, and `by` from
`--session`, `--person` and `--program`. `--decides` names the one board
path the decision decides. `--alternatives`, `--refs` and
`--urls` are repeated once for each item, and `--review` given bare records
`review: wanted`. JSON on stdin with the same property names works too. The
output gives the `path` written and a `line` that says "Recorded <path>.".
A call with neither `--session` nor `--person` is refused with
`plans::decide::no_author`; a missing `--project`, `--decision` or `--why`,
or a session that is no `local_` id, is refused with
`board::plugin::bad_input`. A put the board refuses is reported as
`plans::board::refused` with Board's code. When nothing was under
`/projects/<project>` before, the decision is still written, and the output
carries a `warning` with the code `plans::decide::new_project` that names
the three nearest project names, so a typo shows. Each call writes a new
decision, so a repeat writes a second one.

`board plans sweep [--path /projects/<project>] [--archived <local_ id>]...
[--apply true]` withdraws each open question below the path that no longer
needs the owner, with a reason that starts `plans.sweep:`. Each question is
withdrawn for the first of these that applies:

- `done` or `dropped`: the change or task `blocks` names is done or
  dropped, and no session or person is in `also_by`. A merged question waits on its
  later askers' work too, which `blocks` does not name, so it is withdrawn
  only when it is answered, when every asker is archived, or when a person
  withdraws it.
- `archived`: the session that asked and every session in `also_by` are
  among `archived`. Board knows nothing of sessions, so the caller names
  the archived ones. A question a person asked without a session, or one
  a person is merged into, is never withdrawn as `archived`, because no
  session of that person can be archived.
- `answered`: a question that an answer names, in the same project, asks
  the same words. Words match after lower-casing and keeping only letters
  and digits.

The sweep leaves open a question that repeats another open question,
because `plans.ask` merges repeats when they are filed.

Without `apply` it writes nothing. With it, each question is read again and
refused with `plans::sweep::<reason>`, for the reasons `plans.withdraw`
gives, if it was answered or withdrawn since the sweep read it, and nothing
is written. Otherwise every question of one board is withdrawn in one commit with
a `Board-Bulk: sweep questions` trailer. A batch may not cross a mount, so
each mounted board gets its own commit; when one is refused, the refusal
lists the boards already written in `written`. It returns `withdrawn` (at
most 100, each with `path`, `kind` and `reason`), `total`, `truncated`,
`counts` by kind and `remaining`, the open questions left.

`board plans stale [--days 7] [--task_days 30] [--project board] [--session <local_ id>]
[--apply true]` lists the work nobody tends and, with `--apply`, asks the owner
about each item. It lists a change in the plan phase whose route is
`unowned` (its repository names no code owner, which is how Board records
a change with no owner), an eval that is planned or running with no verdict, and an open
task with no `owner`, no `defer` and a kind other than `project`. A change
or eval is stale after `days` days without activity, a task after
`task_days`. Activity is the newest of the record's own day (a change's
`touched` and plan id, the start or finish of an eval's runs, a task's
`reviewed`) and the newest commit that touched the record's file, or for a
change any file in its folder, in the repository that holds it. A repository
git cannot read gives no commit activity. With `--apply`, each item becomes
the question `Drop <change|eval|task> <path>?` with the options `drop` and
`keep`, recommending `drop`, filed through `plans.ask`, so an open question
with the same words takes the session into its `also_by`. An item whose
question the owner answered is left out and counted in `already_answered`, so
an answer of `keep` is not asked again. `--apply` needs `--session`, or
refuses with `plans::stale::no_session`. It never drops anything; the
owner's answers are acted on afterwards. It returns `items` (at most 100,
each with `path`, `kind`, `last_activity`, `reason`, `recommendation` and the
`question` filed), `total`, `truncated`, `counts` by kind, `already_answered`
and `outcomes`. It reads changes of `changes/change/v2` only.

`board plans answer --path <question> --option <id> [--words <text>]
[--session <local_ id>] [--program <slug>] [--person <slug>] [--agent <name>]
[--written_by <plugin>/<client>]` records the owner's answer. The Claude
Code mod's pane, Board.app and the ask skill all answer through it.
`--option` is one of the question's option ids, or `none` with `--words`; a question with an option whose id is `none` takes
`--option none` as that option. `--words` defaults to the chosen option's
text. It writes one commit of two lines: a new `plans/answer/v2` at the
question's id under `answers/`, answered now, with no `choice` when `none`
chooses no option, whose `question` names the
question by its path in the board the answer lands in, and the question with its content unchanged,
which must still hold the blob the call read. It returns the answer's path,
the question's path, `choice` (`none` when no option was chosen), `words`
and `answered`.

When the question's `blocks` names a change, read from the root of the
question's own board, the answer then calls `changes.attach --ref <answer>`
on that change, so the change's plan keeps the answer. The output's
`attached` names the change, and `attached.refused` gives the code when
`changes.attach` refused; the answer stays recorded either way. A question
that blocks a task or nothing gets no `attached`, since a task's Markdown
record has no list of references. A question in a mounted board gets no
`attached` either: `changes.attach` reads a change's plan from the root
board, so it cannot attach to a change in a mounted board.

It writes nothing, and fails with its own code, when the path is not
`.../questions/<id>` (`plans::answer::not_a_question_path`), nothing there is
a question (`plans::answer::no_question`), an answer already names the
question at another path, more than one answer names it, or the answer at
the question's id does not read as an object
(`plans::answer::already_answered`), the question's status is not
`open` (`plans::answer::not_open`), the option is not one of the question's
(`plans::answer::unknown_option`), or the option is `none` without words
(`plans::answer::words_needed`). A question, or an answer it replaces,
changed after the read fails with `plans::board::refused`, carrying Board's
`board::put::stale`. It asks for no
Touch ID. The pane keeps the path of each answer it records, and asks the
owner to sign them all with one `changes.round` when its list empties or he
presses "Sign answers".

`board plans withdraw --path <question> --reason <text>` withdraws a
question that no longer matters: it rewrites the question with `status:
"withdrawn"` and the reason in `withdrawn_reason`, if it still holds the blob
the call read, and returns the question's path and the reason. It refuses
with `plans::withdraw::<reason>` for the same paths, missing questions,
answered questions and questions that are not open as `plans.answer` does,
and writes nothing then. An answer recorded between its read and its put
does not stop it, so such a question is both answered and withdrawn, and
`plans.open` does not list it.

## The Claude Code mod

`claude-code/` holds a Claude Code mod, `board-plans`. The band above the
prompt says how many questions are open, and its Show button opens a pane
where the owner answers each one. `/yesterday` opens a pane with the morning
report of the previous day from 07:00. Load it with
`claude --plugin-dir "$PWD/claude-code"`, or install it from the `board`
marketplace. It reads the personal board unless its `board` option names
another, and it needs this plugin enabled there.
[docs/plugins/plans-claude-code.md](../../docs/plugins/plans-claude-code.md)
explains the design.

## Enabling

Board has the plugin built in, so nothing is installed:

    board plugin enable plans

An older install at `${XDG_DATA_HOME:-$HOME/.local/share}/board/plugins/plans`
makes `call` and `plugin enable` fail with `board::plugin::duplicate`.
Remove it; it is usually a symlink to a checkout, so remove the link, not the
checkout.

`board plugin enable plans` writes the three schemas to `.board/types/plans/`,
replacing any hand-kept copies, and names the plugin in `.board/board.json`.
The types stay at v1 and change in place while the plugin has one user; after
such a change, run `board plugin enable plans` again.

## Developing

The plugin is the crate `crates/board-plugin-plans`. It generates its record
schemas and the manifest's input and output schemas from Rust structs with
schemars. The record schemas are committed in its `types/` directory, and a
test fails when they differ from what the structs generate; run it with
`SNAPSHOTS=overwrite` to rewrite them.

This directory keeps the mod. The tests of the plugin through the binary are
in `crates/board-cli/src/tests/built_in/plans.rs`, which runs the same
commands in process.

`plans.migrate [--apply true]` rewrites a question whose `blocks` still holds
words. A value that names one change becomes that change's path, and its words
move to `blocked_work`. Any other value moves to `blocked_work`. A value that
is no text, or a question that already holds `blocked_work`, is listed under
`unread` with `plans::migrate::unread`. Without `--apply` it writes nothing.
With it, every rewrite lands in one commit whose trailer is `Board-Bulk:
migrate questions`. It reads only this board's own questions, so each nested
board runs it itself.
