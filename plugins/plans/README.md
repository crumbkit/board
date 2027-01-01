# plans

A plugin built into Board for the questions an agent session asks the owner,
the owner's answers, and the decisions sessions record. Each schema's
descriptions hold the meaning of every field.

## Records

| Type | Where it is written | What it holds |
| --- | --- | --- |
| `plans/question/v3` | `/questions/<id>` | a question, its options and who asked |
| `plans/answer/v3` | `answers/<id>` beside the question's `questions/`, so `/answers/<id>` | the owner's answer |
| `plans/decision/v1` | `/decisions/<id>.md` | what was decided, why and by whom |
| `plans/asked-elsewhere/v1` | any path, such as `/plans/asked-elsewhere` | the mounts whose questions their own board's lead asks the owner elsewhere |
| `plans/needed-by/v1` | `needed-by/<id>` beside the question's `questions/`, so `/needed-by/<id>` | the time after which the answer to the question no longer helps |

`<id>` is the UTC minute and four hexadecimal digits, such as
`20261024T1830Z-4f1c`, and an answer takes its question's id. Each is written
in the caller's own board. `refs` names the records a question or a decision
concerns, its context first: a repository's mount, a project, a person's
record or `/` for the whole board. Records stored elsewhere, such as under
`/projects/<project>/questions/`, stay there and are read as before.

A decision's file is Markdown with an empty body. Its frontmatter holds
`decision` and `why` as YAML text blocks, or as a JSON string when a block
would not give back the same text, and each other field as JSON on its own
line.
Older decisions stored as JSON stay as they are, so ask for decisions by
type, or read one with `board get --json`, rather than reading `.json`
files.

- **Questions.** `status` is `open` or `withdrawn`. A question is answered
  when an answer names it in `question`. `answer` leaves the status as it was.
  `by` names who asked, as any `Actor`, and `also_by` the others who asked
  the same. `blocks` is the record that cannot proceed until the question is
  answered, and `blocked_work` says so in words. An option may carry
  `approves`, `clears` and `refs`, which say in typed fields what choosing
  it approves, accepts and concerns. `role` names the asker's role, such as
  `lead`, which outlasts the asking session.
- **Answers.** `choice` names an option's `id` and is left out when the
  owner's words choose none. `words` holds the owner's words verbatim.
  `written_by` names the plugin and hook, or the client and surface, that
  the owner answered through, such as `plans/pane-answer`. `given_as` is
  `option` when the owner picked an offered option and `words` when they
  wrote their own words. `earlier` lists the answers this one replaced,
  oldest first.
- **Decisions.** `decides` is the one record the decision decides, such as
  the plan revision it approves. `review` is `wanted` when the owner should
  look at it. `why` may be empty only in a stub that a hook wrote, which
  names itself in `written_by`. The lint `decisions-without-why` lists such
  stubs.

`plans/question/v1`, `plans/question/v2`, `plans/answer/v1` and
`plans/answer/v2` are still read, and never rewritten to a newer version. A reference is read
from the root of the board that holds it, so an answer in a mounted board
names its question by the question's path in that board. An answer in this
board may name a mounted question by its path here.

## Capabilities

Every input is a flag, and JSON on stdin takes the same names.

### ask

    board plans ask --question '<text>' --refs /repos/board --option 'ship=Ship it today.' --option 'wait=Wait a week.' --recommendation ship --why '<reason>'

It files a question. `--refs` is repeated, and each must name a record or
folder that exists; `/projects/garden` is stored as `/projects/garden.md` when
that file is there. `--blocks`, `--blocked_work`, `--note`,
`--context_path` and `--role` fill the fields of their names. `ask` refuses
`--blocked_work` without `--blocks`, because the waiting line counts a
question as blocking only through `blocks`. `--session`, `--person`,
`--program` and `--agent` say who asks. Unless they name a session or a
person, `by` also names the session the environment names: the `local_` id
in `BOARD_SESSION` or `CLAUDE_CODE_HOST_SESSION_ID`, else `local_` and
Claude Code's own `CLAUDE_CODE_SESSION_ID`. So a session that asks as a
program and agent can still find its questions with `open --by`.

`--needed_by` takes a UTC time, such as `2027-03-31T23:00:00Z`, after which
the answer no longer helps. A time with another offset, or a date alone, is
refused with `board::plugin::bad_input`. In the same commit as the question,
`ask` writes a `plans/needed-by/v1` record beside the question it filed or
joined: `/questions/<id>` gives `/needed-by/<id>`, and
`/projects/x/questions/<id>` gives `/projects/x/needed-by/<id>`, so a question
has at most one. When that record is already there, a sooner time replaces
it and a later one leaves it. Nothing is written for the `answered` outcome,
or for a question outside a `questions/` folder. Board 0.5.0 lists the
question without its time, and `board check` there warns
`board::record::unknown_type` on the record.

It first looks in this board for a question that asks the same words about
the same thing. Words match after lower-casing and keeping only letters and
digits. Two questions are about the same thing when a ref of one is a ref of
the other, or the folder that holds its `questions/`. The first of these
outcomes that applies is given:

| `outcome` | When | `path` |
| --- | --- | --- |
| `answered` | answered questions that match together concern everything `--refs` names, as in `sweep`; `decisions` gives the decisions whose `refs` name one of them or its answer | the question answered last |
| `merged` | an open question matches; the asker joins its `also_by`, unless it already asked, and their refs join its `refs`, except as below | that question |
| `filed` | neither | the new question |

For each thing `--refs` names, the newest answer about it counts. When one
answer counts for everything, `answer` gives it. When several do, they may
differ, so `answer` is left out and `line` gives each, the newest first, with
its path, what its question was about, the option it chose and its words.
When only some of what `--refs` names was answered, the question is merged or
filed, so the owner can be asked about the answered part again.

An asker is matched by session, else by person, else by its whole `by`. A
merged question gains each ref it lacks, after its own, so `open --context`
lists it there too. It does not gain a ref to a record that another question
in the same words already concerns, whether that one is open, answered or
withdrawn. Another copy of the board may have answered this question before
it gained the ref, and after `board sync` that answer would make `sweep`
withdraw the other question. A `plans/question/v1` has no `refs`, so it
becomes a `plans/question/v2` when it gains one.

The asker can then wait on a question about only some of what they named.
`line` names the rest, with the newest answer about each. For what has no
answer it says to ask about that alone, or, when the question is about
another part of the same record, to ask again once it is answered or
withdrawn. An answer about a part of a record is none about the whole. Once
everything is answered, the same `ask` gives every answer.

### decide

    board plans decide --decision '<what was chosen>' --why '<the reason>' --refs /repos/board --session <local_ id>

It records a decision. `--refs` works as in `ask`. `--alternatives`, `--refs`
and `--urls` are repeated, `--decides` names one record, and `--review` asks
the owner to look. `by` comes from `--session`, `--person`, `--program` and
`--agent`. Without `--session`, it also names the session the environment
names, beside any person or agent: the one in `BOARD_SESSION` or
`CLAUDE_CODE_HOST_SESSION_ID`, else `local_` and Claude Code's own
`CLAUDE_CODE_SESSION_ID`. With no session, person or agent, it is refused.
A repeat records a second decision.

A decision approves a change's plan when its `--decides` is the plan revision
and its `--refs` name the change. An agent that records an approval the owner
gave in chat names the owner as `--person` and quotes the owner's words in
`--why`.

### open, waiting

    board plans open --context /repos/board
    board plans waiting

`open` lists the questions that wait: those whose status is `open` and that
no answer names. `--context` keeps those whose `refs` name that record and
those stored under its folder. `/projects/garden` and `/projects/garden.md`
are one context. `--by <local_ id>` keeps those that session asked or
joined: those whose `by` or `also_by` names it. A question whose asker
names no session is never kept. `total` counts what the filters keep.
The `ask` plugin's skill puts these questions to the owner and records
the answers.

The questions come grouped by `project`, the folder above the question's
`questions/`, or the first record its refs name when it lies at its board's
own `/questions/`. Within a project the `critical` ones come first: those
with a time nearest time first, then the rest oldest first. Projects come
in the order of their first question. A question is critical when a valid
`plans/needed-by/v1` record beside it gives a time, or when `blocks` names
a change that is not done or dropped, or a task that is open. A question
with a time lists `needed_by` and `passed`, which is true once the time has
passed; it stays first until it is answered or withdrawn. A time whose
question is answered, withdrawn or missing counts for nothing, and its
record stays as history. `limit` keeps the first 100 unless given.
`unreadable` counts the open questions that Board marks degraded or whose
fields have another shape.

A `plans/asked-elsewhere/v1` record lists in `mounts` the mounts whose
board has its own lead that asks the owner itself, and says why in `why`.
`open` and `waiting` leave out the questions stored in a listed mount and
in every board mounted inside it, and count them in `elsewhere`. With
`--by`, `open` counts in `elsewhere` only that session's questions.
A `--context` that lies inside a listed mount lists that mount's questions
as before. Only records stored in this board count, so a mounted board
cannot hide questions from the board that mounts it. A record that
`board check` faults lists nothing, so a path that is no mount, such as
the folder above a mount, leaves nothing out. Deleting the record brings
the questions back.

`waiting` counts what `open` lists, as `total`, `blocking` and `unreadable`,
and gives `line`, one sentence an agent can end its reply with. It also
calls `workflow.approved --stalled`, passing in `asked` the paths that
the open questions it read name, so the call reads no question again:
`stalled` counts the approved changes
that are stalled, and the line adds a clause such as "and 2 approved changes
are stalled", which is gone when none are. In a board that does not run the
workflow plugin `stalled` is 0. When the call fails for another reason,
`approvals_unreadable` is true and the line says Board cannot read the
approved changes. The stalled count does not follow `--context`.

### answer

    board plans answer --path <question> --option <id> --words '<words>'

It records the owner's answer. `--option none` with `--words` chooses no
option, unless the question offers an option whose id is `none`. `--words`
is the chosen option's text when left out. `--given_as option` or
`--given_as words` says how the owner gave it. The question is put back unchanged
in the same commit, so an edit made after the read refuses the answer.

- **The same option and words again** write nothing and return `outcome`
  `already_answered`. When `--session`, `--person`, `--program` or `--agent`
  names a field that the stored `by` lacks, that field is added and the
  outcome is `by_added`.
- **A different answer** replaces the stored one, which moves to `earlier`
  with its time in UTC.
- **An answer at another path, or several,** cannot be replaced, so the call
  is refused.

### withdraw, sweep

    board plans withdraw --path <question> --reason '<why>'
    board plans sweep --archived <local_ id> --apply

`withdraw` sets a question's status to `withdrawn` and keeps the reason in
`withdrawn_reason`.

`sweep` withdraws each open question of this board, or of `--context`, for
the first of these kinds that applies. Without `--apply` it only lists them.

| Kind | When |
| --- | --- |
| `done`, `dropped` | the change or task `blocks` names has ended, and nobody else is in `also_by` |
| `archived` | the asker and everyone in `also_by` are sessions that `--archived` names, none of them also names a person, a program or an agent, and the change or task `blocks` names is not still open. A question that blocks open work stays until that work is done or dropped |
| `answered` | answered questions in the same words together concern everything this one concerns; the reason names each with its answer |

A question concerns what its `refs` name, and the project or other folder that
holds its `questions/`. When the owner answered the same words about only some
of that, the question stays open and the owner sees it again. An answer about
a whole record also covers a part of it, such as `/projects/garden.md#beds`,
and an answer about a part covers that part alone.

The withdrawals are one commit of at most 500 questions. `--context` narrows
a larger sweep. A commit is one board's, so sweep a mounted board from inside
it, with `board -C <board> plans sweep`.

### decisions-without-why

    board plans decisions-without-why

A lint for `lint.run`: it lists each `plans/decision/v1` whose `why` is empty
or only spaces, in path order, as `{"findings": [{"path", "says"}]}`. It
writes nothing. A decision with no `why` at all is invalid, and `check`
reports it. Turn it on with a `lint/lint/v1` record whose `call` is
`plans.decisions-without-why`, as the lint plugin's skill says.

### An answer given during another call

`withdraw`, `sweep --apply` and a merge of `ask` write a question that they
read as unanswered. When `answer` stores an answer to it before they write,
Board refuses them and nothing is written. Run the command again: `withdraw`
is then refused with `already_answered`, `ask` returns the answer when it is
about everything asked, and `sweep` leaves that question and withdraws the
others.

- **The check covers the path `answer` writes,** the question's id under the
  `answers/` beside its `questions/`. An answer that `board put` stores at
  another path during the call is not seen.
- **A mounted question** is checked in the mounted board itself. When the
  refusal repeats, that board holds an answer its mount here does not show
  yet. Run `board mount update <mount>` first.

### Two copies of a board

`board sync` joins two copies of one board, such as those of two computers.
When one withdrew or swept a question that the other answered, there is no
conflict, and the question is then withdrawn and has an answer. The answer
wins. `open` and `waiting` leave the question out, `ask` returns the answer,
`answer` can replace it and keeps it in `earlier`, and `withdraw` and `sweep`
leave the question alone. Its `status` stays `withdrawn`.

An answer does not record what its question concerned when it was given. When
one copy answers a question about A while `ask` in the other joins an asker
about A and B to it, the answer counts for B too once the copies are joined.
`sweep` then withdraws a question in the same words about B that was filed in
the first copy, although nobody answered it.

## Refusals

| Code | Why |
| --- | --- |
| `plans::ask::bad_option` | an option is not `<id>=<text>`, or repeats an id |
| `plans::ask::no_author` | no flag and no environment variable names who asks |
| `plans::ask::no_blocks` | `--blocked_work` says what waits on the question but no `--blocks` names that change or task, so the waiting line would not count it as blocking |
| `plans::decide::no_author` | no flag names a session, a person or an agent, and no environment variable names a session |
| `plans::decide::other_board` | the first ref is in another board, mounted here, that enables this plugin; record the decision there, or give a record of this board or `/` first |
| `plans::answer::unknown_option` | the question does not offer the option |
| `plans::answer::words_needed` | `none` chooses no option and no words are given |
| `not_a_question_path` | the path does not end in `/questions/<id>` |
| `no_question` | nothing at the path is a question |
| `already_answered` | an answer names the question, and `answer` cannot replace it |
| `not_open` | the question is withdrawn and has no answer |

The last four are codes of both `plans::answer` and `plans::withdraw`. A
refusal of Board's own is `plans::board::refused` with Board's code in
`fields.code`: `board::path::not_found` for a ref or context that names
nothing, and `board::put::stale` when a record changed after the call read it.
When an answer was stored after the read, the code is `board::put::invalid`
and the line in `fields.refusals` has `board::put::stale`. Run the command
again after either. A refused call writes nothing.

## Limits

`open`, `waiting` and `sweep` read every question, answer and
`plans/needed-by/v1` record of the board and its mounts, also with
`--context`, and so does `ask` when a stored question matches. Board hands a plugin at most 32 MiB in one call, and past that the call is
refused with `board::plugin::run_host_data` in `fields.code`. A call's memory
has no cap, so a very large board can instead exhaust memory and end the
command. In either case, remove old answered
questions together with their answers, in the board that holds them, with
`board put --batch` and one line `{"path": "<path>", "remove": true}` for each
record, at most 10,000 in a batch. `<path>` is the record's path without
`.json`, such as `/questions/20261024T1830Z-4f1c`. A path with `.json` is
refused with `board::path::not_found`, and the whole batch with it. Git keeps
the records, `ask` no longer returns those answers, and `board check` reports
each record that still names one.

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

## Developing

The plugin is this folder: `plugin.json`, the schemas in `types/`, and
`main.star` with the modules it loads. `read.star` says which answers name a
question and which questions belong to a context, `digest.star` orders them,
and `match.star` says which ask the same. Its tests run through the binary in
`crates/board-cli/tests/built_in_tasks/plans.rs` and the folder beside it.
