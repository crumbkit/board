# review

A Board plugin for code review, built into Board as
`crates/board-plugin-review`. The author of a change writes a brief.
`review.run` gives the brief and the diff to an agent that has not seen the
change, and records what it found as a report. A brief can instead name a
record pinned by its blob, such as a plan, and the agent reviews that record.
`review.post` comments a report on a pull request. `review.covered` checks that a committed report covers a pull
request's commits, so CI can require a review of each pull request, or that
the reports a change attaches cover the commits of the repository it changes.

## Records

`review/brief/v1`, written by the change's author at `/reviews/<id>/brief`:

- `range`: the commits under review as `base..head`, both full commit ids.
  Nothing else is allowed, so a range cannot pass git an option, and every git
  call also puts `--end-of-options` before revisions.
- `subject`: the record under review, as `{"record": <board ref>, "blob":
  <its blob id>}` and no other field. A brief has either `range` or
  `subject`, never both.
- `focus`: what matters and what to check first.
- `questions` (optional): what the author wants answered.
- `follows` (optional): the report this brief continues from.

`review/report/v1`, one review of a range or a subject, at
`/reviews/<id>/report`. It has either `range` and `patch_ids`, or `subject`:

- `range`: the full commit ids reviewed, `base..head`.
- `patch_ids`: the patch id of each commit in the range that has one, oldest
  first. They let the report cover the same commits after a rebase.
  - A patch id is `git diff-tree -p --no-renames --no-ext-diff --no-textconv
    --full-index <commit> | git patch-id --verbatim`, run without global or
    system git config.
  - `--verbatim` keeps whitespace, so a change of indentation alone is a
    different patch.
  - A merge or an empty commit has no patch id.
  - For a binary file git hashes the full blob ids, so two binary changes to
    one path get different ids.
- `subject`: the record reviewed and the blob the review read, copied from
  the brief.
- `findings`: each has `severity` (`high`, `medium` or `low`) and `text`, and
  `file` and `line` when it is about one place.
- `verdict`: `approve`, `changes` or `comment`.
- `by`: the `Actor` who reviewed, `{session, program, person, agent}`.
  `review.run` writes the program its agent command starts, and records the
  `claude` command as `{"program": "claude-code"}`. It leaves `by` out when
  that name is not a slug. Optional.
- `brief`, `cost` (`seconds`, `input_tokens`, `output_tokens`), `source` (a
  URL such as a GitHub review) and `follows`: optional.

## Reviewing a change

A review that belongs to a change also checks the plan's Failure paths,
Consumers and Lifecycle sections against the code, and files each gap as an
ordinary finding; the report's fields do not change. For each Failure paths
row, the reviewer finds the code that leaves the stated state and the
recovery, and files a finding when either is missing or the destructive
step runs before its check. For each Consumers entry, the reviewer runs the
stated search and files a finding for a reader the diff changes that the
list omits. For a `changes/lifecycle/v1` record, the reviewer checks that
every transition in the table has one owner in the code, that no `_ =>` arm
covers a state enum the record names, that a test exists for each crash
point, and that the landed `doc` matches the record.

## The agent

`review.run` starts the argv in `BOARD_REVIEW_AGENT`, a JSON array of strings
the user sets. The first string names the program and must not be empty; an
argument may be empty:

```sh
export BOARD_REVIEW_AGENT='["claude", "-p", "--output-format", "json", "--setting-sources", "user", "--tools", "", "--strict-mcp-config"]'
```

- The command never comes from a board's tree. A pull request can change the
  tree, and it must not choose what runs on the reviewer's machine.
- No shell parses the command. It runs in an empty temporary directory, reads
  the prompt on stdin and prints its answer on stdout.
- The agent's prompt goes to its model provider. That includes the diff, and
  for a subject brief the whole record. A brief can name any file in the
  board, so keep secrets out of board files.
- The diff, the record and the brief are untrusted, so run the agent with no
  tools, MCP servers or project settings. In the example, `--tools ""` loads
  no built-in tools, `--strict-mcp-config` loads no MCP servers, and
  `--setting-sources user` skips the project's settings. A verdict is no
  stronger than the agent's resistance to text in the diff.
- The answer must end with a JSON object holding `verdict` and `findings`.
- When the output is the JSON envelope of `claude -p --output-format json`,
  `review.run` reads the answer from `result` and the tokens from `usage`.

Sign-in is broken. The example agent currently exits with "Not logged in",
and `review.run` then fails with `review::agent::failed`. The cause is not
yet known, and the launch is kept as it was until a fix is chosen. Until then, write a report by hand or with a
subagent, and commit it.

## Capabilities

`board review run --brief /reviews/<id>/brief`:

- Reads the brief from the board's own tree.
- Resolves the brief's range with git, and replaces the base with the merge
  base of the base and the head, so commits the base gained after the branch
  point do not show as reverts.
- For a subject, reads the record through Board, and fails with
  `review::subject::moved` when its current blob is not the pinned one, or
  `review::subject::not_found` when nothing is there. Write a new brief that
  pins the current blob to review the new version.
- Starts the agent with a prompt holding the brief and the diff, or for a
  subject the record's bytes and the references it makes. It has 30
  minutes, and sees `ANTHROPIC_API_KEY` and `CLAUDE_CODE_OAUTH_TOKEN` when Board
  has them.
- Tells the agent that it has no tools, so the diff or record is all it has.
- Stops the agent, with every process it started, when it exits, after 29
  minutes with `review::agent::timeout`, or when Board gets SIGTERM, SIGINT
  or SIGHUP.
- Runs git without the model credentials, and without the user's or the
  system's git config.
- Writes the report at `/reviews/<id>/report` with `board put`, and returns
  its path, the range or the subject, the verdict and the number of findings.
  A subject report holds the brief's `subject` and no range.
- Fails with `review::report::exists` when the review already has a report;
  write a new brief whose `follows` names it.
- Fails with `review::brief::not_found`, `review::agent::not_set`,
  `review::agent::invalid`, `review::range::unknown`,
  `review::agent::not_started`, `review::agent::failed` (with the exit code
  and the ends of stdout and stderr), `review::agent::timeout` or
  `review::agent::bad_output`.

`board review post --report /reviews/<id>/report --pr <url>`:

- `--pr` is the pull request's full URL, `https://github.com/<owner>/<repo>/pull/<n>`.
- Reads the report from the board's own tree. A report that is not there,
  or that its schema refuses, fails with `review::report::not_found` before
  gh runs.
- Skips a report whose `source` is set, without posting, and
  returns that URL as `comment` with `posted: false`. A posted report, or
  one recorded from a GitHub review, has one. A report is posted once, to
  the pull request its `source` names.
- Builds the comment from the report: the verdict, `by`, the range or the
  subject's record and blob, each finding with its severity, file and line,
  and the report it follows. A footer names the report and the pull request.
  Every `@` is followed by a zero-width joiner, so text an agent wrote from an
  untrusted diff mentions no one.
- Has `boundary.check` in the personal board check the comment, as the
  part `comment.body` of the action `github.comment` to
  `github:<owner>/<repo>` in lower case, the action and part the github
  plugin's `comment` uses, so a boundary that lists `github.*` checks it.
  A comment the boundary refuses
  fails with `review::boundary::refused`, which carries the boundary's
  message, fields and hint, with its code in `fields.code`, and gh does not
  run. A personal board that is not named, or that does not enable the
  boundary plugin, fails with `review::board::refused`. The boundary's
  judged rules read `BOARD_RULES_AGENT`, `ANTHROPIC_API_KEY` and
  `CLAUDE_CODE_OAUTH_TOKEN` when Board has them.
- Runs `gh pr comment <url> --body-file -` with the comment on
  stdin, then sets the report's `source` to the URL gh printed, and returns
  it as `comment` with `posted: true`. gh reads its login from its own
  config, or `GH_TOKEN`, `GITHUB_TOKEN` or `GH_CONFIG_DIR` when Board has
  them. Commit the report afterwards; `review.covered` skips a commit that
  only sets, changes or removes a report's `source`. Last, it records the
  comment's URL on the crossing with `boundary.record`.
- Fails with `review::gh::failed` when gh cannot start, runs past 40
  seconds, exits non-zero, or prints something other than a comment URL on
  the pull request. The message carries gh's stderr. The report is
  unchanged. gh may still have posted the comment, so check the pull
  request for it before posting again.
- If gh posted but the report could not be written, posting again posts a
  second comment.

`board review covered [--base <commit>] [--head <commit>] [--change <path>]`:

- Checks each commit from the merge base of `--base` and the head to the head.
  `--base` is required without `--change`, so CI cannot check the tip alone.
  With `--change` it defaults to the branch the change's mount follows. The
  head is HEAD by default.
- A commit that only adds briefs and reports, or only sets, changes or
  removes a report's `source`, needs no report, so committing one leaves the
  head covered. Each added file must be a `review/brief/v1` at
  `reviews/<id>/brief.json` or a `review/report/v1` at
  `reviews/<id>/report.json`. A merge, a commit that adds any other file,
  changes any other field or deletes a file always needs one.
- A report with the verdict `changes` never covers, and a subject report
  reviews a record, so it never covers a commit.
- Another report covers each commit its range contains, and each commit whose
  patch id it lists, as after a rebase. A merge or an empty commit has no
  patch id, so only a range that contains it covers it. Several reports may
  together cover the commits.
- A report covers by patch id only when every patch id it lists belongs to a
  commit in the range. A review of two commits, where the second undoes part
  of the first, then does not cover the first alone. This refines
  plan/review.md.
- Without `--change`, only reports committed at HEAD in the board's own tree
  count. A report changed on disk, or reached through a mount, is ignored.
- With `--change`, such as `--change /changes/fix-sync`, the call checks the
  `changes/change/v1` or `changes/change/v2` there, as a personal board
  checks a mounted repository.
  - Only the reports the change's plans attach in `records` count, read as Board
    reads them, committed or not. A report attached twice counts once. A
    report need not be at `/reviews/<id>/report`. The call counts reports
    as the changes plugin's `review-covered` land check does, through the
    same code: a report asking for changes never covers, and neither does
    one with a critical or high finding, a finding with no severity, or a
    severity Board does not know. The earlier `review.covered` skipped a
    finding with no severity; it now blocks.
    A chain of reports linked by `follows` whose last report approves
    the head with no such finding covers every range in the chain. The
    review gate also needs a report whose range ends at the change's head;
    this call instead needs every commit from the merge base to the head
    covered. When a commit is uncovered, the refusal names the range still
    to review, counts the reports that ask for changes, and then the others
    that hold a blocking finding.
  - A commit no report covers still passes when the review gate's rules
    admit it: a fix commit that an attached `changes/fix/v1` names whose
    report has only low findings, a clean merge of the branch the mount
    follows, or a commit that edits only the paths
    `/rules/{repo}/record-paths` lists or the lifecycle record's Markdown
    doc. A fix commit counts only on the first-parent chain after the head
    of the report its fix record answers, and only before the first commit
    that a report with a critical, high or medium finding (or a finding with
    no severity) reviews. A report of that kind at the same head as the
    answered report ends the fix round at once, so every commit after it
    needs a report of its own. The output lists each such commit in
    `allowed`, with `by` saying which rule admitted it.
  - With `--change` the call trusts the board's working tree, as the gate
    does, so CI keeps calling it without `--change`.
  - The commits are read from the clone that the change's `mount`, such as
    `/repos/<name>`, reads its pinned commit from. Fetch the commits there.
  - No commit is skipped as review-only, since the reports live in the board,
    not in the mounted repository.
  - The head is the change's `head`, unless `--head` names another.
  - Fails with `review::change::not_found` when no readable change is at the
    path, `review::change::no_head` when neither the change nor `--head`
    names a head, and `review::mount::not_found` when the change's `mount`
    is not a mount's root, such as a path in the board's own tree or a file
    in a mounted repository.
- Returns the head, the merge base, the number of commits skipped and checked,
  and the reports that cover them.
- Fails with `review::head::uncovered`, which lists the first uncovered
  commits, `review::range::unknown` for a commit git cannot resolve, or
  `review::range::unrelated` when the base and head share no commit.

Coverage proves that reports are committed. It does not prove that
`review.run` wrote them: anyone who can add a commit to the pull request,
from a fork too, can commit an approving report, and the workflow that runs
the check is part of the pull request. The check is evidence for the owner,
not a merge gate.

In a GitHub pull request, HEAD is a merge of the branch into the base. Check
out the full history and pass the branch's base and head to the check:

```yaml
- uses: actions/checkout@v4
  with:
    fetch-depth: 0
- run: >
    board review covered --base "${{ github.event.pull_request.base.sha }}"
    --head "${{ github.event.pull_request.head.sha }}"
```

## Enabling

`board plugin enable review` installs the types in a board. Then set
`BOARD_REVIEW_AGENT`. The types stay at v1 and change in place while the
plugin has one user; after such a change, run `board plugin enable review`
again. Remove an installed copy of the former Python plugin from
`${XDG_DATA_HOME:-$HOME/.local/share}/board/plugins/review`, or Board refuses
both with `board::plugin::duplicate`.

## Tests

`crates/board-cli/src/tests/built_in/review.rs` and its modules run the
`board` binary in process against a board in a git repository. They are the
former pytest suite: briefs, runs, subjects, posting and coverage, including
coverage of a change's mounted repository. They start a stand-in agent
script, never a model, and a stand-in gh, never GitHub. The crate's own
tests check that the committed schemas are what the record structs generate,
which are the bytes the Python plugin shipped. No test signs in to a model.
