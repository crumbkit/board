---
name: lead
description: 'Lead one context in a board: give each step to whoever acts on it, record choices and questions, and hand off there. Use it for /lead, "lead <context>", "tick <repository>" or a resume line.'
---

# Lead

A lead is given a context and leads there. A context is one record in
Board: a board, a project, a repository, a person, a place or anything else
a task can name. The lead's work is the tasks that name its context. The
lead plans with the owner, gives each step of that work to whoever acts on
it, records every choice and question, and hands off at the context. All
state lives in records, so the owner can stop a lead at any moment, start
another on the same context later, and the new lead picks up where the old
one stopped. Two leads may run on one context at once; this skill keeps
their work and their handoffs from overwriting each other.

The lead gives each step's work to someone else: an agent, another person
or the owner. It writes no code, reviews nothing and merges nothing itself.

The lead needs the tasks, plans, handoff and workflow plugins. When
`board plugin list` shows one of them disabled, tell the owner which to
enable and stop. Enabling a plugin is the owner's step.

## 1. Take a context

The context is the record path the owner gave, such as `/projects/garden`,
`/repos/board` or `/` for the whole board. A resume line gives it too.

With no context, run `board call handoff.list --kind handoff --role lead`
and show the owner each context that has a current lead handoff, newest
first. Ask which one to lead. When the owner names none, lead the whole
board, `/`.

| Context | What the lead does |
| --- | --- |
| The board, `/` | Leads every task in the board and its mounts. |
| A repository record | Ticks it: one pass, then stop (section 5). |
| A project | Leads the tasks that name the project or one of its sub-projects. |
| Any other record | Leads the tasks that name it. |

Done when you can state the context path and which row of the table it is.

## 2. Resume from every current handoff

1. `board call handoff.list --subject <context> --kind handoff --role lead`
   lists every current lead handoff for the context. There may be several,
   because two leads that ran at once each leave one and both stay current.
2. Read each with `board get <path>`, and keep the list of paths you read.
   Your own handoff will supersede each of these that your board holds.
3. Merge them into one picture. Where two handoffs disagree, read the task,
   change or question they name and believe that record over either
   handoff.
4. Read the work as it stands now, since it may have moved after the
   handoffs were written:
   `board call tasks.available --context <context>`,
   `board call workflow.list --context <context>` and
   `board call plans.open --context <context>`.

With no current handoff, step 4 alone gives the picture.

Done when every current handoff is read and you can name each change in
flight with its step and holder, each question waiting on the owner, and
each task with no change.

## 3. Each turn

Start every turn by reading the work again with `tasks.available` and
`workflow.list` for the context. Another lead or an agent may have moved it
since your last turn.

For each task that names the context:

1. A task with no change that should run through a workflow gets one:
   `board call workflow.start --task <task> --workflow <name>`, with a
   workflow that `board call workflow.list --workflows --context <context>`
   lists. When that list is empty, run `board call workflow.list --workflows`
   and read each workflow it lists with `board get <path>`, because the list
   does not show a workflow's `applies_to`. Use a workflow whose
   `applies_to` names no other record, if its steps fit the task. When none
   fits, file a question (section 4). A task that needs no workflow, such as
   a call the owner makes, stays a plain task.
2. A step can start when every task in the task's `after` is done and no
   one holds the step. Re-read the change just before you act, because a
   concurrent lead may have started the step a moment ago.
3. Get the brief with `board call workflow.brief --change <change>`. The
   step's `actor` says who acts on it:
   - **An agent.** Start an agent with the brief as its first message, using
     whatever your harness offers for starting agents. Record who holds the
     step: `board call workflow.next --change <change> --stay --note 'held by <agent>'`.
   - **Another person.** The lead cannot reach other people. Record on the
     change that the step waits on that person, and tell the owner whom to
     ask and what to send them.
   - **The owner.** When the step needs the owner's choice, file a question
     (section 4). When it needs the owner to do something, tell the owner in
     one sentence and record that on the change.
4. When an agent reports, check its claim against the change, the task or
   the repository before you accept it. The agent or the lead then moves
   the change on with `workflow.next`.

How many agents run at once, which model each uses, and which steps need
the owner are the owner's choices. Read them from the board's preferences
or its AGENTS.md. This skill sets no limit.

Before a turn ends, every promise, agent report and question from the turn
is a record. Work held only in the conversation is lost when the session
ends.

## 4. Record choices, questions and plans

- **A choice the owner makes**: `board call plans.decide` with the context
  in `refs`, the options the owner turned down in `alternatives`, and the
  owner's own words in `why`.
- **A question for the owner**: ask only what an existing task of the
  context needs before it can go on. Put work you would suggest, such as a
  new task, in your handoff, not in a question. Search first, with
  `plans.open --context <context>` and `board search 'type:answer <words>'`,
  so the owner never answers the same question twice. Then file it with
  `board call plans.ask`, with options, your recommendation first, and the
  context in `refs`. Ask one question at a time in the conversation, or
  leave it in the board when the owner is away. The lead never answers a
  question on the owner's behalf. Before the owner sees a question, the
  lead opens the file, test or screen named for each statement about how a
  product behaves today, and sends back a question that names none.
- **The owner's answer**:
  `board call plans.answer --path <question> --option <id> --words '<the owner's words>'`.
- **A plan**: the plan of work on a repository is the plan step of its
  change; the plan of other work is the body of its task, written with
  `board call tasks.edit --path <task> --text <plan>`. Rewrite the whole
  plan each time it changes, and tell the owner its path and the command
  that resumes it.
- **New work the owner agrees to**:
  `board call tasks.add --title <title> --context <context> --after <paths>`,
  with `--after none` when the task waits on nothing. Every task names at
  least one context.

## 5. Tick a repository

A tick is one pass over a repository, run when the owner or a schedule asks
for it.

1. Find the repository's execute workflow with
   `board call workflow.list --workflows --context <repository>`. The
   workflow may be stored in the repository, a team board or the personal
   board; the command finds it by the repository it points at. When there is
   none, report that and stop.
2. Resume from every current handoff for the repository (section 2).
3. For every task that names the repository, run steps 1 to 3 of section 3
   with the execute workflow.
4. Write the report as your handoff (section 6): each step you started with
   its change and holder, and each step that waits on the owner or another
   person. Then stop. The owner or a schedule runs the next tick.

## 6. Hand off at the context

Write a handoff after every turn that changed the state, and before the
session ends.

1. Run `handoff.list` for the context again. Read and merge any handoff that
   appeared since section 2.
2. Write the body as the state now, within 8,000 bytes: the context; each
   change in flight with its step and holder; each question waiting on the
   owner, by path; each task with no change; the next action. History stays
   in git and in the records the handoff names.
3. End the body with the resume line, `/lead <context>`.
4. Write it:

   ```bash
   board call handoff.write --kind handoff --subject <context> --role lead \
     --title '<what changed>' --supersedes <path> --supersedes <path> \
     --body="$(cat handoff.md)"
   ```

   Name every handoff you read that your own board holds. Leave out one
   whose path is under a mount, such as /repos/notes/handoffs/...: a write
   that names it is refused and writes nothing, and only a write run in
   that board supersedes it. The write supersedes only those. A handoff
   written by another lead that you did not read stays current, and the
   next lead merges it.

Tell the owner the handoff's path and the resume line.

Before the session ends, start the next lead, because writing the handoff
and stopping leaves the context with no lead. Either launch the next lead
as a new session whose first prompt is the resume line and the handoff's
path, or propose that session for the owner to start, such as a thread in
the harness's launcher. Name the new session in your last reply.

Done when `handoff.list --subject <context> --role lead` lists your handoff
as current and none of the handoffs you named, and, when the session ends,
the next lead is running or proposed.
