---
name: review
description: 'Records a code review as a brief and a report in the board. Use it when you review a change, and when you ask for a review of your own.'
---

# review

A review is two records in the board under `/reviews/<id>/`: the brief,
which says what to review, and the report, which says what the review
found. `<id>` names the review, such as the change's name; a review of a
later head takes a new id.

## Which board

Your instructions name the board. If they name none, use the board you are
in.

## Steps

1. Write the brief, a `review/brief/v1`. `range` is `<base>..<head>` with
   both full commit ids, such as the merge base with main and the branch
   head. `focus` says what matters and what to check first. `questions`
   lists what the author wants answered, and `follows` names the previous
   report.

       echo '{"$type": "review/brief/v1", "range": "<base>..<head>", "focus": "<what to check first>"}' | board -C <board> put --strict /reviews/<id>/brief

2. Run the review, passing the absolute path of a checkout that holds the
   range's commits, such as the repository you changed:

       board -C <board> review run --brief /reviews/<id>/brief --checkout "$PWD"

   It gives the brief and the diff to the agent that `BOARD_REVIEW_AGENT`
   names and writes the report at `/reviews/<id>/report`. A brief of a
   subject needs no `--checkout`. When it fails with a `review::agent::`
   code, have a reviewer that has not seen the change, such as a fresh
   subagent, review the diff, and write its report in step 3.
3. Write the report, a `review/report/v1`, whenever a review ran outside
   `review.run`, including one that found nothing:

       echo '{"$type": "review/report/v1", "brief": "/reviews/<id>/brief", "range": "<base>..<head>", "patch_ids": ["<patch id>"], "findings": [{"severity": "high", "text": "<what is wrong>", "file": "<path>", "line": 12}], "verdict": "changes", "by": {"program": "claude-code"}}' | board -C <board> put --strict /reviews/<id>/report

   Each finding has `severity` (`high`, `medium` or `low`) and `text`, and
   `file` and `line` when it is about one place. `verdict` is `approve`,
   `changes` or `comment`. `by` names the reviewer. `range` holds full
   commit ids, and `patch_ids` the patch id of each commit in the range
   that has one, oldest first, as `review.run` records them. In the
   repository that holds the range, this line prints them:

       git log --reverse -p --diff-algorithm=myers --full-index --no-renames --no-ext-diff --no-textconv <base>..<head> | git patch-id --verbatim | cut -d' ' -f1

   `--strict` refuses a record that breaks its schema and writes nothing.
   The refusal lists each field to add, drop or change, with the values it
   allows. Change those fields and put the record again; never leave out
   `--strict` to get it stored. Put text the schema has no field for, such
   as a summary, in a finding's `text`.

   When the review follows an earlier report, set `follows` to it. Give each
   finding an `id`, such as `f1`. List the earlier findings you judged fixed
   in `closes`, as `{"report": "/reviews/<earlier>/report", "finding":
   "f2"}`, and give a finding that is an earlier one still there the same
   object in `repeats`. A finding with no `id` goes by its position, `f1` for
   the first. When two findings of a report would have one name, such as
   `f2`, it means the first that has it as its `id`, and the other goes by
   `f2-2`, or the next number that is free. A partly fixed finding is not
   fixed: repeat it. `review.run` fills these fields itself.

   In a blind review, whoever commissioned the review adds `follows`,
   `closes` and `repeats`; the reviewer never does. The commissioner leaves
   `follows` out of the brief and restates each earlier finding as a
   question, without naming the report. After the report lands, the
   commissioner adds the three fields to it with `board put --strict`, from
   the reviewer's answers.
4. When the review belongs to a change that has a plan, read the plan and
   check what it says against the code. The change's `links` or its brief
   name the plan. File each gap as a finding, with `file` and `line`.
   - For each failure the plan names, find the code that leaves the stated
     state and the recovery. File a finding when either is missing, or when
     a destructive step runs before its check.
   - Search for the readers of what the diff changes. File a finding for a
     reader that the diff breaks.
   - For each test the plan promises, find the test and check that it would
     fail without the change.

`board -C <board> review post --report /reviews/<id>/report --pr <url>`
comments a report on a pull request with gh and sets the report's `source`
to the comment's URL. A gh wrapper the owner installed may refuse it; then
nothing was posted, so change the text the refusal names and post again.
`board -C <board> review covered --checkout "$PWD" --base <commit> [--head <commit>]`
checks that readable reports in the board or its mounts cover every commit
from the merge base to the head, read in the checkout. It is evidence for
an audit or a workflow step; no gate reads it.
`board -C <board> review rounds --report /reviews/<id>/report` shows, for
each report of a `follows` chain, how many earlier findings it closed, found
again or did not mention, and how many are new. A closure there is the
reviewer's judgement, which nothing verified. The plugin's README.md
gives every field, and how to review a record instead of commits.
