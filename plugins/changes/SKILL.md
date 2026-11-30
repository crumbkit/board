---
name: changes
description: 'Walks one change to a repository from its plan to its pull request and gathers every record it produces. Use it to start, resume or list work on a repository the board mounts.'
---

# changes

The gate is the contract. A change follows a flow, a list of phases, each
with an instruction and the checks that gate leaving it. `next` says what
the current phase still lacks; `advance` moves on only when no check that
blocks is missing.

This skill says when and why to take each step. Each word's flags and input
shape are in `board changes <word> --help`, and the plugin's README.md says
in full what each word reads, writes and refuses, under "Capabilities".

## Steps

1. Every change does a task. Run
   `board -C <board> changes start --mount /repos/<name> --title '<title>' --task <task>`,
   or leave out `--task` to add one titled as the change. Add
   `--handle @<you>` so the route reflects who owns what, and
   `--flow <name>` to follow another flow than the board's choice, such as
   `small`. Read every path in `docs` and in `surfaced`, and note each
   `obligations` entry and the `close` line that says how to discharge it
   once its work is committed. Ask before changing a file that matches an
   `ask_first` pattern.
2. Run `board -C <board> changes next --path /changes/<name>` whenever you
   start a phase or lose context; `board -C <board> changes open` lists the
   changes in progress when you need one to resume. Do what `instruction`
   says, and fix each check whose `status` is `missing` by following its
   `remedy`. Once the plan is written, run `next` once with `--through land`:
   its `ahead` lists every later check, so fix now each one already
   `missing`, such as the test sections the land gate reads.
   When `ask` is set, only the owner or a reviewer can pass the checks
   left, so put `ask` to them. Stop where the change's `stop` says, or the
   flow's when it has none, unless told otherwise; once `next` returns
   `stop` with `reached` true, `advance` refuses.
3. Write the plan first, because the records you attach go on the plan the
   change names. Pipe the plan as JSON to `board -C <board> changes plan`;
   `next`'s instruction and `changes plan --help` give its fields. Give the
   plan's `answers` beside its text: `ux` is none or mockups, `data` is none
   or stored, and `lifecycle` is none or record; each section holds the
   reason. The gates read the answers to decide which checks apply. List the
   surfaced records you read and do not rely on in `considered`, and the
   obligations the change leaves owed in `owed`, since the gates read paths
   only in those fields, never in the text. Keep the plan near 900 words.
   Read the output's `warnings` before you advance: `plan` leaves out each
   reference that reaches nothing and names each required section the text
   lacks. To add only the "What the tests prove" or "What the tests do not
   prove" section later, such as at land, run `changes plan-amend` in place
   of resending the plan. `plan-amend --paths <path>` adds a file the same
   way: a test, doc or CHANGELOG path keeps the owner's approval, and any
   other path lapses it (README). An owed entry still needs a resend.
   Failure paths has one row per step that can fail: what fails, the
   state it leaves, the recovery, and the order of the check against the
   destructive step it guards. Consumers lists every caller and
   reader of what the change produces or alters, and names the files
   searched. Lifecycle says why nothing changes state, or names the record
   `board changes lifecycle` writes and summarises its states in one line.
   When a change alters state, write its lifecycle record with `board -C
   <board> changes lifecycle`; the gate refuses a `lifecycle` answer of none
   when the plan's paths reach `/rules/<repo>/lifecycle-paths`.
4. Once the plan is written, start a builder with a prompt whose first
   line is the brief's `brief_line`, followed by the whole brief as
   `changes brief` prints it now, as plain text. With the `board-changes`
   mod installed, an edit of the repository by an agent not started from a
   brief runs with a line of advice. The guard refuses two kinds of edit:
   `changes::guard::board_record` refuses an edit of the board config, a
   change record or a mount record, and `changes::guard::unknown` refuses
   an edit in a known board's checkout that it cannot check. An Agent call
   whose prompt breaks the brief's shape gets advice in its result after
   the agent returns; that check never blocks the call or changes the
   prompt, so fix the prompt for the next builder. The guard cannot see
   writes made through Bash. The README's "The write guard" and "The brief
   check" give the codes. Read each rule in the brief's `rules_left_out`
   with `rules.for-path`, since a rule left out for want of room still
   applies. A UI change's brief lists its `mockups` and warns
   `changes::ux::not_agreed` while one lacks the owner's decision.
5. Attach every record you make with
   `board -C <board> changes attach --path /changes/<name> --ref <path>`.
   Set the commit under test with `--head <sha>` after each push, and the
   check suite with `--suite <path>` when the change names none. `next` and
   `advance` fill a missing route from CODEOWNERS and a missing head from
   your checkout's branch, and `filled` names each value; attach another to
   replace one. A `filled` line that starts `head not filled:` only
   suggests the HEAD; attach it yourself when it is this change's work. The
   README's "Filling" entry gives the cases. Name the branch after the
   change. Run `board github pr-create --change /changes/<name>` from the
   checkout to open the pull request and attach it, and when its output has
   `change_note`, run the command the note gives. Record any other GitHub
   issue or pull request with `board -C <board> github ref --ref
   <owner>/<repo>#<number>` and attach it with `--ticket` or `--pull`.
6. Owner checks (`owner-approval`, `data-signed`, `mockups` and waivers)
   count only attached answers and decisions the owner signed.
   `by` and `written_by` are claims any writer can make, so no gate reads
   them. A plan that answers `ux` none and `data` none needs no approval.
   Otherwise file the approval question with `board -C <board> changes ask`,
   whose approving option passes `owner-approval`, `data-signed` and
   `mockups` together, and attach the question and the answer. Record the
   owner's reply with `plans answer`, never as a decision. Then
   `board --personal changes round --records <answer>...` asks him to sign
   up to 20 answers and decisions with one Touch ID;
   `changes round --unsigned true` lists those no signature covers yet.
   Record an approval he gave in chat as the plans skill says, then put the
   decision in a round. A record edited after its round stops counting, and
   so does one whose plan revision or other bound record is edited. An
   approval lapses when a later revision changes the plan's `answers` or
   its Outcome, Out of scope, UX or Data section; ask again with
   `changes ask`. As a reviewer, flag a routine rewrite that alters what
   the owner approved. When you write an
   option by hand that agrees a mockup or waives a check
   (`/changes/<name>#<check id>`), name the mockup or the check only in that
   option, and leave the bare change path out of it, because those checks
   read which paths the chosen option names and never its words. The
   README's approval and waiver paragraphs under "Flows" give the exact
   rules. Agents record `rechecks`; no signature covers them. After a change
   lands, `changes owed` lists the rechecks it still owes, and `changes
   ready` lists the changes that wait only on the owner.
7. Run `board -C <board> changes advance --path /changes/<name>` when every
   check passes. A change that records a pull request moves into `done`
   only once GitHub reports it merged, so land it with
   `board github merge --change /changes/<name>`. To send a change back to
   build for a fix round, such as after a review asks for fixes, run
   `changes reopen` with the reason and your name. To end a change, run
   `changes drop` with the reason. Never move a phase with `board put`.
8. `advance` first runs `changes sync` when the last sync was before today,
   and lists what it ended in `synced`. When `open` or `next` reports
   `sync.stale`, run `changes sync` (`--dry_run true` previews it). Sync
   ends each change whose pull request closed, `done` when merged and
   `dropped` otherwise. Close the task of each change it ends. When a change
   does the work of a queued task, attach the task and list its path in the
   plan under a `## Closes at merge` heading of its own; the build gate
   then passes it while open, and the merge closes it through `tasks.done`.
   Never close such a task yourself before the merge.
9. At most five active changes per repository are in `build`, and apart
   from them five active prototypes, unless the board's `/settings/changes`
   sets another `wip_limit`. A change is active when it was touched
   on one of the last three days; the README says what counts. When a
   call refuses with
   `changes::wip::full`, first run the `command` of each change in `idle`,
   which syncs, drops or resumes it. If
   the work must still start now, run the `override` command with the
   reason in `--over_limit`. Pause new work too when more than five items
   wait on the owner, or one has waited more than two days; ask him one
   question when the ranking is unclear. Pause a change with
   `changes pause` and resume it with `changes resume`.

## Prototypes

When the owner wants to try an idea, run
`board -C <board> changes prototype --mount /repos/<name> --question '<question>' --parent <task>`.
Start one builder from the brief it returns; the owner iterates with it
directly. The builder commits and pushes to `proto/<name>` after every
round, and edits only there. When the owner has his answer, ask him for the
verdict in one sentence and the artifact version he means, and record it
with `changes verdict --state settled`, which also closes the prototype's
task. Ask again when a prototype has had no new round for three days.
Record `abandoned` only when the owner says so. `changes open --kind
prototype` lists every prototype with its verdict.

## Runs

To run a change to a stop, run `board -C <board> changes run --path
/changes/<name>` with `--through` or `--until` a phase and `--inline true`,
and follow the returned brief's `steps` and `stopping`. Without `--inline`,
it starts the agent that `BOARD_AGENT` or `agent` in
`~/.config/board/config.json` names, in a worktree for the change. An
agent running unattended ends with `changes stop`: `reached` at the stop;
`waiting` after writing the `ask` as a `plans/question/v1` whose `blocks`
names the change, passed as `--question`; `refused`, `budget` or `error`
otherwise. Then it exits 0. An agent never moves its own stop; only the
person who started the run moves it, by starting a later run. The
README's "Runs" section has the rest.

## Flows

The plugin ships `development`, `small` and `flow-authoring`; a board's own
flow at `/flows/<name>` wins over a shipped one. Each change references a
stored version of its flow, so editing a flow moves no change in flight.
Run `changes reflow` to move a change to another flow or take up an edit.
To write a flow, start a change with `--flow flow-authoring` and follow it.
The README's "Flows" section says how a flow is chosen, checked and
migrated.

## Refusals

A refusal's message says what to do, and the README lists each refusal
under the word that gives it. These are the refusals that need judgement.

- `changes::gate::unmet`: `missing` names the failed checks and `remedies`
  what to do for each. Run `next`.
- `changes::plan::other_change`: the plan's first heading is another
  change's title, so the text is most likely that change's plan. Send this
  change's own plan. The warning `changes::plan::title_differs` says only
  that the heading differs; check the text is this change's plan.
- `changes::plan::no_answers`, or a check whose detail says the plan gives
  no typed answer: send the plan again with `answers`.
- `changes::paths::outside_plan`: the plan has no paths, or git cannot list
  the diff. A file the diff edits outside the plan's paths does not refuse;
  `changes pr` lists it in the pull request body, so do not rewrite the
  plan for it.
- `changes::ux::not_conformed`: fix each listed element, or for one that
  cannot be built file a `plans/question/v1` that blocks the change, names
  the element and has an option with id `accept`, which alone clears it.
  Then have a clean-context critic write a `changes/conformance/v1` for the
  new head. A difference the owner already accepted names that answer in
  `accepted`.
- `changes::data::not_signed`: run the understanding check and attach its
  record and the sign-off decision.
- `changes::land::not_merged`: merge with `board github merge --change`, or
  drop the change when its pull request closed.
- `changes::land::gh_failed`, `changes::sync::gh_failed`: gh could not read
  a pull request. `advance` leaves the change in its phase. Sync ends no
  change, though a task it closed at merge stays closed and the next sync
  skips it. As a warning in `advance`'s output, it means the advance still
  ran. Check `gh auth status` and retry.
- `changes::sync::stale`: in `open` and `next`, no sync has run today and a
  change records a pull request; run `changes sync`. In `advance`'s
  warnings, the sync it ran first was cut short or its write was refused;
  the advance still ran, so run `changes sync` to finish the sync.
- `changes::sync::owed`, `pull_not_found`, `pull_unreadable`,
  `no_pull_request`: entries or `advance` warnings for changes sync left
  alone. Run each entry's `command`, and for `pull_not_found` check
  `gh auth status` first, since GitHub answers 404 for a repository gh
  cannot see. `changes::sync::unread` has no `command`; repair the mount
  as its `detail` says, then sync again.
- `changes::guard::*`: advice from the write guard, except that
  `board_record` and, in a known board's checkout, `unknown` refuse the
  edit. Build from `changes brief` on the brief's change and mount, after
  `advance` into `build`; a prototype's builder edits only on
  `proto/<name>`. Change a board record through its command, and fix what
  `unknown` names.
- `changes::phase::final`: the change is done or dropped. Run `open`, or
  `start` a new change. To correct its plan, send the plan again with
  `"correct": true`; the change keeps its phase.
