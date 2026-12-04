# Writing the plan

Write the plan before anything else, because each record you attach goes on
the plan revision the change names.

1. Pipe the plan as JSON to `board -C <board> changes plan`. The plan
   phase's `instruction` in `next` lists the sections to fill and the
   `answers` to give, and `changes plan --help` describes every field,
   including `answers`, `considered` and `owed`, which go on stdin. The
   entry file says what goes in `considered`; put each obligation the change
   leaves owed in `owed`.
2. Keep the plan near 900 words. Read the output's `warnings` before you
   advance: `plan` leaves out each reference that reaches nothing and names
   each required section the text lacks.
3. Once the plan is written, run `next` once with `--through land`. Its
   `ahead` lists every later check, so fix now each one already `missing`,
   such as the test sections the land gate reads.
4. When a check's `remedy` asks for a lifecycle record, write it with
   `board -C <board> changes lifecycle` and send the plan again naming it.
5. To add only the "What the tests prove" or "What the tests do not prove"
   section later, such as at land, run `changes plan-amend` in place of
   resending the plan. `plan-amend --paths <path>` adds a file the same
   way: a test, doc or CHANGELOG path keeps the owner's approval, and any
   other path lapses it (README). An owed entry still needs a resend.
6. To keep the plan in the repository, commit it as a Markdown file,
   record the commit with `changes attach --head`, and send `file`, the
   file's mounted path, in place of `text`. The gates and `changes pr` read
   the file at the head. After editing the file, commit, attach the new
   head and send the plan again; `plan-amend` refuses such a plan
   (`changes::plan::in_file`).
7. When the change does the work of a queued task, attach the task and list
   its path under a `## Closes at merge` heading of its own. The build gate
   then passes it while open, and the merge closes it through `tasks.done`.
   Never close such a task yourself before the merge.

## Plan refusals

- `changes::plan::title_differs` is a warning that the plan's first heading
  is not this change's title. Check that the text is this change's plan
  before you go on.
- `changes::plan::no_answers`, or a check whose detail says the plan gives
  no typed answer: send the plan again with `answers`.
- `changes::plan::no_head`, `changes::plan::file_missing` or
  `changes::plan::file_differs` for a plan kept in a file: commit the file,
  record the commit with `changes attach --head`, and send the plan again
  with `file`.
