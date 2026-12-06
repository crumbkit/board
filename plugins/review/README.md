# review

A Board plugin for code review, shipped as this folder: `plugin.json`, the
two record schemas under `types/`, and `main.star`, the Starlark code of its
three capabilities. The author of a change writes a brief. `review.run`
gives the brief and the diff to an agent that has not seen the change, and
records what it found as a report. A brief can instead name a record pinned
by its blob, such as a plan, and the agent reviews that record.
`review.post` comments a report on a pull request. `review.covered` checks
that reports cover a range of commits; it is evidence for an audit or a
workflow step, and no gate reads it.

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
  `file` and `line` when it is about one place.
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
  with `expect: none`.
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
  finding and the report it follows. Every `@` is followed by a zero-width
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

## Enabling

`board plugin enable review` installs the types in a board. Then set
`BOARD_REVIEW_AGENT`.

## Tests

`crates/board-cli/src/tests/built_in/review.rs` and its modules run the
`board` binary in process against a board that is its own checkout, with a
stand-in agent script and a stand-in gh, so no test reaches a model or
GitHub.
