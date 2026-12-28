---
name: plans
description: 'Records a session''s decisions, each question for the owner, and the owner''s answers. Use it when you choose between options a later session needs to know about, or when work waits on the owner.'
---

# plans

The plans plugin keeps decisions, questions and answers in the board, so
the next session finds them.

## Which board

Your instructions name the board. If they name none, use the board you are
in. The records go in the board, never in a repository's files.

`<context>` is the board path of what the record concerns, such as
`/repos/board` for a repository, `/projects/garden` for a project, or `/` for
the whole board. Give it as the first `--refs`, and repeat `--refs` for each
other record it concerns, such as a plan, a task or an answer.

## Decisions

1. Before you decide, look for the decisions already recorded on the
   subject, and read each one that bears on yours with
   `board -C <board> get <path>`:

       board -C <board> search 'type:decision <words>'

   `type:question` and `type:answer` find questions and answers the same
   way, and `from:<person>` keeps the records that person wrote.
   `board -C <board> refs <context>` lists every record that names the
   context.

2. When you or the owner choose between options, record a decision. Record
   it as its own record, even while you write a change's plan; the plan can
   name it.

       board -C <board> plans decide --refs <context> --decision '<what was chosen>' --why '<the reason>' --alternatives '<what was not chosen>'

   Claude Code's session is named for you. Any other agent adds
   `--program <program> --agent '<your name>'`.
   It writes `/decisions/<id>.md` and prints the path. Repeat `--alternatives`
   for each option not chosen and `--urls` for each web page, such as a pull
   request. Give `--decides` with the one record the decision decides, such
   as the plan revision it approves. Add `--review` when the owner should
   look at it. Each call records a new decision.

3. When the owner approves a change's plan in chat, record that with the
   owner's name as `--person` and their words, quoted, in `--why`:

       board -C <board> plans decide --refs '/changes/<name>' --decides '<plan record>' --decision 'The owner approves the plan <plan record>.' --why 'Asked whether they approve the plan, the owner answered "<their words>".' --person '<the owner>'

   Set `--person` only for a decision the owner made. Record the owner's
   reply to a question with `plans answer`, never as a decision.

4. Where the board-runs mod is loaded, a pull request records its own
   decision. Give the reason, and each alternative you weighed, in single
   quotes before `gh`; in a board with this plugin the mod refuses
   `gh pr create` without a reason:

       BOARD_WHY='<why this change>' BOARD_ALTERNATIVE='<an alternative>' gh pr create …

5. `board -C <board> plans decisions-without-why` lists each decision
   whose `why` is empty. Fill in each one's reason with `board get` and
   `board put`.

## Questions and answers

1. When only the owner can answer and the work cannot go on without the
   answer, ask it with the options the owner may choose:

       board -C <board> plans ask --refs <context> --question '<what the owner is asked>' --option 'a=<option a>' --option 'b=<option b>' --recommendation a --why '<why you recommend it>' --blocks <change or task> --blocked_work '<what waits on it, in words>'

   - `--blocks` names the change or task that waits on the answer, and
     `ask` refuses `--blocked_work` without it. When the waiting work has
     no record, such as a pull request in another repository, file a task
     for it with `board tasks add` and name that task.
   - `--needed_by <UTC time>`, such as `--needed_by 2027-03-31T23:00:00Z`,
     says when the answer stops helping. Give it only for a real event at
     that time, such as a sign-in that expires and stops a backup, and
     leave it out otherwise. `plans open` lists a question with a time
     first, nearest time first, and the waiting line counts it as blocking.
   - When the question says how a product behaves today, name the file,
     test or screen that shows it, in the question or in `--note`, and read
     it first.
   - Add `--role <your role>`, such as `lead` or `orchestrator`, when you
     have one.
   - Claude Code's session is named for you, from `CLAUDE_CODE_SESSION_ID`
     or, in the desktop app, `CLAUDE_CODE_HOST_SESSION_ID`. Any other agent
     says who asks with `--program <program> --agent '<your name>'`, or
     `--session`. `plans open --by <local_ id>` lists the open questions a
     session asked or joined.
   - When the owner says "ask" or "ask your questions" to a working session,
     it asks only the questions it filed or joined, found with
     `plans open --by <its local_ id>`, without first checking whether it
     may. The lead and a standing session that asks every board's questions
     read it as a round over all open questions instead.
   - Never put a secret in a question.

2. Act on the `outcome` it returns:

   - `filed`: it wrote `/questions/<id>`.
   - `merged`: an open question already asks this, and you now wait on it.
     When its answer will not be about all your `--refs`, `line` names the
     rest and gives the answers the owner already gave about them. Act on
     those, and ask about what has no answer as `line` says.
   - `answered`: the owner already answered about everything your `--refs`
     name. Act on the `answer` it returns and ask nothing. When that took
     several answers there is no `answer`, and `line` gives each one with
     what it is about, the newest first. For each thing, act on the newest
     answer about it.

3. List the questions still waiting for an answer, the most urgent first:

       board -C <board> plans open --context <context>

   Leave out `--context` for every question. `board -C <board> plans
   waiting` gives their count and one line to end a reply with. A question
   with a time lists `needed_by` and `passed`. Once `passed` is true for a
   question you asked, withdraw it, or withdraw it and ask again with what
   is true now.

4. When the owner answers in chat, record the option they chose and their
   words verbatim:

       board -C <board> plans answer --path <question> --option <id> --words "<the owner's words>" --person '<the owner>'

   `--option none` with `--words` records an answer that chooses no option.
   Add `--given_as option` when the owner picked an offered option, or
   `--given_as words` when they wrote their own words. A different answer later replaces this one and keeps it as history. The
   question's stored `status` stays `open`; `board -C <board> refs
   <question>` lists the answer that names it.

5. Withdraw a question that no longer matters:

       board -C <board> plans withdraw --path <question> --reason '<why>'

6. Withdraw every question whose work ended, whose askers are all archived
   sessions while the work it blocks is not open, or that was already
   answered in the same words about everything it concerns:

       board -C <board> plans sweep --archived <local_ id> --apply

   Leave out `--apply` to see the list first. It covers the questions of
   `<board>` itself, so run it once for each mounted board too.

## A project's plan

- A project with no mounted repository keeps its plan in the Markdown body
  of its project record, `/projects/<project>.md`.
- The body holds a `## Steps` list only. It lists no decision or question:
  those whose `--refs` name the project belong to it, and `board projects
  show --path /projects/<project>.md` lists them.
- Start the project with its first plan as the body:

      board -C <board> projects new --name <project> --title '<project title>' --brief "$(cat plan.md)"

- To revise the plan, read the record into a file, edit the body and
  write it back:

      board -C <board> get /projects/<project>.md > plan.md
      board -C <board> put /projects/<project>.md --expect <blob> < plan.md

- Leave the frontmatter as it is; change its fields with `board projects
  edit`.
- This command prints the `blob`:

      board -C <board> --json get /projects/<project>.md | jq -r '.data[0].blob'

- On `board::put::stale`, read the record again and redo the edit.
- Git keeps every earlier plan.

## A question for another board

A record never names a path in another board. When the answer must come
from another board, such as a team board's lead:

1. Write a request in your own words, as docs/guide/exchange.md describes:
   one subject line, a body under 800 words, and no path from this board.
2. Check it with `board --personal call boundary.check`, `to` naming the
   other board, as docs/guide/exchange.md shows. When no boundary covers
   it, write nothing and ask the owner a question here instead.
3. Write the request at `/exchange/<role>/<id>.md` in the other board, then
   your copy at `/exchange/sent/<id>.md` in the task's own repository.
4. Name the copy on the waiting task:

       board -C <board> tasks ref --path <task> --add /exchange/sent/<id>.md

   A project task is v2 and takes no refs until projects move to their own
   records, so `tasks ref` on it is refused with `tasks::ref::not_v3`. Add a
   v3 child task that names the copy instead, with JSON on stdin. `context`
   names the records it belongs to:

       echo '{"title": "<what waits>", "parent": "<project task>",
         "context": ["<record>"], "refs": ["/exchange/sent/<id>.md"]}' |
         board -C <board> tasks add

5. When a reply arrives, check it as in step 2 with `to` naming your own
   board, copy it under `/exchange/sent/<id>/replies/`, and add that copy as
   in step 4.

The plugin's README.md says where each record goes and what each refusal
means.
