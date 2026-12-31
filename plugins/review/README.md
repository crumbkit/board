# review

A Board plugin for code review, shipped as this folder: `plugin.json`, the
two record schemas under `types/`, and the Starlark code of its four
capabilities: `main.star` and the modules it loads. The author of a change
writes a brief. `review.run` gives the brief and the diff to an agent that
has not seen the change, and records what it found as a report. A brief
can instead name a record pinned by its blob, such as a plan, and the agent
reviews that record.
`review.post` comments a report on a pull request. `review.covered` checks
that reports cover a range of commits; it is evidence for an audit or a
workflow step, and no gate reads it. `review.rounds` shows what each review
of a change closed, found again and raised.

## Records

`review/brief/v1`, written by the change's author at `/reviews/<id>/brief`:

- `range`: the commits under review as `base..head`, both full commit ids,
  so a range cannot pass git an option. Every git call also puts
  `--end-of-options` before revisions.
- `subject`: the record under review, as `{"record": <board ref>, "blob":
  <its blob id>}`. A brief has either `range` or `subject`, never both.
- `focus`: what matters and what to check first.
- `questions` (optional): what the author wants answered.
- `follows` (optional): the report this brief continues from.

`review/report/v1`, one review at `/reviews/<id>/report`, has either `range`
and `patch_ids`, or `subject`:

- `patch_ids`: the patch id of each commit in the range that has one,
  oldest first, so the report still covers the commits after a rebase. A
  patch id is `git diff-tree -p --no-renames --no-ext-diff --no-textconv
  --full-index <commit> | git patch-id --verbatim`, run without global or
  system git config. A merge or an empty commit has none. SKILL.md gives a
  `git log` line that prints them for a report written by hand.
- `findings`: each has `severity` (`high`, `medium` or `low`) and `text`, and
  `file` and `line` when it is about one place. `id` (optional) names it in
  its report, such as `f2`; a finding with none goes by its position, `f1`
  for the first. `repeats` (optional) is the earlier finding it still is, as
  `{"report": <board ref>, "finding": <its id>}`.
- `closes` (optional): the earlier findings the reviewer judged fixed, each
  in the form of `repeats`.
- `verdict`: `approve`, `changes` or `comment`.
- `brief`, `by` (an `Actor`), `cost` (`seconds`, `input_tokens`,
  `output_tokens`), `source` (a URL such as a GitHub comment) and
  `follows`: optional.

## The agent

`review.run` starts the argv in `BOARD_REVIEW_AGENT`, a JSON array of strings
the user sets, whose first string must not be empty:

```sh
export BOARD_REVIEW_AGENT='["claude", "-p", "--output-format", "json", "--setting-sources", "user", "--tools", "", "--strict-mcp-config"]'
```

- The command never comes from a board's tree, so a pull request cannot
  choose what runs on the reviewer's machine. No shell parses it.
- It runs in a new empty directory, reads the prompt on stdin, prints its
  answer on stdout, and sees `ANTHROPIC_API_KEY` and
  `CLAUDE_CODE_OAUTH_TOKEN` when Board has them. Git never sees them.
- The prompt goes to the model provider: the diff, or a subject's whole
  record. Keep secrets out of board files.
- The diff, the record and the brief are untrusted, so run the agent with no
  tools, MCP servers or project settings, as the example does.
- The answer must end with a JSON object holding `verdict` and `findings`.
  When the brief follows a report with findings, the prompt lists them with
  their ids and asks for the ids the agent judges fixed, in `closes`, and
  the one each finding repeats, in `repeats`.
- When stdout is Claude Code's JSON envelope (`--output-format json`), the
  answer is its `result`, `by` is `{"program": "claude-code"}`, and `cost`
  comes from `duration_ms` and `usage`. Plain text leaves `by` and `cost`
  out.

## Capabilities

`board review run --brief /reviews/<id>/brief [--checkout <dir>]`:

- Reads the brief from the board's own tree; a brief reached through a
  mount is refused as `review::brief::not_found`.
- For a range, reads the commits with git in `--checkout`, the absolute path
  of a checkout that holds them, such as the repository a change edits.
  The base becomes the merge base of the base and the head, so commits the
  base gained after the branch point do not show as reverts.
- For a subject, reads the record through Board, refusing with
  `review::subject::moved` when it is off its pinned blob and
  `review::subject::not_found` when Board reads nothing there, such as a
  JSON file with no `$type`. A Markdown file is shown whole, with or without
  a `$type`. A JSON record is shown as its body encoded on one line, since
  Board gives plugin code no JSON file's text, so a finding's line number
  for it names no line of the file.
- Starts the agent for up to 1,740 seconds, then writes the report once,
  with `expect: none`. It names the findings `f1`, `f2` and so on, and
  records what the agent closed and repeated as references to the report the
  brief follows. An id that names none of that report's findings, or a
  closure of one the answer also repeats, is left out, with a warning, and
  listed in the output's `dropped`. When no readable report is at `follows`,
  the agent is shown no earlier findings and a warning says so.
- Fails before the agent with `review::brief::not_found`,
  `review::report::exists` (write a new brief whose `follows` names it),
  `review::checkout::missing`, `review::range::unknown`,
  `review::range::unrelated`, `review::range::too_large` (the diff is over
  the 16 MiB Board keeps of a program's output) or `review::git::failed`;
  and after it with `review::agent::not_set`, `invalid`, `not_started`,
  `failed`, `timeout` or `bad_output`. Nothing is written. When another
  writer put the report while the agent ran, the put is refused and the
  answer is lost; run again with a new brief.

`board review post --report /reviews/<id>/report --pr <url>`:

- `--pr` is `https://github.com/<owner>/<repo>/pull/<n>`.
- Reads the report from the board's own tree, else
  `review::report::not_found`. A report whose `source` is set is skipped,
  and its `source` is returned with `posted: false`.
- Builds the comment from the verdict, `by`, the range or subject, each
  finding, with the earlier one it repeats, the findings it closes and the
  report it follows. Every `@` is followed by a zero-width
  joiner, so text an agent wrote mentions no one.
- Checks no boundary. A gh wrapper ahead of gh on `PATH`, such as the
  boundary plugin's example (plugins/boundary/SKILL.md), checks the comment
  before gh sends it.
- Runs `gh pr comment <url> --body-file -` for up to 40 seconds, then sets
  the report's `source` to the URL gh printed, at the blob it read. gh
  reads its login from its own config, `GH_TOKEN`, `GITHUB_TOKEN` or
  `GH_CONFIG_DIR`.
- Fails with `review::gh::failed` when gh does not finish, exits non-zero,
  or prints no comment URL on the pull request; the report is unchanged,
  and gh may still have posted, so check the pull request before posting
  again. When the report changed while gh ran, the put is refused; the
  warning that names the comment's URL stays, so set `source` with
  `board put`.

`board review covered --checkout <dir> --base <commit> [--head <commit>]`:

- Checks each commit from the merge base of the base and the head (HEAD
  when left out) to the head, read in the checkout.
- Counts every readable `review/report/v1` of a range in the board or its
  mounts, committed or not.
- A report covers each commit its range contains, and each commit whose
  patch id it lists when every id it lists is among the checked commits'.
  A merge or an empty commit is covered only by a range.
- A report asking for changes, or with a high finding, a finding with no
  severity or one Board does not know, covers nothing alone. A chain of
  reports linked by `follows` whose last report approves the head with no
  such finding covers every range in the chain. A mounted report's `follows`
  names a report in its own board, so the chain goes on at that path under
  the same mount, never at the root board's report of the same path.
- Git reads a report's range only when it ends at a checked commit, its
  patch ids name one, or it is in such a chain.
- Returns the head, the merge base, the number of commits and the reports
  that cover them, or fails with `review::head::uncovered`, naming the
  first uncovered commits and the range still to review,
  `review::range::unknown` or `review::range::unrelated`.

Coverage proves that readable reports exist, not that `review.run` wrote
them: anyone who can write to the board can write an approving report.

In a GitHub pull request, HEAD is a merge of the branch into the base, so
check out the full history and pass the branch's base and head:

```yaml
- uses: actions/checkout@v4
  with:
    fetch-depth: 0
- run: >
    board review covered --checkout "$PWD"
    --base "${{ github.event.pull_request.base.sha }}"
    --head "${{ github.event.pull_request.head.sha }}"
```

`board review rounds --report /reviews/<id>/report`:

- Walks back from the report by `follows` and gives one round for each
  report, oldest first, such as `round 2, /reviews/fix-sync-2/report
  (changes): 1 closed (reviewer's judgement), 1 still open, 1 new (1 high),
  1 not mentioned`.
- A closure is what the reviewer judged. Nothing verifies it, and a reviewer
  can list a partly fixed finding as fixed.
- `closed`, `open` and `unmentioned` name each earlier finding where it was
  first raised, following `repeats` back. A finding that a report both
  closes and repeats is open. `unmentioned` holds the earlier findings not
  closed so far that the report neither closes nor repeats.
- `unknown` lists the references that name no finding of an earlier round.
  Such a closure closes nothing, and a finding that repeats such a reference
  counts as open.
- Reads reports in the board and its mounts, resolving a mounted report's
  references as `covered` resolves `follows`. At a link to no readable
  report, or back into the chain, it stops, says so in `stopped` and gives
  the rounds it has.
- Fails with `review::report::not_found` when no readable report is at
  `--report`.

## Enabling

`board plugin enable review` installs the types in a board. Then set
`BOARD_REVIEW_AGENT`.

## Tests

`crates/board-cli/tests/built_in_review/review.rs` and its modules run the
`board` binary in process against a board that is its own checkout, with a
stand-in agent script and a stand-in gh, so no test reaches a model or
GitHub.
