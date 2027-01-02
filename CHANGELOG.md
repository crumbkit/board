# Changelog

## 0.11.0 (2027-01-02)

### Breaking

- The unused built-in `ask` and `lead` plugins are removed (#828).

### Other changes

- The local search index moves to version 48 (#831), adding a covering
  `refs_target` index on `refs (target)` so reverse-reference queries no
  longer scan the full `refs` table. The first command on each board rebuilds
  the index once.
- `board projects list` projects only required fields and batches incoming
  referrer reads so large boards with mounted repositories stay well under
  the 32 MiB Starlark host-data limit (#830), and accepts optional `--local`
  and `--board <mount>` scope filters (#833).
- `board sync` no longer writes `board/conflict/v1` receipts when a mount
  pointer's ancestry is transiently unknown (`PinBasis::Unknown`), prunes
  superseded and stale conflict receipts during sync, and `board conflicts
  list` / `board conflicts clear` inspect and clear remaining receipts (#832).
- Opening a board ignores unknown top-level fields in `.board/board.json`
  with a warning for forward compatibility (#826).
- Internal test suite cleanup with no change in behaviour (#827, #829).

## 0.10.0 (2027-01-01)

### Other changes

- Mounted repositories can share plugins: a board lists plugin folders inside
  its mounted repositories under `plugin_paths` in its own
  `.board/board.json`, and the plugins it enables from those folders load
  (#822). A board's own plugins take precedence over the user's, then mounted
  ones, then built-in ones. Board reads mounted plugins from the pinned
  commit, under the same limits as a board's own plugins.
- `workflow.resolve` ignores test records under `/evals/` and prefers
  workflows under `/workflows/`, and `board.locate` reports a mounted
  repository's commit (#819).
- Internal cleanup with no change in behaviour (#821, #823, #824): one
  gitleaks scanner instead of two, leftover code removed, and 12 crates merged
  into 10.

## 0.9.0 (2027-01-01)

### Breaking

- Seven old record types that no board uses are removed (#817):
  `rules/report/v1`, `rules/report/v2`, `controls/control/v1`,
  `controls/source/v1`, `changes/change/v1`, `github/pull/v1` and
  `github/issue/v1`. The types still in use stay the same.

### Other changes

- The local search index moves to version 47 (#816), so the first command on
  each board rebuilds it once.
- When `git fsmonitor--daemon` is running, repeat reads skip walking the
  working tree (#816). On a 78,000-file board five common reads take
  56–101 ms, 4.3× to 7.4× faster than 0.7.0. Without the daemon, Board reads
  as before.
- `board runs record` and `board evals new` each write a valid run or eval
  record in one command (#815).
- Done and dropped changes no longer count as stalled approvals (#818).

## 0.8.0 (2027-01-01)

### Breaking

- `board self *` (`self usage`, `self runs`, `self figures`) is removed with
  the move to `crumbkit 0.12.0` (#812). Board still writes its usage log to
  `$XDG_STATE_HOME/board/usage.jsonl`; inspect that file directly with `jq`.
- Push-based compliance scaffolding (`standards.toml`, `repo-standards.toml`,
  `standards/`, `bin/gate-results`) and its CI compliance/file-size gates are
  removed (#811, #812). Audit repositories with pull-based `trew` instead.
- `board-cli/docs/commands.md` and the `released/` schema snapshots are
  removed (#812); use `board commands list` and `board schemas show` instead.

### Other changes

- Upgrading from `0.7.0` keeps `INDEX_VERSION = 46` and needs no index
  rebuild. Adopt `under` in `.board/board.json`'s `types`, `skill`/`overrides`
  on `workflow/workflow/v1`, or `overrides`/`waive` on `rules/rule/v2` only
  once every machine sharing that board runs `0.8.0`.
- First-class user-global and board-local Starlark plugins (#809): plugins in
  `~/.config/board/plugins/<name>/` (or `$BOARD_PLUGINS_DIR`) and
  `/plugins/<name>/` run as top-level `board <plugin> <capability>` commands
  with precedence `board-local > user-global > built-in`. Minimal `plugin.json`
  manifests may omit `version`, `description`, `inputSchema`, and
  `outputSchema`; board-local plugins cannot declare external `programs`.
- Mount discovery (#813): `types` items in `.board/board.json` accept an
  optional `under` glob (such as `"/repos/*"`) to type existing Markdown and
  JSON files inside mounted repositories without modifying them, falling back
  to the root board's schemas during `board check`.
- Skill-pointing workflows and 3-layer overlays (#813): `workflow/workflow/v1`
  supports top-level or per-step `skill` paths (with `actor` defaulting to
  `agent`), `overrides`, and `default`; `board workflow resolve --for <path>`
  resolves `personal-overlay > personal > repo > default`; `--workflow` is
  optional on `board workflow start`.
- Rule overrides and waivers (#813): `rules/rule/v2` supports `overrides` and
  `waive: true` so a personal board can replace or waive rules in mounted
  repositories in `board rules for-path`.
- Warm live-board reads are up to `1.75×` faster (#807) via `MOUNTS` `CROSS
  JOIN`, lazy warm worktree loading, `search` SQL pushdown, skipping
  `.git/index` in `Board::open`, and scoped/projected `board.records` queries.

## 0.7.0 (2027-01-01)

Changes that can break an existing use:

- Board runs only Starlark plugins, built in or held in a board under
  `/plugins/<name>/`, and no longer starts plugin programs installed under
  `~/.local/share/board/plugins`. Rewrite such a plugin in Starlark under the
  board's `/plugins/<name>/` and run it with `board plugin run`.
- `board put` no longer files or updates a `/tasks/board-*.md` task when it
  writes a record with a warning. It still writes the record and prints each
  warning, and a warning in its `--json` report has no `task` field.
- `board put` no longer scans what it writes for credentials, except a file
  it uploads to a configured store. `board sync` scans each commit it is
  about to push with gitleaks, and pushes nothing when it finds a credential
  or cannot finish the scan.
- Board runs plugins on upstream Starlark 0.14.3, which has no cap on a
  call's heap, so `board::plugin::run_memory` is gone. Plugin code that
  builds a huge value can exhaust memory and end the command that runs it.

Other changes:

- The push that `board sync` makes no longer pushes tags or recurses into
  submodules, and uses `--force-with-lease` so that it refuses to push over
  a remote branch that moved after the fetch.
- New releases no longer include a build for Intel Macs.
- Text tables, such as `self runs list --long`, leave out a column that is
  empty in every row. `--fields` and `--json` still show it.

## 0.6.0 (2026-12-28)

Changes that can break an existing use:

- `journeys run` gives each `{name}` value to bash as one word and never
  splits it. A command that opens a heredoc and holds a `{name}` is blocked;
  give the value with `printf`.
- `plans ask` refuses `--blocked_work` without `--blocks`. Name the waiting
  change or task with `--blocks`.
- Board's own lists, such as `ls`, `check` and `query`, print 20 rows of
  text by default. `--all` prints every row, and their JSON is unchanged.
- `board check` fails on a Markdown file in which a line outside a fenced
  code block opens with a git conflict marker.

Other changes:

- Upgrading: computers that share a board need not upgrade together, and
  each board's index is rebuilt once. Adopt `board/config/v3` only once
  everyone who shares the board has 0.6.0, because older releases refuse it.
- A `board/config/v3` may hold `leave_out`, a list of codes and paths whose
  degraded entries `board check` leaves out. `--left-out` names those
  entries.
- `plans ask --needed_by <UTC time>` records when an answer stops helping,
  in a `plans/needed-by/v1` record beside the question. `plans open` and
  `plans waiting` list such questions first, nearest time first.
- A new `ask` plugin ships the `/ask` skill, which puts the owner's open
  questions to them and records the answers. It needs the plans and workflow
  plugins and `jq`.
- `board plugin list` gives the number of commands each plugin offers.
- More failures carry the values their messages print in `fields`, and five
  hints no longer spell out a `board` command.
- `--wait` also takes forms such as `1h 30m`, `2 minutes` and `0`.
- `board self runs list -h` and `self runs export -h` give examples of
  `--since` and `--after`.
- The example pre-push hook checks a push of more than 16 MiB in parts, and
  needs `pre-push-check` and `boundary-json` beside it. The example gh
  wrapper needs `boundary-json` beside it.
- The `board-handoff` mod 0.1.12 names the account's email and plan beside
  each seven-day usage figure.
- The `board-runs` mod 0.1.8 writes no decision for a `gh pr create` marked
  `BOARD_THROWAWAY=1`.
- The `board-handoff` and `board-artifacts` mods treat an empty
  `CLAUDE_CONFIG_DIR` as unset.
- The review skill stores briefs and reports with `board put --strict`, and
  the evals skill pilots every case before an eval's full arms.
- The evals skill limits a harness to 600 lines of non-test code and has it
  use the board's shared stand-ins.
- docs/guide/check-in-ci.md gives a GitHub Actions workflow that runs `board
  check /decisions` on each pull request.

## 0.5.0 (2026-12-26)

- Upgrading: install this release on every computer that shares a board at
  the same time, then raise that board's `min_board` to 0.5.0:

  ```bash
  board -C <board> get /.board/board | jq '.min_board.version = "0.5.0"' | board -C <board> put /.board/board && board -C <board> sync
  ```

  An older Board does not show the questions, answers and approvals that
  0.5.0 writes. Once its copy of the board holds the raise, it refuses every
  write and every sync, and names the release to install.
- `board check` no longer runs the checks of installed plugins. Run
  `board plugin findings` to run them; `board check` then lists what that
  run kept.
- `plans decide` writes each new decision as a Markdown file,
  `/decisions/<id>.md`. A script that reads only `.json` decisions should
  search by type or read each decision with `board get --json`.
- `board call` and plugin words such as `board tasks available` print text
  at a terminal. Through a pipe they print the same JSON as before.
- `plans ask --role` records the asker's role, and `plans answer --given_as`
  records whether the owner picked an option or wrote their own words.
- A `plans/asked-elsewhere/v1` record leaves another lead's mounts out of
  `plans open` and `plans waiting`.
- `board search` lists a file once when two boards mount the same clone.
- `board sync` fetches a mounted clone that lacks the commit its mount pin
  names.
- `board init --personal` also enables the projects plugin, and the hint of
  a task without a context names the next command to run.
- `journeys run --secret name=value` fills `{name}` like `--var` and saves
  only the name.
- Each journeys `json:` and `keep:` line checks the command it follows.
- The first command that builds a large board's index from nothing says so.
- A development or test build names no commit in `board --version` unless
  `BOARD_BUILD_COMMIT` gives one. Release builds print the version as before.

## 0.4.3 (2026-12-25)

- An agent name can no longer be blank, start or end with a space, or
  contain invisible characters.
- `board commands list` says that `board call` runs a program, the one a
  plugin's manifest names.
- `board check` counts a mounted board's file whose path is too long under
  the mount point's folder, and says why the path is malformed.
- `plans decide` now names the calling session also when `--person` or
  `--agent` is given without `--session`.
- The `board-runs` Claude Code mod no longer writes a run each time a
  subagent stops or a task is completed. It counts stops locally and writes
  one run per board, machine and day.
- `journeys tree` skips a run result that has no outcome or no case, and no
  longer fails for the whole app.
- `journeys tree` gives one node, holding both journeys, for a steps record
  that two journeys reach by different routes under one parent.
- The boundary plugin's example pre-push hook no longer quotes a match when
  it refuses a push; it names where each match is. Replace an installed
  copy of the hook with the new example to get this.
- `journeys check` reports, and `journeys run` refuses, a shot name that is
  not a plain word and a step heading that cannot name a step. A `--var`
  value that makes a bad shot name now blocks only that step.
- Journey output patterns match the command's stdout lines and then its
  stderr lines, so output with no final newline no longer joins two lines.
- A journey step whose shell stops before its first command, or that Board
  cannot run, is blocked with the cause.
- Board decodes escaped text when it scans a write and masks output for
  credentials. A line that is still escaped after that is refused on a
  write and withheld from output.

## 0.4.2 (2026-12-24)

- One approval question can now approve several journey pins: it names
  each as `<pin> at blob <blob>`, and the approver's one approve answer
  approves each pin it names. A pin in the question's refs whose blob the
  text does not name stays unapproved. Questions filed by earlier versions
  keep their state.
- `journeys.affected --approver` also gives `approval`, the text and refs a
  merge question adds so that the approver's approve answer re-approves
  each approved journey the change edits. It names the newest pin taken
  from each journey as it is now; when a journey has none, `missing` gives
  the commands that run and pin it.
- `plans sweep` keeps a question whose blocked change or task is still
  open, even when every session that asked it is archived. Such a question
  used to be withdrawn as `archived`.
- `board put --as-is` refused with `board::put::unchecked` now says why:
  the path is under `.board/`, the put is strict, or the board's `refuse`
  list names the code for that path.
- The lint plugin has a second lint, `lint.root-files`. It takes `allow`, a
  list of file names, and finds each file directly at the board root whose
  name the list does not name, such as a scratch file left there. A board
  turns it on with a `lint/lint/v1` record that names it.
- A plugin run that only evaluated, under a timeout that makes its
  evaluation deadline equal its ceiling, is now always refused for the
  deadline. It was sometimes refused for the ceiling when the thread
  paused while Board read the clock.
- Two puts of the same large or binary file at once no longer leave its
  stored attachment corrupt. A killed upload leaves the stored bytes
  complete or absent.
- A new plugin, `lead`, ships the `lead` skill, which leads one context (a
  board, a project, a repository or any other record), gives each step of
  its work to whoever acts on it, records choices and questions, and hands
  off at the context. It needs the tasks, plans, handoff and workflow
  plugins, and adds no command. A skills directory that already holds a
  folder named `lead` without Board's `.board-skill` marker, such as a
  home's own lead skill, makes `board skills install` refuse every skill
  with `board::skills::not_board`. To get past it, rename that folder, or
  run `board skills install --force`, which moves it to
  `<dir>/.board-backups/lead-<time>` and installs Board's copy.
- Board's credential scan also reads each double-quoted string in a
  written file decoded: escaped newlines, tabs, returns, backspaces,
  form feeds and control characters read as spaces, and escaped
  backslashes, quotes, slashes and `\u` escapes read as the characters
  they stand for. A write whose decoded text holds a credential is
  refused. When the masker finds a credential in a decoded string, a
  refusal, warning or failed command's output shows that whole string as
  `*`. Each line of such output that holds a backslash is also read with
  its escapes decoded, and a line that holds a credential there is
  replaced whole by `(this line is withheld because it holds a
  credential)`.
- The reason the index stores for a record that fails its schema holds
  at most 200 characters. A longer message gives its first fault whole,
  or that fault with its value given only by type and size, such as
  `a string of 180 bytes`, or only its place, or only how many faults
  there are. Each board rebuilds its index once, on the first command
  after the upgrade.

## 0.4.1 (2026-12-24)

- README.md and docs/guide/getting-started.md say what Board is for,
  install Board with Homebrew on macOS and Linux, and start with one
  decision that `board check` reports when the file it refers to is
  deleted. The pages no longer name the dmg, because none is published; a
  dmg you already have still installs Board.
- A run that finds another process writing to the index of a board whose
  git index tracks 48,000 files or more now waits up to 90 s for the
  index's write lock and answers from the index file. It used to wait 5 s
  and then index the whole board again in memory, which took about a minute
  and 2 GB on such a board. A smaller board still waits 5 s. When the 90 s
  run out, the run falls back to memory as before, with the same note.
- Board's usage-log line records `lock_ms`, the time a run waited for the
  index's write lock, and `facts.labels.index_fallback`, which names why the
  run used an index in memory: `busy`, `no_cache` or `unusable`.

## 0.4.0 (2026-12-23)

- `BOARD_USAGE_LOG=off` now turns Board's usage log off. It takes the
  values `CRUMBKIT_USAGE_LOG` took before: any non-empty value other than
  `1`, `on`, `true` or `yes`, in any letter case. `CRUMBKIT_USAGE_LOG` no longer turns it off,
  so a user who set it gets the log back on upgrade until they set
  `BOARD_USAGE_LOG` too. Process plugins see `BOARD_USAGE_LOG` in its
  place, and every variable Board inherited whose name has the shape of
  a tool's usage-log switch, such as `TREW_USAGE_LOG`, without the
  capability's `env` naming it, so a plugin that is a tool of its own
  reads its own variable.
- `board self usage`, `board self figures list`, `board self runs list`
  and `board self runs export` read Board's usage log back: the patterns
  where callers waste effort, each command's figures, each run grouped by
  session, and every stored record. They run in any directory, and the
  help of `self usage` names the log's file and `BOARD_USAGE_LOG`.
- `board schemas show` rows gain `full_schema`, as crumbkit's `schemas show`
  row does since crumbkit 0.6.17.
- `board get` answers a path that ends in `.json` when nothing is there but the
  record without `.json` is, and names the record by its logical path. An
  entry at the exact path still wins, and `ls`, `log` and `rm` still refuse
  such a path. A plugin's `board.get` still finds nothing at such a path, so
  `plans ask --refs <path>.json` still stores the path without `.json`.
- `board read`, `board cat` and `board show` are refused with "did you mean
  `get`?", as are `list` (`ls`), `write` (`put`), `delete` and `remove`
  (`rm`). They are not aliases and still run nothing.
- A call of a capability that the former plugin names `changes` and `github`
  offered before 0.2.0 and that the `workflow` plugin does not offer, such as
  `github.push`, `github.pr-create`, `github.issue-create`, `github.ref` or
  `changes.round`, is still refused with `board::plugin::no_capability`.
  The message now says the capability was removed in release 0.2.0, and the
  hint says what replaces it: plain `git push`, the forge's own CLI such as
  `gh pr create`, the boundary plugin's example hook and wrapper,
  `board workflow next` with the flags that drop, reopen or link a change,
  `board workflow list`, `board plans ask`, `board put` of a plan, or that
  nothing does. A plugin manifest can list such capabilities in `removed`;
  an entry that names no former name, or a capability the plugin offers, is
  `board::plugin::bad_manifest`.
- `board check --json` adds `folders` to its `summary` when any entry is
  degraded: the count of degraded entries under each top-level folder, such
  as `{"/tasks": 166, "/changes": 78}`, with `/` for files at the root. When
  `--limit` leaves degraded entries out, the text summary line gives the
  same counts in parentheses after the degraded count, such as
  `412 entries checked, 244 degraded (/tasks 166, /changes 78)`, so a long
  list no longer hides which folders it covers.
- The journeys plugin pins a journey's expected results and reports whether
  the approver approved them. `journeys.pin` reads a passing run and gives
  the lines that save it as a `journeys/pin/v1` record, with the journey's
  blob, each used steps record's blob, and each web step's accessibility
  snapshot and screenshot. For a CLI journey whose console blocks lack the
  run's output, it gives the journey's text with that output written in
  first. `journeys.request-approval` files the approval question through
  `plans.ask`. `journeys.status` gives each journey unreviewed,
  awaiting_review, approved, approval_stale or changes_asked; only an
  answer whose `by.person` is the `--approver` approves. `journeys.tidy`
  gives the lines that remove old pins the approver never approved.
  `journeys.run --pin` fails a web step whose snapshot lacks a pinned node
  and marks a screenshot that differs past the pin's threshold "looks
  different" without failing it. `journeys.affected --approver` lists the
  approved journeys a change edits. `run` now records `uses` and each
  command's and step's `ms` in steps.json. The question names the pin's
  blob, and an approval counts only for that blob; a later edit to the pin
  or to a pinned file reads `approval_stale`, and `run --pin` blocks a step
  whose pinned file changed. `record` now puts each step's accessibility
  snapshot in the evidence, as a diff from the step before or whole for a
  failed step, named by the step's new `snapshot` field in steps.json. A
  differing screenshot with no ratio file reads `not measured`, with a note
  that its look was not checked and how to write the file. The plugin now
  needs plans.
- `plans decide` takes `--agent`, and records a decision whose flags name
  only a program and an agent's name, as `plans ask` does. With no session,
  person or agent among its flags, `plans decide` names the session from
  `BOARD_SESSION`, `CLAUDE_CODE_HOST_SESSION_ID` or `CLAUDE_CODE_SESSION_ID`.
  Unlike `plans ask`, it does not read them when `--agent` is given. When
  none is set, the `plans::ask::no_author` and `plans::decide::no_author`
  refusals give the flags to add, such as
  `--program claude-code --agent 'release checker'`.

## 0.3.9 (2026-12-23)

- The index format changes from 39 to 43, so each board builds its index
  again once, on the first command after the upgrade, and that command is
  slow. The repository and its records do not change. Upgrades to 0.3.9
  from 0.3.7 and from 0.3.8 were checked: on a board whose index each of
  those releases wrote, 0.3.9 built a format-43 index, removed the old one,
  read the notes and tasks the older release wrote, wrote a new note, and
  `board check` reported nothing degraded.
- A journey's `see:` line now matches a page name that holds a colon or
  an apostrophe. Playwright writes such snapshot entries in single quotes,
  and the check now reads them as plain text.
- `board foreign add` and `board.foreign` take a mounted repository, such
  as `/repos/<name>`, as a target, so `tasks add --context /repos/<name>`
  writes its task. The ref keeps the blob of the mount's pointer record, so
  it reads `changed` after each `board mount update`, which fails no
  command. A Board release before this one reads such a ref as `missing`,
  and its `board foreign list` exits 1, until it is upgraded. Any other
  folder is still `board::foreign::folder`, whose message now names
  mounted repositories and whose hint names the mount a folder is in.
- `board put` writes valid JSON with no `$type`, an array or a scalar
  included, in canonical form with one `board::put::invalid` warning and no
  task. Before, an array or a scalar was refused, and an object with no
  `$type` also filed a task at `/tasks/board-put-invalid-untyped.md`, which
  a board can now close. `--strict`, a batch line's `"strict": true` and a
  `refuse` entry for `board::put::invalid` still refuse such input, so a
  script that relied on the refusal of an array can pass `--strict`.
- `board put <path> --as-is` stores stdin's bytes unchanged at
  `<path>.json`, for a data file that is not a record: no parse, no dropped
  field, no re-sorted key and no task, and one `board::put::unchecked`
  warning. Bytes that are not JSON make `board check` report the file
  degraded, and exit 1, until a put replaces it or `board rm` removes it.
  An object with a `$type` is refused. The credential scan, the lock and the
  size limit still apply, and `.board/` and paths through a mount are
  refused. A board can refuse `--as-is` with a `refuse` entry for
  `board::put::unchecked`.
- The `board-handoff` mod, at 0.1.10, no longer tells a session to hand off
  for its context when the session's id names a file in
  `board-handoff/compacts/` under the account's Claude config directory.
  Such a session, one that runs through compaction, is still told to hand
  off for the account's seven-day usage. `/handoff-compacts` writes the file
  for the session it runs in.
- Board deletes a mount's or the working tree's old decision when it keeps
  a new one. Each mount move and each upgrade used to leave the old set of
  decided rows in the index until a prune, and one mount of the owner's
  board had 16 of them. A run that keeps a new set now deletes every older
  set for the same mount or working tree except the one written just
  before, in the same transaction. Two are kept because `--checkout` runs
  and plain runs read a mount at different commits, and an old and a new
  build alternate during an upgrade. Agents' SQL sees a new `sets` table.
- No command runs a whole prune any more. A prune used to run inside
  whichever writing command found the index doubled in size, and a forced
  prune of the owner's index took 35 s. Now each writing run takes one
  limited step of a prune under way, and the next writing run carries on
  from where it stopped. On a copy of the owner's index a step took a
  median of 148 ms.
- The runs mod for Claude Code, `board-runs` 0.1.5, writes a pull request's
  decision only on a board that mounts its repository. The session's board
  takes it when it mounts the repository. Otherwise the mod reads the boards
  that Board's `config.json` lists and every board they mount, to any depth,
  and exactly one of them that enables the plans plugin must mount it. When
  none does, when several do, or when the lookup fails, it writes nothing and
  the transcript says so. When several boards mount it or the lookup fails,
  the agent is also told, with the `plans decide` command that records the
  decision. Before, such a decision went to the session's board,
  and the first of several boards took it. A clone of a fork no longer stands
  for the original repository. Each `git`, `board` and `gh` call of the lookup
  and of the plans check has 5 seconds. Only a URL alone on a line of the
  output, of a pull request created after the command began, counts.
  `gh pr create` inside a command substitution or after `if`, `then` or `env`
  counts, and `--web` opens nothing. New runs no longer hold a `summary`, and
  old runs keep theirs.
- Board again maps at most 1 GiB of its index into memory and keeps
  SQLite's default page cache, undoing the 8 GiB map, the 64 MiB page cache
  and the `LIBSQLITE3_FLAGS` build setting that 0.3.8 added. A measurement
  found no CPU saving from them.
- When the call's ceiling stops a program that a Starlark plugin runs, the
  call now ends with `board::plugin::run_deadline` and writes nothing, as
  docs/plugins/starlark.md says. This holds for `board.run` and for each
  program `board.run_each` runs. Before, a program with no declared
  `timeout`, or one longer than the time left, could hand
  `board::plugin::program_timeout` back to the plugin's code, which could
  carry on past the ceiling. A program stopped by its own shorter `timeout`
  still returns `program_timeout`. A plugin that needs to carry on after a
  slow program declares a program `timeout` shorter than the ceiling, or
  raises its capability's `timeout`.
- After an upgrade from 0.3.7 or earlier, `board check` no longer reports a
  plugin manifest that leaves `run` out as degraded when it had judged that
  manifest before the upgrade. 0.3.8 accepted such a manifest but kept the
  old answer from the index.
- `board check` and `board put` accept a plugin manifest that leaves `run`
  out only when its `name` is one of the plugins built into that Board.
  Every other manifest with no `run` gets `board::plugin::bad_manifest`, as
  in 0.3.7: `check` reports it degraded, and `put` warns or, when its puts
  are strict, refuses it. So does one that ships a type under a former name,
  which only a built-in plugin may do.
  The message says to name the program Board starts for the plugin in
  `run`.
  An index that an earlier build wrote no longer calls such a manifest
  valid, because each board builds its index again.
- `board sync` and each command that fetches no longer leave a stale
  `objects/maintenance.lock` in a clone, which stopped git's automatic
  maintenance so that loose objects piled up. Board turns off the
  maintenance that `git fetch` starts, runs it in its own process group
  after a successful fetch, and waits for it at most 5 seconds. git's check
  of fetched objects now stops only at branches and remote-tracking refs.
- A plugin's `board.records(type, under)` reads only the rows under the
  folder it names, so autosync's lookup of the open tasks under `/tasks` no
  longer comes near the 5-second limit on a plugin query.
- `board tasks sync` syncs its notes repositories at the same time and then
  moves each mount in turn, and it does not fetch a clone again when that
  clone was fetched under 30 seconds ago and has nothing to push. Its output
  gains `fresh`, the repositories it did not fetch again.
- `board sync --unless-fetched-within <seconds>` skips the fetch when the
  clone was fetched less than that ago, the fetch named the remote-tracking
  commit and nothing is left to do. A sync refused as rewound is refused
  again inside the window.
- Starlark plugins gain `board.run_each(program, inputs)`, which runs a
  declared program once per dict of placeholders, up to 8 at a time, and
  returns the `(out, error)` pairs in input order.

## 0.3.8 (2026-12-22)

- A mounted repository that holds nothing under `.board/` is no board, so
  `board check` no longer reports its JSON and Markdown files as degraded
  for a repeated key, a type it has no schema for or a link to nothing, and
  its files with a `$type` are no longer in the `records` view. `board refs`
  still lists its links, and `check` still reports a mount, a symlink, a
  submodule or a file it cannot read there.
- `board check` and `board put` accept a plugin manifest that leaves `run`
  out, as the manifest of each plugin built into Board does. One with an
  empty `run` is still degraded, and installing a plugin still refuses a
  manifest with no `run`.

## 0.3.7 (2026-12-22)

- The built-in `journeys` plugin keeps user journeys as
  `journeys/journey/v1` Markdown records at `/journeys/<app>/<name>.md`, and
  shared step sequences as `journeys/steps/v1`, which a journey includes
  with a `use:` line. `journeys.run` runs a journey's console blocks and
  decides its exit statuses, output patterns, JSON, snapshot and screenshot
  lines into a `steps.json`; `judge` records the agent's verdict on the
  rest; `record` turns runs into the lines of one `board put --batch` for
  the app's suite; `tree` draws an app's journeys by entry point, shared
  steps and shared step headings, with each one's newest result and the
  entry points no journey covers; `check` lints a journey; and `affected`
  lists the journeys a change could affect. It ships the `journeys` skill.
- The workflow plugin records that the owner approved a change to land, as
  `changes/approval/v1` records under the change, and reports each approved
  change as reached, moving or stalled with a cause. `board workflow
  approve`, `withdraw`, `release` and `reopen-approval` write the records;
  `board workflow approved` lists the changes, `--stalled` only the stalled
  ones and `--format markdown` as a backlog. A workflow's optional
  `approval` sets the window of activity and who may release. The plans
  waiting line adds "and N approved changes are stalled" when any are, and
  `plans.waiting` gains `stalled` and `approvals_unreadable`. A withdraw,
  release or reversed approval by someone the workflow does not list as a
  releaser leaves the change stalled as `release_unlisted`, and each
  approval record names the calling session beside `--person` or
  `--agent`.

## 0.3.6 (2026-12-21)

- `cargo xtask lint` fails when production Rust source holds a test branch,
  an indented `#[cfg(..)]` attribute that names `test`, and fails a Starlark
  file over 800 lines, as it fails a Rust file. The twelve test branches
  that production code held are gone, and the review plugin's 820-line
  `main.star` is split into seven files. No command's output changes.
- The board-runs mod takes a pull request's reason and alternatives from the
  command: `BOARD_WHY='<reason>' BOARD_ALTERNATIVE='<alternative>' gh pr
  create …`. In a board that enables the plans plugin, or mounts one that
  does, it refuses `gh pr create` whose reason is missing, empty or only
  spaces, or holds `$` or a backtick outside single quotes, and shows the form
  to use. It writes the whole decision with one `board put --expect none`,
  and when that put is refused it gives the agent the record and the command.
  `gh pr create` inside quoted text, a here-document or a comment no longer
  counts. `--help`, `-h` and `--dry-run` run as before.
- `plans.decisions-without-why` is a read-only lint that lists each decision
  whose `why` is empty or only spaces.
- A built-in plugin call resolves every `get` and `refs` in one view of the
  working tree, so it lists each directory once instead of once for each
  read. `projects.show` and `projects.list` take about 40% less time. A get
  late in a call still reads a record's contents as they are now, but a
  record another session adds after the call listed its directory stays
  unseen until the call drops its snapshots, as after a write, and
  pointers and mounts are followed as the call first read them. A record
  removed since is looked up again and answered as not found, as before.
- A statement typed with `board query`, and a `board search`, may now use
  1 second of the processor time its thread spends, where before it was
  stopped after 1 second of wall-clock time. On a busy machine, time spent
  waiting for a core or the disk no longer counts, so a common word such as
  `plan` is answered late instead of refused. A 5-second wall-clock limit
  still bounds how long it waits. A search's statements share both limits,
  so a search uses 1 second of processor time and waits 5 seconds in all. The `board::query::timeout` refusal says
  which limit was passed, as in "the query used more than 1s of CPU time,
  its CPU limit" or "the query ran longer than 5s of wall-clock time, its
  wall-clock limit". A query a Board command runs for itself keeps its 5
  seconds of wall-clock time.
- `board search` asks the index for one result past its page and no more,
  so the index sorts only that many. A search for a word that most entries
  hold, such as `plan`, takes about 6% less time. Results and their order
  are unchanged.
- Every run of `board` appends one line to a usage log at
  `~/.local/state/board/usage.jsonl` (under `$XDG_STATE_HOME/board/` when
  that is set), as other tools built with crumbkit do. A line holds the
  command's name, the names of the flags typed, the exit code and failure
  code, the time taken, the bytes written to stdout, who called it, and
  keyed hashes of the session and the arguments. It never holds an
  argument's value, a path, a record's content, query text or stdin. Only
  the user's account can read the file, it keeps at most about 10 MB, and
  deleting it is safe. Setting `CRUMBKIT_USAGE_LOG=off` turns it off.
  `board call plans.waiting` and `board plans waiting` both record
  `call plans.waiting`, the second marked `"alias": true`. A Board that a
  process plugin runs writes its own line, which names the outer run as its
  `parent`. Process plugins now also see `XDG_STATE_HOME`, `TRACEPARENT`,
  `TRACESTATE` and `CRUMBKIT_USAGE_LOG` when they are set, and a
  capability's `env` may no longer name them.
- A SIGINT or SIGHUP that was ignored when `board` started stays ignored,
  so `nohup board call` no longer stops Board and its plugin on hangup.

## 0.3.5 (2026-12-21)

- `plans open --by <local_ id>` lists only the open questions that session
  asked or joined, those whose `by` or `also_by` names it, and `total`
  counts only those. It combines with `--context` and `--limit`.
- Board reads a Claude Code session's id outside the desktop app too: when
  neither `BOARD_SESSION` nor `CLAUDE_CODE_HOST_SESSION_ID` holds a valid
  `local_` id, `board.context()` names the session as `local_` and the id in
  `CLAUDE_CODE_SESSION_ID`. Questions, handoffs and workflow notes written
  from the Claude Code CLI now name their session.
- `plans ask` with `--program` or `--agent` and no `--session` or `--person`
  also records the session the environment names, so `open --by` finds the
  question. A session that joins a question this way joins with its session
  too. `plans sweep` still keeps such a question when its filing session is
  archived: an asker that names a program, an agent or a person is never
  withdrawn as archived, even beside a session. A question filed with both
  `--session` and `--agent` is now kept as well.
- The plans skill tells a working session that, when the owner says "ask"
  or "ask your questions", it asks only the questions it filed or joined,
  found with `plans open --by`, while the lead and a standing asker run a
  round over all open questions.

- Autosync syncs a board that sits inside another checkout when that
  checkout's `.gitignore` ignores the board's folder and tracks no file or
  submodule there. It checks the nearest checkout above the board every
  round, before any fetch, and still refuses the board as
  `autosync::board::nested` when the folder is not ignored, when anything
  under it is tracked, when the board lies outside that checkout's work
  tree, or when git fails or exits with a code autosync does not expect.
  The refusal's message says to add the folder to the outer `.gitignore`.
- The launchd agent that `autosync.install` writes appends each round's
  output and errors to `~/.local/state/board/autosync/autosync.log`, made
  under `umask 077` so only the owner can read it. A log past 1 MiB is
  moved to `autosync.log.1` before the next round. When the log cannot be
  made, moved or written, the round still runs and its output goes to
  /dev/null. Run `autosync.install` again to get the logging agent.
- A `review/report/v1` can say what became of earlier findings: a finding
  may have an `id` and may name the earlier finding it `repeats`, and
  `closes` lists the earlier findings the reviewer judged fixed. All three
  are optional, and every report written before stays valid. `review run`
  shows the agent the findings of the report its brief follows, records the
  agent's closures and repeats, and adds `closed`, `repeated` and `dropped`
  to its output. `review post` names both in the comment. The new
  `board review rounds --report <report>` gives a line for each report of a
  `follows` chain: closed in the reviewer's judgement, still open, new by
  severity, and not mentioned. The review plugin is 0.4.0.
- The weekly suite-loop prompt now runs the command that was written into the
  prompt when you set up the schedule. It no longer takes the command or the
  standard from the suite in the board. Each run checks that the suite and
  its standard still match what you read. If either has changed, the run
  stops and opens a task.
- **An upgrade does not change an existing schedule.** For each schedule, run
  the suite-loop skill again, read the suite and agree to it. The skill then
  replaces the prompt.
- The plans mod for Claude Code, `board-plans` 0.11.0, tells the model how
  many questions wait for the owner when that changes, in the sentence
  `plans.waiting` writes, so a session need not run `plans.waiting` to learn
  it. It does so in a session that shows the Waiting button and in a T3
  thread that a person started, where a prompt may wait up to 2 seconds for
  the count, at most once a minute. A `claude -p` run and a T3 thread that
  another agent delegated are told nothing.

## 0.3.4 (2026-12-20)

- The commit message of `board put --batch` says what the batch wrote: the
  path of its only record, file or removal, or else its records counted by
  type, such as `board put --batch (3 tasks/task/v3, 1 files)`. To find
  batch commits in `git log`, search for `put --batch`.
- `plans decide` refuses a decision whose first `--refs` is in another board
  that this board mounts and that enables the plans plugin, with
  `plans::decide::other_board`. That covers a repository the other board
  mounts, also through an alias here. The message names the other board's
  root. The hint gives the command that records the decision there, with the
  first ref as that board spells it, and says that every other path must be
  given as that board spells it or left out. A decision that gives `/` or a
  record of this board first is recorded as before, and so is one about a
  repository this board mounts, or about a board without the plans plugin.
  In a plugin's Starlark, `board.get(path, folder = True)` gives `board`, the
  other board's `root` and the path there.
- The runs mod writes a pull request's decision stub to the board that mounts
  the repository, with the mount in `refs`: the session's own board when it
  does, otherwise the first board mounted there whose `/repos` has it and
  that enables the plans plugin. It compares the owner and name of each
  clone's `origin` with the pull request's. Its note to the agent names that board in the commands that
  read the stub and put it back. A repository no board mounts gets its stub
  in the session's board with no `refs`, as before. The mod is 0.1.3.

## 0.3.3 (2026-12-20)

- The boundary plugin's example pre-push hook no longer reads the added
  lines of a binary file, such as an image, that hold a control byte, so
  a pattern that matches random compressed bytes by chance no longer
  refuses the push. A file is binary when its added lines hold more than
  16 control bytes, those make up more than 1 in 32 of their bytes, and
  more than 1 in 8 of their bytes are not valid UTF-8; git's attributes
  still decide nothing. The hook still reads a binary file's path and its
  added lines that hold no control byte. A text file in UTF-8 is still
  read in full whatever its control bytes, in any language: a list that
  `find -print0` writes, an export with SOH between its fields, a FIX
  log, or a saved man page or terminal log. So is a text file with a few
  stray bytes. A text file in an older encoding, such as Latin-1 or
  Shift JIS, with control bytes on many lines can count as binary. Text
  on a line with a control byte inside a binary file is no longer
  checked, which covers most text such files hold: a SQLite database's
  rows, an image's EXIF fields, a record file padded with NULs, a
  compiled program's strings, a PDF's info dictionary and the file names
  in a zip archive. When the hook cannot tell which files are binary, it
  refuses the push.
- `board search` finds a word of three or more characters faster when at
  most a quarter of the board's records and texts hold it: on a board of
  66,000 entries `board search perf` took 218 ms in place of 297 ms. A new
  trigram index of record bodies, `bodies_fts`, keeps only the entries that
  may hold such a word before any body is read. Results and their order are
  the same. `bodies` gains an `id` column. The index format is 39, so each
  board builds its index again once, and the index file is about a quarter
  larger.

## 0.3.2 (2026-12-19)

- A warm run that finds nothing changed does less work. It reads the
  working tree's mount pointers from a list the index keeps, and reads a
  pointer file again only when its blob changed. It reads each mounted
  repository's config files once per run, however many pointers name it.
  It builds the list of directories the walk saw once, hashes the working
  tree's key as it goes, and frees the walk's large maps on a thread the
  process does not wait for. Every answer is the same. One race differs: a
  pointer file rewritten after the walk saw it, while the index keeps the
  list for the blob the walk saw, gives that blob's mount for this run,
  where it used to give the new one. The next run reads the new one.

- A walk of the working tree computes each entry's logical path on the
  threads that list its directory, so a warm run spends less time on the
  thread that walks. Every answer is the same, and entries are sorted as
  before.

- `tasks.dated` lists the open tasks that today brings, by the person's
  local date: `came_back`, whose defer ended after `--since` and on or
  before today, `due_today` and `overdue`. `--since` is yesterday when left
  out, so only today's returns are listed. A date after today is refused
  with `tasks::dated::since_after_today`, and one that is not a real date
  with `tasks::dated::since_not_a_date`. A task is listed once, and a due
  task is listed while its defer hides it. A moment defer ends on the
  person's local date of it. `unreadable` names the tasks that cannot be
  read, such as one whose due is not a date. The tasks plugin is 0.8.0.

## 0.3.1 (2026-12-19)

- Some command-line refusals give the commands they name as typed steps:
  a refused path, `rm` of a path that ends in `/`, a search that cannot run
  or that runs too long, a plugin alias that two plugins declare or that
  is given no capability, `skills install` over folders that are not
  Board's, and a call with no input that names a plugin the board does not
  enable but another known board does. A JSON failure's `recovery` has kind `run`
  where the refusal named one command. When a refusal offers more than one
  repair, the first is the `recovery`, each other one is in
  `alternatives`, and text prints each on its own `help:` line. Codes,
  messages and exit codes stay the same.

- A sync refuses with `board::path::malformed` when a path it would write names git's directory, such as `.GIT` or `GIT~1`, or leaves the working tree, as a put does. It changes no file, the index or HEAD, and its hint says to remove the path on the remote with git, then sync again. When the remote removes such a path, a sync removes it from git's index only and leaves the file as it is.

- Board uses gix 0.90, which fixes GHSA-q54r-jf2p-rfr2: before 0.90 a
  repository that another user owns could turn off gix's checks for
  `.git` spelled as HFS+ or NTFS open it, such as `.g\u{200c}it` or
  `GIT~1`, through `core.protectHFS` and `core.protectNTFS` in its own
  config. A put still refuses every such spelling whatever the config
  says, and a test now shows this with a config that turns the
  protections off.

- A plugin call that asks `board.refs` many times, such as
  `projects.list`, builds the table of where each reference sits once,
  and reuses it until the call writes or the board moves. It used to build
  the table again for every `board.refs` call. The answers are the same. The
  trace counts each table built as `refs.lookup`.

- Board deletes the index files of an older format, `index-<N>.sqlite` and
  its `-wal` and `-shm` files in `$XDG_CACHE_HOME/board/<root-hash>/`, once
  none of them was written for 7 days, in every board's cache directory. It
  checks when it creates an index file, and at most once a day for each
  board when it reuses one. A Board of an older format whose file was
  deleted rebuilds its index on its next run. Board never deletes a file of
  its own or a newer format while tidying these older files. Board deletes
  the whole cache directory of another board whose recorded root no longer
  exists only when it creates an index file, as before.

- A run builds the ignore rules of a board's working tree once for each
  state of git's index, where it used to build them again for every
  snapshot of the working tree. Building them reads every entry of the
  index, so a command that reads many records, such as `projects.list`, is
  quicker on a board with a large index. A change to the index, such as a
  staged `.gitignore`, still makes the next snapshot build them again, and
  an unstaged edit to a `.gitignore` is still seen at once. An edit to
  `.git/info/exclude` or to the file `core.excludesFile` names, made while
  a command runs, now shows at the next command.

## 0.3.0 (2026-12-19)

- `board plugin run` and `board call` print one warning line for each
  warning that the put of a plugin's writes gave, as `board put` does. When
  the scan that masks warnings could not finish, two warnings of the same
  code both read `*` and used to print as one line, so the second warning
  was not shown. Lines a plugin prints itself still print once each.

- A plugin that calls another plugin through `board call` also prints one
  line for each warning that the put of the called plugin's writes gave,
  also when two of them read the same, as when the scan that masks them
  could not finish. Each other warning of the called plugin, such as one
  for a mount that cannot be opened, still prints once. A new public field,
  `CallReport.written`, holds the lines of a call's warnings that its puts
  gave; a crate that builds a `CallReport` with a struct literal must set
  it.

- A put of a file where HEAD holds a link, a submodule or a folder that is
  missing from the disk, or below a file that is missing from the disk,
  leaves git's index equal to HEAD. It used to keep the link's or the
  submodule's mode in the index, or the entries above or below the path, so
  git showed a staged change nobody made and every `board sync --guarded`
  refused with `board::sync::staged`. A person's staged `chmod` of a file
  still stays.

- A plain `board sync` refuses with `board::sync::edited` when a path the
  remote changed has a change staged in git's index that the file on disk
  does not hold, as after `git add` followed by putting the file back. It
  used to replace the staged change with the remote's version and say
  nothing. The message reads "<path> has a change staged in git's index here
  and changed on the remote", and HEAD, the index and the file stay as they
  were. `tasks.sync` runs this plain sync, so it now refuses at such a path
  where it used to overwrite the staged change: it goes on to the next clone
  and reports `tasks::sync::failed` with the code. To go on, run
  `git commit` in that clone to keep the change, or
  `git restore --staged --worktree -- <file>` to discard it, then sync
  again. The hint of `board::sync::edited` now names that command, which
  resets the index and the file to HEAD, and removes both when HEAD has no
  file at the path; `git checkout -- <file>` restored the file from the
  index and so kept a staged change. A change staged at a path the
  remote did not change still never stops a sync. The guarded sync already
  refused any staged change, so autosync is unchanged.
- A `board call` of a built-in plugin made during `board check`, such as
  one that an installed plugin's check runs, no longer replaces the
  board's stale or absent copies of that plugin's schemas with a commit.
  It is refused with `board::plugin::schema_differs` or
  `board::plugin::schema_missing`. An installed check that calls a
  built-in plugin used to pass beside a stale copy because the call
  refreshed it; after an upgrade it now gets this refusal until a call
  outside a check replaces the copies.
- `board check` reports each stale or absent copy of a schema of an
  enabled built-in plugin as one finding, whatever an installed plugin's
  check does with a refused call. It used to report one only for a
  built-in plugin with a check of its own. The finding's hint, and the
  refused call's, names a call that replaces the copies: a capability of
  the plugin that only reads and takes no input, such as
  `board call tasks.available`, or any `board call` of the plugin with
  valid input for boundary, rules, runs and review, which have none. For
  loops the hint used to name `loops.findings` and now names `loops.list`.
  A check scoped to a path reports only the copies at or beneath it,
  including a scope that names a copy as `board ls` lists it, such as
  `/.board/types/tasks/task/v3.schema`, so `board check <path>` of a
  healthy record beside a stale copy finds nothing and exits 0; a stale copy that stops loops' check is still
  reported as its failed check whatever the scope.

- The example pre-push hook tries each rg on `PATH` with `rg --version` in
  an empty directory, where `boundary.check` runs rg. It used to try it in
  the checkout being pushed, so a version manager's shim that runs only
  where that checkout's configuration sets a ripgrep version passed the
  hook's test and then failed as `boundary::check::cannot_run`. When no rg
  answers, the hook's refusal now says that a shim needs a ripgrep version
  set for every directory (for mise, a global ripgrep version) or
  ripgrep's own folder ahead of it on `PATH`, and the `cannot_run` hint
  says the same when rg ran but did not answer as ripgrep does. An
  installed copy of the hook keeps the old test until it is copied again.

- `board call <command> -h` of a plugin's command prints a short page: the
  usage with the required flags, those flags under `Required:`, one example
  and a line that says `--help` lists every flag. An example value that is
  not plain prints as its placeholder, such as `<title>`. A command whose
  required input goes on stdin shows `printf '%s' '<json>' | board call
  <command>` with its smallest input. `--help` is unchanged.
- A refused `board put` and a refused input of `board call` or
  `board plugin run` end with `smallest input: <json>`: the smallest value the schema admits, with
  each `<placeholder>` to fill in. A put's smallest input names the
  record's `$type` even when its schema does not require one. A
  placeholder is cut to fit its string's `maxLength`. There is no such
  line when a placeholder would fail a `type` or `not` rule, or when no
  placeholder fits the string's length rules. A put's note of the fields
  it dropped comes before it. The line is dropped first when the refusal
  would pass 1,500 characters. A refused plugin output, `board check` and
  a put's warning print none.
- A schema refusal lists two `enum` or two `const` faults at one pointer as
  two faults when their allowed values differ; it used to print only the
  first, whose fix the second could refuse. Two faults whose fix sentences
  print alike, such as long lists that differ only in values the sentence
  leaves out, are still counted once.

- Suggested commands quote each value, so a path with a space or a quote
  pastes as one word. Plugins quote with the new `board.quote`.
- A schema refusal of a record or an input the caller wrote lists every
  fault, up to 8 in pointer order, each on its own line with the sentence
  that says how to fix it: the property to drop and the ones the type
  takes, the property to add with its description, the values an `enum`
  allows, the type to give, or the properties that tell `oneOf` branches
  apart. More faults print `and <n> more`, and the lines stay within 1,500
  characters. This covers `board put --strict`, a refused input of `board
  call` and `board plugin run`. The JSON failure keeps `pointer` as the
  first fault's and adds `faults`, each with its `pointer` and `fix`.
  `board check` and the index's reason are unchanged. Board adds no masking
  for these lines: the scan of a failed run's output reads them as it reads
  every other line, so a key in the caller's own input prints as it did
  before.
- A warned put of a record with several schema faults states the first and
  ends with `(2 more faults; to list up to 8 in total, run "board get
  <path> | board put <path> --strict --json")`. The command prints only for
  a path of ASCII letters and digits, `.`, `_`, `-` and `/` that does not
  start with `-`, and only when the credential scan changes neither the
  path nor the command; otherwise the warning says in words what to run.
  The filed task's hint says the same, and through a mount the command
  names the record by its path in the caller's board.
- `board call`, and the short form such as `board plans open`, always runs
  the code built into Board.
- `board plugin run --name <name> --capability <capability>` now runs a
  board's copy of a built-in plugin. It takes the input as JSON in
  `--input`. It no longer refuses with `board::plugin::run_customised`.
  A copy writes only the record types that the built-in plugin writes.
  A record at a built-in plugin's path, such as `/plugins/plans/plugin`,
  is always a copy of that plugin: `board plugin run` and `plugin check`
  refuse it with `board::plugin::code_invalid`, and `plugin list` shows
  that code on its row, unless it says `"customises": "plans"`.
- The warning `board::plugin::customised` now says that the board holds a
  copy and that Board did not run it.
- The autosync job opens one task when the personal board or a board it
  syncs holds such a copy, and closes it when every copy is gone.
- If you changed a plugin on purpose, run your copy with `board plugin run`.
  Hooks, timers, Claude Code mods and other plugins use the built-in code.
  Run `board ls /plugins` to see whether your board holds a copy.

- The example pre-push hook refuses a push over a target branch tip that the
  checkout does not have, and says to fetch first. It used to read every
  commit the target's other branches did not cover, which on a long-lived
  branch made the input to `boundary.check` larger than Board's 16 MiB stdin
  limit, so the push failed with `board::plugin::bad_input`.
- The check token that Board and autosync end a credential scan's input with
  holds no letter l, so a scan of an input that gitleaks read is never
  reported as skipped because of the token.
- A put at `/.board/board` refuses with `board::config::invalid` unless the
  record is a configuration Board reads, whatever its `$type`. Board 0.2.0
  let a record of a user type that its schema admits replace
  `.board/board.json`, after which the board refused every command.
- `board call --json` lists the call's warnings in `data.warnings` of
  `board/call-report/v2`, as well as on stderr.
- `board put`, `put --batch`, `put --file` and a plugin's `board.put` now
  write a record that fails a check whose class warns, and return a warning,
  where they used to refuse it. These checks change from refusing to
  warning: a record its schema refuses or whose type has no usable schema
  (`board::record::invalid`, `board::record::unknown_type`,
  `board::schema::invalid`, `board::repo::unreadable`), a JSON object with no
  `$type` (`board::put::invalid`), a `$type` that is not a type name
  (`board::record::bad_type`), a reference that is not a path
  (`board::ref::malformed`), a plugin manifest or repository record that does
  not read, and text holding NUL (`board::put::nul`). A
  `board/plugin-manifest/v1` or `board/repo/v2` record that does not read is
  written with a warning wherever it is put outside `.board/`. These records
  of a type in the `board` namespace still refuse: a `board/config/v1` or
  `board/config/v2` record that does not read (`board::config::invalid`), a
  `board/attachment/v1`, `board/conflict/v1` or `board/foreign/v1` record
  that does not read, a `board/mount/v1` or `board/repo/v1` record whose
  pointer does not read, and a record of a `board` type Board does not know
  (`board::record::unknown_type`). Every harmful code still refuses.
  docs/architecture/errors.md gives each code's class.
- A batch with one warned line writes every line.
- Each warned write files one task at
  `/tasks/board-<area>-<reason>-<type>.md` in the same commit, when the board
  holds the `tasks/task/v3` schema. The task's path passes every check a
  caller's path does: a task whose path differs only in case from a file the
  write touches or HEAD holds is left out. A record whose new task path would
  hold a credential from its `$type` is refused as Board 0.2.0 refuses it,
  with the same code and message, and no task is written. Only the records
  that task is for are refused, also when the scan that masks warnings cannot
  finish and every task's path shows as `*`. A warning and the
  put's report show a task's path with a credential as `*`.
- A put through a mount carries every put setting to the mounted board,
  which judges every warning, a `--bulk` reason no trailer can hold and an
  unused `--var` included, by its own `refuse` list alone, as a put made
  there does. The mounting board's list does not judge it.
- A refusal or warning that names a key by its JSON pointer shows a
  credential in that key as `*`, such as a URL whose `/` the pointer writes
  as `~1`. Board 0.2.0 printed it in full.
- To keep a refusal, run `board put --strict`, add `"strict": true` to a
  batch line, pass `strict = True` to `board.put`, or list the code in
  `refuse` in `.board/board.json`, which needs `$type` `board/config/v2`.
  Board 0.2.0 and earlier cannot open a board whose configuration is v2.
- `board put` and `board rm` print `board/put-report/v3`: each write's
  `degraded` is replaced by a `warnings` list. `board_types::put_report_v2`
  still reads v2.
- A plugin call runs, with a warning, when the board lacks a schema the
  plugin ships or holds a different copy, instead of being refused with
  `board::plugin::schema_missing` or `board::plugin::schema_differs`.
- A batch's schema line that differs from the board's copy is still
  refused with `board::schema::differs`, so no writer, a plugin included,
  replaces a schema the board holds. A put under `.board/` keeps every
  refusal that warns elsewhere, so a schema that does not compile, a schema
  in the `board` namespace or a plugin manifest that does not read is
  refused as before. A command-line put whose dropped fields would include
  `$type` is refused as before. A warning, and the task it files, show each
  span gitleaks finds a credential in as `*`, as a refusal does. When the
  scan that masks a warning cannot finish, because gitleaks exits wrongly or
  runs past its deadline, the warning shows each of its texts as `*`, such as
  `warning: board::record::invalid: *`, and the put still writes. A warning
  on stderr writes each control character in its text as its escape, such as
  `\n` for a line feed, as a refusal does, so a key in a record cannot add
  lines that read as Board's own or clear the warning off a terminal. The
  task a warned put files writes each such character as its escape too, in
  each entry and in its "To fix each" line, so each entry stays on one line
  and a later warned put adds only its own entry. The
  warning in `--json` output is unchanged. A warned
  put files no task over a file at the task's path that is not a task. A
  warned put only appends to its task: it adds one entry line for each path
  the task does not list yet, at the end of the task or above a code fence
  left open there, and changes no line already there, so it keeps
  every line a person wrote, a note on an entry and the task's frontmatter
  comments and key order included, and lists a path holding a backtick
  once. A task lists every path, with no "and N more" count. A task with
  no text below its frontmatter gets its entry on a new line after its
  closing `---` line. On a board that commits its puts, a warned put leaves
  a task whose file holds uncommitted edits as the person left it: it writes
  the record, adds no entry, and the warning ends with `; the task <path>
  was not updated because it has uncommitted edits; commit or discard them,
  then run the put again`, so the person's edits
  never go into the put's commit. The task is judged as git would store
  it, through `core.autocrlf` and `eol` attributes, so a task `git status`
  shows clean is extended from the bytes `HEAD` holds, keeping `HEAD`'s line
  endings, and it is compared again just before the put stages anything and
  once more directly before the rename that writes it, after the put's
  records are written, so a person's save during the credential scan or
  while a batch writes its records is left alone the same way. Only the warnings of the task the person saved say
  so, also when the scan that masks warnings cannot finish and every task's
  path shows as `*`. Known limits: Board reads code fences but
  not HTML or list items, so the new entry can land inside a block a person
  wrote when the task ends with an HTML comment or HTML block left open, an
  HTML element such as `<details>` or `<pre>` whose closing tag is missing,
  or a fence indented under a list item and left open, or when a closed HTML
  comment holds a line of three backticks.
  A `put --new --var` that names no placeholder writes with a warning
  (`board::put::var_unused`), and a `--bulk` reason no trailer can hold is
  left off the commit with a warning (`board::put::bulk_reason`). Both used
  to refuse.
- Board has a built-in `loops` plugin. A loop is a Markdown record,
  `loops/loop/v1`, at `/loops/<name>.md` or `/loops/<name>/<cadence>.md`,
  and each run is a `loops/run/v1` record under `/loops/<name>/runs/` that
  names the loop file and the git blob of the version it followed, who ran
  it, how it ended and every record it created or changed.
  `board loops list` says which loops are due or stale, `board loops show`
  gives a loop's text and blob, and `board loops check` reports a loop whose
  path names another cadence and a run that names a version its loop never
  had. Enable it with `board plugin enable loops`.

- When gitleaks cannot finish the scan of what a refusal or a failed run
  prints, because it is missing, runs past its deadline or has no scratch
  folder, Board no longer prints that output with a guess at what to hide,
  which printed some credentials whole. A put that Board refuses before it
  writes is refused with `board::put::unscanned` instead. Run the command
  again once gitleaks works to see the original refusal.
- A failed run whose output Board cannot scan for credentials now says why
  and how to fix it.
- `board sync` keeps the executable bit of a file that the remote adds, and
  applies the remote's change to the bit of a file the clone holds. Before,
  the next `board sync --guarded` refused with `board::sync::staged`.
- `board put` over a file that HEAD holds as executable commits it as
  executable, and writes it to the disk as executable when it is missing
  there. Before, the commit made it a plain file, and the next
  `board sync --guarded` refused with `board::sync::staged`.
- A plugin can report its own findings through `board check`. Its
  manifest's `check` names a read-only capability, the codes it reports and
  the record types it reads. `board check` calls the check of each plugin
  the board enables, lists each finding as `finding <code> <path> <says>`
  after the degraded entries, and exits 1 when there is one. A check that
  fails is listed the same way, under the code of the error that stopped it. `--json`
  prints `board/check-report/v3`, whose summary adds `findings` and
  `plugins_failed`. The loops plugin's two codes now appear in
  `board check` through its new `board loops findings`, which lists them
  with a hint for each. `board loops check` still refuses with
  `loops::check::found`. `board check` itself writes nothing to the board.
  If the board holds a stale copy of a built-in plugin's schema,
  `board check` lists the stale copy as a failed check and gives a hint that
  names the call that replaces it. When the board holds its own copy of a built-in plugin's code,
  `board check` runs the code built into Board and warns with
  `board::plugin::customised`. `board check` also warns on standard error
  when the board lacks a schema of an installed plugin that has a check, or
  when the board's copy of that schema differs from the plugin's. A check
  keeps its last findings until an entry of a type it reads changes, the
  plugin's manifest changes or `HEAD` moves.

## 0.2.0 (2026-12-10)

- Upgrade every computer that shares a board before any of them works on the
  board again:
  - On every computer that shares the board, stop the agents and autosync,
    then run `board sync` once.
  - Install this release on one of them. Before any `plans` command runs
    there, raise the board's `min_board` to this release, `0.2.0` below,
    and sync at once:

    ```bash
    board -C <board> get /.board/board | jq '.min_board.version = "0.2.0"' | board -C <board> put /.board/board && board -C <board> sync
    ```

    When `min_board` is a plain string, such as `"0.1.9"`, jq stops with an
    error and the command writes nothing. This release refuses every put to
    such a board with `board::config::min_board_unreadable`, so edit
    `.board/board.json` in the board's directory by hand so that
    `min_board` is `{"version": "0.2.0"}`, commit the file with git,
    and run `board sync`.

  - Install this release on each of the others, then run `board sync` there.

  Once a computer's copy of the board holds the raise, Board 0.1.12 refuses
  every write to it and says what to install. The next `board sync` of 0.1.12
  brings the raise in, and every later one is refused until the upgrade.

  To go back to 0.1.12, first lower `min_board` on one computer while this
  release is installed, because 0.1.12 cannot lower it. Use the same command
  with 0.1.12 in place of that version. Then run `board sync` with this
  release on every other computer before 0.1.12 is installed there. On a
  computer that missed that sync, 0.1.12 refuses to write and sync until
  `git pull --ff-only` in the board brings the lowering in.

  Without the raise, Board 0.1.12 still writes to the board, with the warning
  `board::plugin::schema_newer` once a plans or artifacts command of this
  release has refreshed that plugin's schemas there. It can then miss
  questions, ask the owner again and withdraw a question nobody answered:
  - `plans open` and `plans waiting` count a question asked without a session
    or a person only as unreadable. With `--path <project>`, both leave out
    every question in `/questions/`, where this release files them.
  - `projects show` and `projects list` do not count the questions in
    `/questions/` that concern a project.
  - `plans ask` finds no question or answer in `/questions/` and `/answers/`,
    so it files again one that is open or answered there.
  - `plans sweep --apply true` can withdraw an unanswered question in
    `/questions/` when the same words were answered there about something
    else. With `--archived <session>`, it can withdraw a question that an
    agent without a session joined and still waits on.
  - `plans answer` and `plans withdraw` refuse a question in `/questions/`.

  The raise stops what 0.1.12 writes. `plans open`, `plans waiting`,
  `projects show` and `projects list` only read, so they still run on 0.1.12
  after it and miss the same questions.

  After this release runs `board plugin enable` for the plans, artifacts,
  projects, boundary, handoff or prompts plugin, Board 0.1.12 can refuse that
  plugin's commands with `board::plugin::schema_differs` or
  `board::plugin::schema_missing`.
- The autosync plugin, at 0.2.0, ships as the Starlark folder
  `plugins/autosync/`, and the crate `board-plugin-autosync` is gone.
  `autosync/board/v1` keeps its bytes, so stored records stay valid.
  - A round runs `board sync --guarded --branch <branch> --no-push`, scans
    the commits from the fetched remote commit to the merged one, and pushes
    the merged commit by its id under `--force-with-lease` on the fetched
    commit, with `--atomic` and no tags or submodules. A push URL whose
    branch moved after the fetch refuses the push with
    `autosync::push::failed`, so only scanned commits leave the Mac, and the
    next round scans again. Before, a rejected push started up to 3 more
    rounds in the same run.
  - A board with more than one push URL pushes under the lease even when it
    is in step, so a URL that refused the lease while another took the push
    keeps the board `push_failed`, with its task open and that URL named,
    until it is brought up to date by hand.
  - The fetch and the push get `SSH_AUTH_SOCK` from Board's environment, as
    they did before, so a key an ssh agent holds reaches an ssh remote.
  - Both scans pass `--ignore-gitleaks-allow`, so a `gitleaks:allow` comment
    in a pushed file no longer lets a secret through. The fingerprints file
    is the only way to let a finding through.
  - A failing board's state is one open task per machine, titled `Board sync
    stopped for the <name> board on <machine>`, with the board's record in
    its context. A notification shows each time the task is written.
  - The status file, `autosync.log` and `run.lock` under
    `~/Library/Logs/board-autosync` are gone, and so are `not_synced`
    entries for known boards with no record, board ids in reports, the
    1 MiB cap on the fingerprints file, `out_of_time` and
    `run --scan-timeout`. `status` lists each record with its open task's
    outcome; `run --dry-run` prints each finding with its fingerprint.
  - `run` exits 1 with `autosync::run::failed` when any board failed.
  - The launchd agent runs `/usr/bin/env board --personal call
    autosync.run`, so it finds `board` on the `PATH` `install` ran with.
  - gitleaks no longer runs under `nice`.
  - The scans of messages and paths in one run share one cap, because every
    board in the run shares one 64 MiB Starlark heap: each character of
    commit listing and commit objects counts 1, each message line or path
    counts 64 more, and the run counts at most 6,000,000, about 9,000
    commits with short messages. A board whose scan would pass what the
    boards before it left, or a board past the cap on its own such as the
    first push of a long history to an empty remote, stops with
    `autosync::scan::failed` and gets its own task, and the boards after it
    still sync. Before, a scan had 600 seconds, or `--scan-timeout`.
- `board sync --guarded --branch <name>` runs the guarded sync that
  autosync used to run in-process. It refuses another branch, staged files
  and a git operation in progress before it fetches, and a merge with any
  conflict before HEAD moves, and it never accepts a rewritten remote.
- The runs plugin ships as the Starlark folder `plugins/runs/`, and its Rust
  crate is gone. `runs.latest` and `runs.trend` answer as before, with the
  same input and output, and both schemas keep their bytes, so stored suites
  and runs stay valid.
  - `runs.migrate` is removed. It gave a `kind` to suites written before
    `kind` existed. A call of it is refused with
    `board::plugin::no_capability`.
  - A run that only a mounted board's own looser schema admits is now read
    when the fields the two capabilities use are sound. Before, a fault in
    any field, such as a `written_by` that names no hook, made it
    unreadable.
  - A suite of more than about 42,000 short runs passes the heap limit of a
    Starlark call and is refused with `runs::board::refused`, whose
    `fields.code` is `board::plugin::run_memory`.
  - The suite-loop skill's weekly prompt finds a suite's tracked cases by
    the paths of its runs, and no longer reads every run in the board, which
    timed out on a large board.
- `board-types` no longer holds `Run`, `Suite` and the types of their
  fields, which only the runs plugin's crate read.
- The plans plugin, at 0.2.0, ships as the Starlark folder `plugins/plans/`
  in place of the Rust crate `board-plugin-plans`. Records already stored
  stay where they are and stay valid.
  - `ask` writes `/questions/<id>`, `decide` writes `/decisions/<id>`, and
    `answer` writes to `answers/` beside its question. `board put --new`
    writes the plans types to those folders and takes no
    `--var project=<project>` for them.
  - `ask` and `decide` take `--refs`, repeated and at least once, in place of
    `--project`. It names what the record concerns, such as a repository's
    mount, a project or `/`, and each must exist.
  - `open`, `waiting` and `sweep` take `--context <path>` in place of
    `--path`. A question belongs to a context when its refs name it or when
    it is stored under its folder.
  - Every input of `ask` is a flag, with `--option '<id>=<text>'` repeated
    for each option. A question may name its asker with `--program` and
    `--agent` alone, and with no author flag it names the calling session.
    The form that took `project` beside a `question` object is refused, and
    so are options with `approves`, `clears` or `refs`, `mount` and `asked`.
  - `ask` returns an earlier answer only when answered questions in the same
    words together concern everything the new one does. When that took
    several answers, `line` gives each with what it is about, and `answer` is
    left out. Otherwise the question is merged into an open one that asks the
    same words and shares a ref or a folder, or filed, so the owner can be
    asked again about a part already answered. A merged question gains the
    refs of the later asker, so `open --context` lists it there too, except a
    ref to what another question in the same words, open, answered or
    withdrawn, already concerns. `line` then names what is left out, gives
    the answers about it and says how to ask about the rest.
  - `ask` takes no `also_by`. A second asker joins a question by asking it
    again, and `board put` still stores the field.
  - `sweep` withdraws a question as `answered` only when answered questions
    in the same words together concern everything it concerns, and the reason
    names each answer. When only some of it was answered, the question stays
    open and the owner sees it again.
  - `answer` with the same option and words adds an author that the stored
    answer lacks and returns `outcome: by_added`.
  - `open` also gives each question's `refs`, `program` and `agent`. A
    `plans/question/v2` holds `refs`, any `by`, and a `blocks` that names any
    record.
  - `sweep` withdraws the questions of the board it runs in, at most 500 in
    one commit, which carries a `Board-Plugin:` trailer and no `Board-Bulk:`
    trailer. Run `board -C <board> plans sweep` for each mounted board.
  - `withdraw`, `sweep` and a repeated `ask` write nothing when `answer`
    stored an answer after they read the question, and the refusal says to run
    the command again.
  - An answer wins over a withdrawal. When `board sync` joins a copy of the
    board that withdrew or swept a question with one that answered it, `ask`
    returns the answer and `answer` can replace it. Of several answers about
    the same thing, `ask` returns the newest.
  - `open`, `waiting`, `sweep` and an `ask` that a stored question matches
    are refused once the questions and answers of the board and its mounts
    pass 32 MiB, also with `--context`. `sweep` can run out of memory sooner
    when thousands of questions are open or differ only in a number. The
    plugin's README says how to remove old answered questions.
  - `migrate`, `stale`, the line `board get` printed beside a question, the
    fields `board put` filled in a question or decision, and the warnings
    `plans::decide::new_project` and `plans::project::no_record` are gone.
- `plans open`, `plans waiting` and `plans sweep` read the work every open
  question blocks in one query, so they no longer slow down as questions
  that block work pile up. `plans ask` and `plans decide` find a folder or a
  mount named in `--refs` without reading the whole board again. Their
  output and refusals are unchanged.
  - Starlark code can pass `board.records(paths = [...])`, which selects the
    records at those logical paths, and `board.get(path, folder = True)`,
    which gives a folder as a row whose `degraded` is
    `board::record::not_a_record`. Without the keywords both behave as
    before.
- Starlark code can call `board.absent(path)`, which refuses the call's writes
  when a file is at the path as they commit. The line of `board put --batch`
  that it queues, a removal with `"expect": "none"` and
  `"ignore_unmatch": true`, may now lead through a mount.
- `projects show` and `projects list` count a decision in `/decisions/` that
  names the project, and an answer in `/answers/` to a question that belongs
  to it, with the decisions and answers under the project's folder.
- The board-plans mod, at 0.10.0, labels a question with the name of the first
  record its refs name, and with its project folder when it has none. The
  Ready to land button, its pane and the mod's `failing` option are gone,
  because no plugin Board ships offers `changes.ready`. The mod no longer
  writes `ready-failing.jsonl`, and a file it wrote earlier can be deleted.
- The review skill checks a change's plan against the code whatever sections
  the plan has, and no longer names the sections of the earlier changes
  plugin's plans.
- The artifacts plugin, at 0.2.0, ships as the Starlark folder
  `plugins/artifacts/`. `list`, `import`, `record`, `set` and `agree` keep
  their inputs and outputs, and the stored records keep their types.
  - An artifact's `subject` takes a reference to any record, Markdown file
    or folder, such as a project or a research note. Before, only a change
    or a task was valid there, and any other artifact was degraded with
    `board::ref::wrong_type`. Board refreshes the schema in each board.
  - `list --subject` finds a folder's artifacts only by the path they name
    it by, and no longer through a link to the folder. A link to a record
    still finds the record's artifacts.
  - `record` writes the artifact record again when only the folder of its
    versions is left. Before, it was refused.
  - A `--path`, `--subject`, `--decision` or `--supersedes` that the plugin
    must read under `/orders/`, `/effects/` or `.board/` is refused with
    `artifacts::board::refused` carrying `board::plugin::protected`.
- A Starlark plugin can offer a capability whose name Starlark reserves,
  such as `import`. The function that runs it has one more `_`, as in
  `import_`.
- The handoff plugin, at 0.2.0, ships as the Starlark folder
  `plugins/handoff/` and writes `handoff/doc/v2`, which replaces
  `handoff/doc/v1`.
  - `write` marks superseded only the records `--supersedes` names, which
    may be given several times and may name a record that is already
    superseded. Each named record gains the new record's path in
    `superseded_by`, now a list, in the same put. Nothing is superseded
    unless it is named, so two sessions that hand off at once leave two
    current records for the next reader, and the write no longer settles
    the group or retries. When another session changed a named record
    first, the write is refused with `handoff::board::refused` carrying
    `board::put::stale`, writes nothing, and its hint says to run the same
    command again.
  - `--subject` takes any record or folder Board can resolve, such as a
    mount point, a record in a mounted board or `/`. A record is stored in
    the writer's board at `/handoffs<subject>/<UTC time>-<slug>.md`, never
    beside its subject or inside a mount.
  - `list --subject` finds every handoff whose `subject` resolves to the
    record, in the board and its mounts, and no longer a mounted board's
    handoffs about its own record at the same path. `show` prints the
    newest current record and lists the others in `also_current` without a
    warning. Both give a mounted record's `subject` as a path that works in
    the calling board, and refuse a subject that names nothing unless a
    handoff names it.
  - `list` and `show` name each handoff file that fails its schema in
    `unreadable`, with Board's code, and no longer list it as a record.
  - A body that opens with a `---` line is refused with
    `handoff::write::body_frontmatter`; its frontmatter no longer fills
    flags. `write`'s output no longer holds `commit`, and its `warnings`
    start with their code.
  - The `adopt` capability is gone, and so are the codes it and settling
    used.
- When another writer changes a record that a Starlark plugin's call read
  before its writes commit, the refusal's hint says to run the same command
  again, which reads the board afresh.
- The board-handoff mod, at 0.1.7, tells a session to hand off when its
  context reaches 280,000 tokens or the account's seven-day usage window
  reaches 97%, both fixed in the mod. Since the params plugin went, it had
  asked for a handoff at 85% of any usage window. The five-hour window no
  longer asks for one. The prompt names `board call handoff.write` and the
  handoff skill's steps.
- A Starlark plugin's refusal names in `fields.blob` the code blob that
  the `Board-Plugin:` trailer, the `board::plugin::customised` warning and
  `board plugin list` name, which covers `main.star` and every module it
  loads. Before, it named `main.star`'s own blob, and only for a board's
  copy, so an edit to a loaded module left it unchanged. Shipped code's
  refusals now carry the blob too. A refusal because the code does not
  parse names no blob, as `board plugin list` lists such a copy.
- The projects plugin is written in Starlark and ships as the folder
  `plugins/projects/`. A record belongs to a project when it sits under
  `/projects/<name>/` or when any of its references names the project.
  `show` gives the project with its ancestors and brief, its sub-projects,
  its repositories, the trees of its root tasks and then of every v3 task
  that belongs to it, each with the `tasks/task/v2` tasks below its root
  as in Board 0.1.12, its waiting questions (now also those that name it
  from another folder), its decisions and answers, and in `records` every
  other record that belongs to it with the `pointers` that name the
  project. `list` gives each realm and then its sub-projects depth first,
  with each row's `depth`. Both read records directly, so they no longer
  need the tasks and plans plugins enabled, and no section is
  `{unavailable: <code>}`; `counts` are numbers, never null. Both also
  read the tasks of a project in a mounted board that has no `daily/`
  folder; 0.1.12 counted none there, and `show` gave each root task as
  `tasks::task::not_found`. `new` writes
  the project record alone, with no placeholder files, and gives `path`.
  `edit` writes the frontmatter as Board renders a record, one
  `key: <JSON>` line per field, and keeps the body.
- The projects plugin no longer offers `migrate` or the
  `projects/proposal/v1` type, and `show` no longer gives the `changes`
  and `evals` sections, a repository's `mounts`, a task's `summary`, or a
  Markdown file that is no record among `records`. A pointer at
  `/projects/<name>` no longer keeps `new` from taking the name.
- `board tasks migrate --yes`'s refusal of project tasks says to migrate
  them with Board 0.1.12 or older, whose `board projects migrate` turns
  each into a project record, since this Board no longer offers it.
- Each `board.records` row gives `board`, the mount of the board that
  holds the record, `/` for this board, and each reference in
  `board.refs`'s `from` gives `code`, Board's code for a broken reference.
- The review plugin is a shipped folder whose Starlark code keeps
  `review.run`, `review.post` and `review.covered`, and its briefs and
  reports keep their types.
  - `review.run` reads a range's commits with git in `--checkout <dir>`, so
    a change to a mounted repository can be reviewed; a range brief without
    it is refused with `review::checkout::missing`. A diff over 16 MiB is
    refused with `review::range::too_large`. The report records `by` and
    `cost` only from Claude Code's JSON envelope, and a subject Board reads
    nothing at, such as a JSON file with no `$type`, is
    `review::subject::not_found`. A JSON subject reaches the agent as its
    body on one line, not the file's text, so finding line numbers no longer
    name its lines. A `--checkout` that is missing or holds no repository
    is `review::git::failed`.
  - `review.post` no longer asks the boundary plugin to check the comment.
    When setting `source` is refused after gh posted, a warning still names
    the comment.
  - `review.covered` takes `--checkout <dir> --base <commit> [--head
    <commit>]` in place of `--change`, and counts every readable report in
    the board or its mounts. A report asking for changes or with a high
    finding covers only in a `follows` chain whose last report approves the
    head. Commits that only add review records are no longer skipped, and
    the output has no `skipped` or `allowed`.
  - `board put` no longer fills a report's `patch_ids`; the review skill's
    example report holds them, and the skill gives the `git log` line that
    prints them.
- The prompts plugin, at 0.2.0, ships as the Starlark folder
  `plugins/prompts/`, and reads prompts only from the board's own tree.
  `prompts.get` refuses a prompt in a mount, or reached through one, with
  `prompts::prompt::outside_scope`, and no longer returns `repo` or
  `source`. `prompts.list` takes no `--repo` or `--remote`, lists the
  board's prompts by title, and no longer returns `repos`,
  `origin_unread` or each prompt's `repo`. The `prompts/repos/v1` type,
  which let a board admit a mount's prompts, is gone; no board held one.
  A message shows a value as JSON where it showed it as Python would.
  `list` no longer counts a file under `prompts/` whose frontmatter does
  not parse, since it is no record; `board check` still reports it.
- The evals plugin ships as the folder `plugins/evals/`, with its
  capabilities in starlark, and its Rust crate is gone. `evals.about` and
  `evals.open` answer as before, with the same input and output and the same
  `evals/eval/v1` schema, so stored evals stay valid. A subject now matches
  ignoring the case of every letter, so `/topics/äpfel` finds an eval
  naming `/topics/Äpfel`; before, only ASCII letters folded. `evals.migrate`
  is removed, since no board holds an eval left to migrate; a call of it is
  refused with `board::plugin::no_capability`. The plugin's manifest names
  `runs` in `needs`, so `board plugin list` warns when a board enables evals
  without runs.
- Board ships a lint plugin, a Starlark folder, that reports what in a
  board needs tidying and refuses nothing. A board turns a lint on with a
  `lint/lint/v1` record under `/lints/` naming the capability that runs it,
  and `board call lint.run` lists each lint with its findings, or with why
  it could not run. The first lint, `lint.handoffs`, finds a handoff over
  8,000 bytes or with three or more dated headings. `board check` still
  reports dangling references.
- A record field can name a capability as `<plugin>.<capability>` with the
  shared `CapabilityTarget` shape.
- A record in a mount can name a target outside the mount through a
  foreign ref: a `board/foreign/v1` record at `/foreign/<slug>` in the
  mount's tree that holds the target's board URI, its blob and when that
  blob was seen. `board foreign add <target> --into <path>` prints the path
  the record stores and writes the ref once. `board foreign list` gives
  each ref's target as `same`, `changed`, `missing` or `unreachable`; a
  missing or unreachable target lists first and the command exits 1.
  `board foreign seen` records each target's blob now and prints the
  commit; one path it cannot mark refuses the whole command. `board refs`
  adds ` foreign=<state>` to a `from` line that reaches a ref. In
  Starlark, `board.foreign(target, into)` queues the ref, and `board.get`
  and `board.refs` give its state. A refused add is
  `board::foreign::not_found`, `folder`, `unnamed_board` or `taken`.
  Nothing needs running in a board to use them.
- Board refreshes a built-in plugin's schemas in a board when a release
  changes or adds them: a call of the plugin, or a put of a record of one of
  its types, writes each absent or stale copy, stamped with the running
  release. A call commits the refresh alone as `Refresh the <plugin>
  plugin's schemas`; a put adds it to its own commit. While a record in the
  board admits only the older copy, nothing is replaced and the call
  refuses `board::plugin::schema_differs` naming those records in
  `fields.needed_by` and their count in `fields.needed`; editing them lets
  the next call refresh. A copy a newer Board stamped is left.
- The boundary plugin is a shipped Starlark folder that only documents a
  boundary and checks text against it. A `boundary/boundary/v2` record
  under `/boundaries/` names the destinations it covers (`to`, `except`),
  says what must not reach them, and gives the absolute path of a pattern
  file outside the board. `boundary.check` takes `to` and `text` and runs
  ripgrep with each covering boundary's file over the text. A match refuses
  with `boundary::check::failed`, naming each boundary, line and matched
  text. A missing rg or pattern file, a pattern that does not compile, or
  any answer that is not ripgrep's refuses with
  `boundary::check::cannot_run`, and an entry under `/boundaries/` that is
  not a valid v2 refuses with `boundary::boundary::invalid`, so a check
  that cannot run never passes. It writes nothing. The plugin ships an
  example git pre-push hook and gh wrapper that call it, in
  `plugins/boundary/examples/`; its skill says how to install them. The
  wrapper checks every gh call that is not on its short list of reads
  against every repository the call may reach, and refuses one when it
  cannot tell where the call goes. Both scripts guard against sending to
  the wrong repository by mistake, not against someone who sets out to
  get around them, and the skill lists what they do not catch.
- Board no longer enforces boundaries. `review.post` posts without a check,
  and the example pre-push hook and gh wrapper replace the github plugin's
  checks. The `boundary/boundary/v1` and `boundary/crossing/v1` schemas are
  gone, along with `boundary.covers`, `boundary.verify` and
  `boundary.record`; a board that still holds such records sees them as
  `board::record::unknown_type`.
- `.board/board.json` can list `types`: path patterns, each a SQLite GLOB
  from the board's root, with the record type the files they match get.
  A matched Markdown file is a record of its frontmatter, read whether or
  not it names a `$type`, and a matched JSON object is a record of its
  fields; a file that names its own `$type` keeps it. `get`, `query` and
  starlark's `board.records` see the type in `$type`. A mounted board types
  its own files, and the root's patterns do not reach into mounts. The index
  format changes, so the first run after the upgrade rebuilds it.
- A plugin can ship as a folder, `plugins/<name>/`, holding `plugin.json`,
  a schema for each type it lists, `main.star` for its capabilities, and its
  skills. Board builds in each folder whose feature is on and runs its
  capabilities from `main.star`. The boundary, evals, handoff, lint,
  projects, prompts, review, rules and workflow plugins ship this way.
- The `workflow` plugin now keeps workflows as `workflow/workflow/v1`
  records, each a list of steps with an actor and a brief, and changes as
  `changes/change/v3` records that move through them. `workflow.start`,
  `workflow.brief`, `workflow.next` and `workflow.list` replace the changes
  plugin's capabilities; there are no flows, phases, gates, land checks,
  runs or mods. The plugin answers to its former names `changes` and
  `github` and ships every `changes/*` and `github/*` schema unchanged, so
  existing records still validate.
- The `rules` plugin keeps only `rules.for-path`, which lists the
  `rules/rule/v1` and `v2` records whose `applies_to` names a path or whose
  GLOB `paths` match it, and names a rule with a malformed pattern in
  `warnings`. It matches the file a path leads to through a link, and a
  JSON file with and without `.json`. An `applies_to` that names a file
  through a link lists the rule only when the file is asked through that
  link. A board's rule at `/rules/<mount name>/<rest>` no longer hides the
  mounted repository's `/rules/<rest>`, and `checker`, `show` and `shadows`
  are gone from the output. `controls/control/v1` records apply to no path.
  `rules.check`, `evaluate`, `for-paths`, `for-stage`, `owed`, `report` and
  `migrate` are gone, with the rules mod.
- The changes, github, rules and workflow Rust crates, the github plugin's
  push, pull request, merge and CI capabilities, the board-changes,
  board-github, board-rules and board-workflow mods, the changes skills
  (among them `understanding-check`) and the skill workflows are removed.
  `plans answer` no longer attaches an answer to the change its question
  blocks. Nothing writes or refreshes `github/pull` and `github/issue`
  records, and stored ones stay readable. Nothing moves a mount to the merged
  commit after a merge; run `board mount update`.
- A question that blocks a `changes/change/v3` is critical in `plans.open`
  while the change is at a step of its workflow, and `plans.sweep` withdraws
  it once the change is `done` or `dropped`. `plans.stale` never raises such
  a change.
- A shipped plugin's `plugin.json` can declare `programs`, and its starlark
  code runs each with `board.run(programs.<name>, ...)`. The code fills only
  the typed placeholders a declaration gives, no shell runs, and a misspelt
  program fails when the code loads. A refused call ends with
  `board::plugin::undeclared_program` or `program_input`; a program that
  cannot start or passes its timeout comes back to the code as
  `program_failed` or `program_timeout`. A placeholder whose pattern admits
  a value starting with `-` still refuses it, so code cannot pass an
  option. Every declared program runs without `GITLEAKS_CONFIG` and
  `GITLEAKS_CONFIG_TOML`, and `board` runs in the calling board's root
  unless its declaration names a directory.
- A capability's `timeout` now sets its whole call's ceiling, up to an
  hour, so a starlark call can wait on a long program. A `timeout` under 30
  seconds lowers the ceiling to that timeout, but not below the 2-second
  evaluation deadline: a `timeout` of 10 gives a 10-second ceiling where it
  was 30. Evaluation still
  stops at 30 seconds. An error at a starlark module's top level is now
  `board::plugin::code_invalid`, as a syntax error is.
- `plugin.json` can list `needs`, the plugins a plugin needs enabled.
  `board plugin list` and `board plugin enable` warn with
  `board::plugin::needs_missing` while the board enables none of them.
- Starlark code reads and writes Markdown records. `board.get` gives a
  Markdown record's whole `text` and its `prose` after the frontmatter, and
  `board.put(path, record = None, text = None, expect = None)` writes a
  JSON record, a whole Markdown file as given, or a record as a Markdown
  file's frontmatter with text after it. Text that claims no `$type` may be
  written only under the plugin's own `/plugins/<name>/data/`.
- `board.context()` gives `root`, the board's path as `board -C` takes it.
- A starlark module can `load` another `.star` file of its own plugin by
  its bare name. A shipped folder ships every `.star` file in it, and
  `board plugin copy` and `board plugin check` handle each one. A `load` of
  a missing file, a cycle, or a name with a `/` is
  `board::plugin::code_invalid` at its line. The `Board-Plugin:` trailer,
  the `board::plugin::customised` warning and `board plugin list` name one
  code blob over `main.star` and every module it loads, so editing only a
  module changes it. A board's copy that does not parse lists its problem
  in `board plugin list` in place of a blob.
- `json.decode(text, default = ...)` returns `default` for text that is not
  JSON instead of failing the run.

- Board no longer signs anything. The changes gates count the owner's
  answer to a change's approval question, and a decision that names the
  owner as `person`, without a signature. `changes approve`, `changes
  round`, `changes signed-rounds`, `board decide`, `board answer`, the
  orders, effects and attention plugins and the signing vectors are gone.
  `autosync add` writes an unsigned record, `artifacts agree` needs only
  the decision it names, and a failed boundary check always refuses.
- `review post` posts without an approval, but first has the personal
  board's boundary check the comment as the action `github.comment`, so a
  boundary that lists `github.*` or `github.comment` covers review comments.
  It posts nothing when the boundary refuses, and on a personal board that
  does not enable the boundary plugin it refuses with
  `review::board::refused`; enable boundary there to post reviews.
- The share, requests, topics, jira, priorities, params, preferences and
  notes plugins are gone, and `board check` reports a record of one of
  their types as an unknown type. `board init --personal` now enables six
  plugins: tasks, runs, evals, rules, plans and workflow.
- The tasks plugin now ships `notes/repo/v1`, the `notes-repo.json` record
  that tasks, prompts and changes route by, with the same fields, so the
  records boards hold stay valid. It lists `notes` as a former name: a board
  that still lists `notes` in `.board/board.json` reaches tasks through it.
  The refusal for an invalid record now says to run `plugin enable tasks`.
- A change's `tickets` and `changes attach --ticket` accept GitHub issues
  only. `board check` reports a change whose `tickets` name a
  `jira/issue/v1` as `board::ref::wrong_type`, and the tickets check and its
  remedy name only `board github ref`.
- The web UI, `board top`, and the about, where, id, uri, upgrade, timing,
  completion, `type add`, serve and ui commands are gone. Board no longer
  guesses a mistyped command or flag: `cat` and underscore spellings of
  global flags are refused as usage errors.
- Board's machine state files (autosync's launchd agent and status, other
  plugin state files, the value cache, and the cache's `root` and
  CACHEDIR.TAG) are synced to disk with their directory when they are
  replaced, so a power loss leaves the old file or the new one, never an
  empty or partial one. The lock owner record `board-locks` is written
  through a temporary file of its own, so two writers never share one.
- The tasks plugin, at 0.7.0, ships as the Starlark folder `plugins/tasks/`
  in place of the Rust crate `board-plugin-tasks`.
  - A task belongs to one or more records, such as a project, which its new
    field `context` names. `tasks add` needs `--context`, repeated for each,
    and `tasks available --context <record>` keeps the tasks that belong to a
    record or to a project under it. `without_context` lists the rest. A
    project's folder names its record, and one without a record is refused
    with `tasks::context::no_record`.
  - The field `contexts`, which says where a task can be done, is now `tags`,
    and its flag is `--tag`. A board whose tasks hold `contexts` refuses each
    tasks call with `board::plugin::schema_differs`, which names them. A
    notes repo that has older schemas lists a task that holds `tags` in
    `unreadable`. Until a notes repo's tasks no longer hold `contexts`, an
    `add` with a context into it is refused with "Additional properties are
    not allowed ('context' was unexpected)", which does not name the cause.
    After the rename, a computer still on 0.1.12 lists nothing for
    `tasks available --context <tag>` and gives no warning.
  - `tasks edit` replaces a task's text or contexts. `tasks next` lists the
    first tasks of the ranked `/queue` that can be started now, and `/focus`
    holds the owner's focus and goals.
  - `tasks sync` syncs every notes repo the board mounts and moves the mounts
    to them. When a repo fails it syncs the others and is then refused with
    `tasks::sync::failed`. It also fetches a commit that a mount names and
    this computer's clone lacks. No other tasks call syncs or pushes, and each
    reads a notes repo at the commit its mount pins. A write to a task that
    changed in the clone since is refused with `board::mount::stale` until
    `tasks sync` runs.
  - `--owner`, `tasks done --push`, the output fields `commit`, `unsynced`,
    `unpushed`, `conflicts`, `leaves_this_mac`, `remote`, `origin_unread` and
    `degraded`, and `naming` in `tasks migrate` are gone. `available`, `tree`
    and `next` name the tasks they cannot read in `unreadable`, and the notes
    repos that Board cannot read in `unreadable_repos`.
  - In a plugin's code, `board.records(type = "board/mount/v1")` gives the
    mounts and links of the board and of the boards it mounts, with Board's
    code for each one it cannot follow. It gave none before.
  - A mount counts as a notes repo only when it holds `notes-repo.json`.
  - `tasks migrate --yes` commits 500 tasks at a time.
  - A call that reads every task, such as `tasks available`, is refused once
    the board and its mounts hold about 40,000. It then still runs inside a
    notes repo's own clone. `tasks tree` is refused for a tree that is more
    than 63 levels deep.
  - A copy that `board plugin copy` makes of tasks does not load, because a
    copy may not run programs. The command's help says so.
  - `tasks add` without `--repo` is refused with `tasks::repo::invalid_record`
    while a mounted notes repo's `notes-repo.json` does not parse or is a link
    to nothing, as 0.1.12 refused it, and with `tasks::repo::origin_unread` in
    a bare git repository or where git cannot read the caller's repository.
    Both wrote the task to the personal notes repo before.
  - A `parent` or `after` that is a link to nothing, goes through a mount
    Board cannot read or holds `..` never ends `available`, `tree` or `next`,
    also in a notes repo whose own task schema does not check references.
  - A notes repo whose `notes-repo.json` is a symbolic link to nothing is
    listed with its tasks by `available`, `tree` and `next`, as 0.1.12 listed
    it, and `tasks add` without `--repo` is refused for it with
    `tasks::repo::invalid_record`, as 0.1.12 refused it.
  - Starlark plugin code can call `board.get(path, dangling = True)`, which
    gives a symbolic link to nothing as a degraded row. Without `dangling`,
    `board.get` ends the call there as before.
- Board no longer gives records ids, which no known board turned on.
  - `$id` is an ordinary field of a record. A type that admits other fields
    keeps it. For a type that admits none, `board put` of a JSON record drops
    it with a warning. `board put` of a Markdown file that holds it, a `text`
    line of a batch, `board put --strict` and `board check` refuse it with
    `board::record::invalid`.
  - A `min_board` that holds the `ids` key is one this Board cannot read, so
    reads work and every write and sync is refused with
    `board::config::min_board_unreadable`, which names the key. To write the
    board again, edit the key out of `.board/board.json` and commit the file
    with git, as the refusal says.
  - `board get --json` prints no `id` beside a record, and
    board-types' `File` has no `id` field. The document stays
    `board/get-report/v2`, whose `id` was optional. The `entries` and
    `records` views that `board query` reads have no `id` column, and each
    board's index is rebuilt once.
  - The codes `board::id::malformed`, `board::id::missing`,
    `board::id::duplicate`, `board::id::changed`, `board::id::taken` and
    `board::id::exhausted` are gone, and so is the `RecordId` shape.
  - A board's own id, `board_id` in `min_board`, is unchanged.
- Three hooks that no shipped plugin uses any more are removed.
  - `board put` fills no field of any type. It still drops a field the
    record's schema does not name, with a warning, and `--strict` still turns
    that off. `board/put-report/v2` and board-types' `PutReport` have no
    `filled`, which was optional and is empty since the plans and review
    plugins stopped declaring fills.
  - A path under `/controls` no longer reaches the record of the same name
    under `/rules`, nor the other way round, in the board or through a mount.
    Change a reference that still names `/controls/<name>` to
    `/rules/<name>`; `board check` lists each typed reference that resolves
    to nothing.
  - In board-ops, `Plugin::fills`, `Plugin::moved` and
    `Plugin::renamed_types` are gone. `Board::drop_unnamed_fields` replaces
    `Board::mend`. Each board's index is rebuilt once.
- `min_board` in `.board/board.json` is an object with `version`, `board_id`
  or both, and the version alone decides which Board may write the board.
  - A plain version string, a date string and `built` are forms this Board
    cannot read. Reads work, and every write and sync is refused with
    `board::config::min_board_unreadable`. The refusal says to install a
    newer Board when one wrote the value, and otherwise to edit the file to
    the object form by hand, keep its `board_id` and commit the file with
    git.
  - A put or a batch that would give `.board/board.json` a `min_board` this
    Board cannot read writes nothing and is refused with
    `board::config::invalid`, whose help shows the object form. Before, a
    put of a plain string worked in a board without an id.
  - A board can no longer refuse a build by its commit date, and a build
    with no date no longer writes past a date floor with a warning.
  - `board --version` prints the version and commit, such as
    `board 0.1.12+dd1a2401c50e`, without `(built <date>)`. A build no longer
    reads `SOURCE_DATE_EPOCH`.
  - `board::config::board_too_old` names the running Board without a date
    and gives one step, to install the named release or a newer one.
  - `board plugin enable` stamps each schema it writes with the release that
    wrote it, also on a board whose `min_board` names no version or one
    below 0.1.10. On such a board, Board 0.1.10 to 0.1.12 then refuse their
    own `plugin enable` of that plugin with `board::plugin::schema_newer`
    when its schema differs, where before they put their older schema back.
    Board 0.1.9 and older refuse a stamped schema.

## 0.1.12 (2026-12-05)

- Upgrading: this release needs no step by hand. The first `board upgrade
  apply`, which the rules mod's session-start hook runs, raises
  `min_board` to 0.1.12. Signed approval rounds are off for every board
  until the owner lists it in `.config/board/signed-rounds.json`, so a
  board that needed a signed approval under 0.1.10 and 0.1.11 counts an
  unsigned one again, as the first entry below describes.
- Signed approval rounds are on only for a board the owner lists in
  `.config/board/signed-rounds.json`, beside the allowed signers file in
  the home the passwd entry names. Board never writes that file, and
  neither `HOME` nor an XDG variable moves it. An entry lists a board by
  its canonical root and its device and inode, and a board reads on when
  either matches. With no file every board is off: the changes gates count
  an answer whose `written_by` or `by.person` is set and a decision whose
  `by.person` is set, as in 0.1.9, and signed rounds count too;
  `changes round` asks nothing for such a record and lists it under
  `not_required`, and the questions pane drops it without a message. A
  file that is a link, is over 64 KiB, lists more than 1,000 boards or does
  not parse reads every board on with `changes::signed_rounds::unreadable`,
  and so does a run that finds no owner's home in the passwd entry, which a
  process can bring about for itself, and a change reached through a mount
  while the file lists any board. `board changes signed-rounds` writes
  nothing: it prints the board's state, why, stale entries and the line the
  owner adds to turn the board on. After the edit the owner runs `board -C
  <the board's canonical root> changes signed-rounds` and checks that the
  board reads on by its device and inode. When the file lists any board, a
  root path reached through a link reads on, and the gates take the root's
  identity when the plugin call starts and again after their last read,
  and refuse with `changes::signed_rounds::moved` when it changed or when
  the board that holds the change changed. Board opens the board by its
  path, so another folder at the path at any other moment is not caught,
  whoever renames the folder there: between the two checks, when the call
  writes, and, for a nested read-only call such as the `changes.next` that
  `github merge` runs, while its caller reads first. This is a stated
  limit. Board takes a root's identity without following a link at any
  component of its path. A linked worktree of a listed board, and a folder
  whose `.git` file names a listed board's git directory, read on, because
  Board also matches the common git directory of the repository it opened
  against each listed board's, waiting at most 2 seconds for the listed
  paths. A git directory whose `refs`, `refs/heads`, `packed-refs` or
  `objects` lead to a listed board's, or one that lies directly in a
  listed board's folder, reads on too, and so does one that holds any of
  those four as a symbolic link. A run whose environment sets a `DYLD_`
  variable, `LD_PRELOAD`, `LD_AUDIT` or `LD_LIBRARY_PATH` reads every board
  on with `changes::signed_rounds::unreadable`, because a loaded library
  could answer the passwd lookup with another home. Board walks to the file
  from the folder above the owner's home, and a home, `.config` or
  `.config/board` on another device than the folder above it, as a disk
  image attached there makes it, reads every board on with
  `changes::signed_rounds::unreadable`, naming the mount point. While the
  file lists any board or cannot be trusted, `board github push`, `github
  pr-create` and `github merge` read every board on, and so does every call
  they make. Only merge judges owner approval: in those calls the
  owner-approval check that a later phase carries from plan counts only
  signed approvals, and the gate also holds a `signed-approval` check,
  whatever the change's flow declares, which passes only when the owner
  signed an approval of the current plan revision or of an earlier one its
  lapse rules keep. So a change on the `small` flow, or on a stored flow
  version without an owner check, cannot merge without his signature.
  `github merge` without `--change` then refuses with
  `github::merge::no_change`, a `--number` its change does not record
  with `github::merge::other_pull`, and `github push` and `pr-create` refuse with
  `github::push::default_branch` when they would push GitHub's default
  branch, of origin's repository or of the one an `insteadOf` rewrite
  pushes to, or gh or git cannot name it; with no board listed all three behave as
  before. The owner's answers to the changes plugin's rounds and
  `changes.approve` now count in the `changes.next` that `github merge`
  runs, where they did not, because that call asks as the github plugin.
  `gh` and `git` run directly are outside these checks. A copy's other
  commands read off. The entries below describe a board that is on.
- `github pr-edit`, `github comment` and `github merge` must name the
  repository they mean, with `--change /changes/<name>`, a new
  `--repo <owner>/<name>`, or both. A call with neither is refused with
  `github::repo::required`. A call whose change's mount checks out,
  or whose `--repo` names, another GitHub repository than the checkout the
  command runs in is refused with `github::repo::differs`, naming
  both repositories; `github ci --change` is refused the same way. Both
  refusals come before the boundary check and before anything reaches
  GitHub. Before, these routes always used the checkout's repository, so a
  call from the wrong directory could edit, comment on or merge a pull
  request with the same number in another repository. Scripts that call
  `pr-edit`, `comment` or `merge` with neither flag must add one. When the
  change's mount cannot be read, the call warns with
  `github::repo::unchecked` and goes on.
- CI and the release's install check run a gitleaks built from the pinned
  8.30.1 source with Go's own regexp, as Homebrew builds it, in place of
  gitleaks' release archive. The archive's build runs RE2 compiled to
  WebAssembly and spends 0.2 to 0.5 s starting each process, about 1 s for
  each Board run that scans on CI; this build starts in milliseconds.
  `bin/install-gitleaks` needs Go, and the workflows cache its build.
- `plugin run` of a board's copy that customises a plugin shipping no
  starlark code refuses with `board::plugin::code_invalid`, as `plugin
  check` does, in place of `board::plugin::run_customised`, whose hint
  named a call that ignores such a copy.
- The `plugin copy` help says no built-in plugin ships starlark code yet,
  so a copy is refused until one does.
- The `projects::project::collides` hint says the project's name must be
  the task's file-name slug, alone or with a `-<n>` suffix, before either
  title is changed to match.
- The starlark runtime's crate is `board-plugin-runtime`, and its messages
  say "the plugin" where they said "the plugin code", such as "the plugin
  ran past its deadline of 2000 ms". The refusal codes are unchanged.

## 0.1.11 (2026-12-04)

- Upgrading: this release needs no step by hand. The first `board upgrade
  apply`, which the rules mod's session-start hook runs, enables the
  `workflow` plugin on a board whose `min_board` is below 0.1.11 and
  raises `min_board` to 0.1.11. The first command after the upgrade
  rebuilds the index once, since `board/plugin/v1` is a known record type.
- Board no longer ships the map, service-map, places, schedules and
  foreign plugins, their skills or the `board-schedules` Claude Code mod.
  Their commands, types and codes are gone. A board that still enables
  one of them lists it as not installed, a record of one of their types
  reads as degraded, and the next skills install retires their skills.
- `tasks add` no longer takes `--stands-for`, and `tasks.available` and
  `tasks.tree` no longer give `through`. `tasks/task/v3` drops
  `stands_for` and `priorities/list/v1` drops `foreign/ref/v1` from
  `covers`, in place.
- `priorities list` no longer gives `resolved` for a covered record.
- `projects show` no longer gives a `workspaces` section, and its task
  rows no longer give `through`. `projects migrate` writes the project of
  a task kept in a notes repository with no root task. It counts a project
  as one an earlier run wrote only when its name is the task's file-name
  slug, alone or with `-<n>`, its title is the task's, it lists no root
  task and its brief is the task's body, and it gives each such project to
  one task. It refuses a far task whose file name or title a project it
  did not write already has with the new code
  `projects::project::collides`, and the refused row gives a `hint`.
- Record schemas lose the shared shapes `Cron`, `CallName`, `Duration`,
  `TimeZone` and `WorkspaceId`, which only the removed plugins used.
- `board upgrade apply` names a machine as waiting for a release only from
  its notes in `/notes/`, and no longer from a folder under `/places/`.
- A plugin's capabilities can be starlark code that Board runs in its own
  process, with no files, processes, network or credentials, within a 64
  MiB heap, a 2 s deadline (up to 30 s by the capability's `timeout`), a
  30 s ceiling on the whole call that its nested starlark calls share, 128
  levels of nesting in a value Board writes, and limits on source, host
  data, writes and output (docs/plugins/starlark.md). These limits catch
  honest mistakes and are not a security boundary; a plugin is reviewed
  before its code is written to a board. A built-in plugin can ship its
  capabilities as starlark code, though no built-in plugin does yet; `board
  plugin copy --name <plugin>` copies such code into the board to
  customise, calls then run the copy and warn `board::plugin::customised`
  with its blob, and removing `/plugins/<plugin>/` restores the shipped
  code. `board plugin check` parses a plugin's code and checks each
  capability is defined, and `board plugin run` runs a board's own plugin.
  `board plugin list` shows each such plugin's blob.
- A plugin's starlark code never reads or writes `.board/`, `/effects/` or
  `/orders/`, or writes a type the plugin does not declare. Each commit a
  plugin's code makes ends with a `Board-Plugin: <name>@<blob>` trailer.
  The new refusal and warning codes are `board::plugin::code_invalid`,
  `code_missing`, `code_exists`, `run_memory`, `run_deadline`,
  `run_failed`, `run_output`, `run_host_data`, `run_writes`, `run_depth`,
  `run_customised`, `protected`, `undeclared_write`, `printed` and
  `customised`.
- `board upgrade apply` enables the `workflow` plugin on a board whose
  `min_board` is below 0.1.11, the first release that ships it, because
  the handoff skill reads its steps from `workflow`. A board already at
  0.1.11 gets no enable, and a rerun enables nothing more.
- A new built-in plugin, `workflow`, gives a skill the steps that go with
  it, keyed by the skill's name. `board workflow for-skill --skill <name>`
  prints the workflow that applies and its source: the board's own
  `changes/flow/v1` at `/flows/skills/<name>`, the default a Board skill
  ships beside its SKILL.md as `workflow.json` (`shipped`), or `none`. A
  board's copy replaces the default whole and works for any skill name;
  a copy in a mounted repository is ignored. A copy that does not read,
  whose `name` is not the skill's, or that sits at
  `/flows/skills/<name>.json`, warns `workflow::flow::unreadable` and the
  default applies. The call reports the word count of the block the mod
  adds, warning lines included, and warns `workflow::block::near_limit`
  when the block holds more than 680 words and
  `workflow::block::over_limit` when it holds more than 800, where the mod
  cuts it. `board skills install` leaves `workflow.json` out of the
  installed folder. `board init --personal` enables `workflow` after its
  six plugins.
- A new mod, `board-workflow`, adds a skill's workflow to the session when
  the Skill tool loads the skill, as one block of at most 800 words that
  names the skill and the source. A skill with no workflow gets nothing,
  and a failed or slow call (over 2 seconds) leaves the skill unchanged.
  A call over 1.5 seconds, or over the 2-second limit, shows a line in the
  session that names the next steps: run `board timing check`, and if only
  this call is slow, raise the mod's limits and reinstall it.
- Board's handoff skill is now `handoff`, in place of `handoff-records`.
  It keeps its records section, and its workflow holds the steps of a
  handoff: a worker pushes its work, records state in the board and sends
  the lead one line, and the lead keeps one current-state record within
  8,000 bytes. `board skills install` removes an installed
  `handoff-records` folder that carries Board's marker. It refuses every
  skill while a folder or symlink named `handoff` without Board's marker
  is in the skills directory, as for any skill name, and `board upgrade
  check` names that folder. The `board-handoff` mod's prompt, at 0.1.4,
  names the `handoff` skill's workflow and `board workflow for-skill`.
- Enabling a renamed plugin by its current name, on a board whose
  `.board/board.json` lists only a former name (such as `attention` for
  `orders`, or `controls` for `rules`), now writes the current name in
  place of the former entry, so the `board::plugin::former_name` warning
  stops. `upgrade apply` does the same when it enables such a plugin. The
  warning now says that enabling the plugin writes its name in place of
  the former one.
- `changes pr` writes pr.md also for a change that already records a pull
  request. Before, it returned the path of pr.md and the pull request's URL
  but wrote nothing, so the path could hold no file or an older body. It
  still returns no `gh pr create` command in that case; send the body with
  `board github pr-edit --number <n> --body "$(cat <file>)"`. Such a change
  whose tickets include a `github/issue/v1` record now refuses with
  `changes::pr::not_migrated`, as a change without a pull request already
  did.
- The small flow's `not-small` check at build also reads the repository's
  `/rules/<repo>/gate-paths` rule, so a small change whose diff edits gate
  code misses it and is told to reflow to the development flow, where a
  plan says whether it tightens or loosens a gate. A repository with no
  gate-paths rule passes that part of the check. A change already
  following an older version of the small flow keeps it until
  `changes reflow`.
- Board no longer ships the `flow` skill. The `changes` skill now says how
  to turn a request such as "/flow plan this and stop" into one
  `changes run --inline true` call, so it covers what the `flow` skill did.
  `board skills install` removes an installed `flow` folder that Board
  wrote, and leaves one a person wrote.
- The `changes` skill's build guide says how to open a pull request: run
  `changes pr`, which writes the body to the change's pr.md, then run
  `board github pr-create` with `--title` and `--body` from the checkout,
  in place of the `gh pr create` that `changes pr` prints.

## 0.1.10 (2026-12-03)

- A release installs gitleaks on each runner before its install check, which
  runs `board put`, so a tag publishes again. `bin/install-gitleaks` pins
  gitleaks' Intel macOS archive and installs it to `/usr/local/bin`, where
  board on an Intel Mac looks for it.
- A plan may answer `gates` none, tightens or loosens, and leaving it out
  answers none. In the development flow, a plan whose paths reach the
  repository's `/rules/<repo>/gate-paths` rule cannot answer none; a plan
  that tightens or loosens a gate says how under Gate changes; and a plan
  that loosens one waits for the owner's decision or answer, which a
  decision an agent wrote does not replace. At review and land, a diff that
  edits gate code fails while the plan answers none. A repository with no
  gate-paths rule passes those checks, and `changes brief` warns
  `changes::brief::no_rule`. A change already in flight keeps its stored
  flow until `changes reflow`. A Board release before this one cannot read
  a plan record or a stored flow that gives `gates` and reports it as a
  parse failure, so a plan should give `gates` only once every machine
  that reads the board runs this release.
- An owner approval lapses when a later revision of the plan changes its
  `gates` answer or its Gate changes section; a `gates` answer left out
  compares equal to none. Such a revision written in build, review or land
  also brings the change back to the owner, as an added source path does.
  `changes ask` on a plan that loosens a gate
  quotes its Gate changes section in the question, and the approving
  option names that section.
- `changes plan` no longer warns about a section that a check asks for
  only under answers the plan does not give, and `changes brief` names
  several missing rules in one `changes::brief::no_rule` warning.
- The development and small flows' land gate has a `review-covered` check,
  so `board github merge --change` refuses a head that has a commit no
  attached review report covers. The check counts commits as `board review
  covered --change` does, and both now use one implementation. Its detail
  names the range still to review and up to 20 uncovered commits. A commit
  the review gate's rules admit, such as a counted fix commit, a clean merge
  of the followed branch or a record-paths edit, still passes, and `review
  covered` lists each one in a new `allowed` output. A change keeps the
  flow version it stored when it started, so a change started before this
  release has no `review-covered` check and lands and merges without it.
  Such a change takes the check once it moves to the current flow, with
  `board changes reflow --path <change> --flow development`, or `--flow
  small` for a small change; a change started after this release has it
  from the start.
- A fix commit that a `changes/fix/v1` names counts in the land check only
  on the first-parent chain after the head of the report the record
  answers, and only before the first commit that a report with a critical,
  high or medium finding reviews. A report of that kind at the same head
  as the answered report ends the fix round before it starts.
- A chain of review reports linked by `follows` covers every range in the
  chain when its last report approves the head with no critical or high
  finding.
- A review finding with no severity now blocks coverage in `board review
  covered`, as a critical or high finding does.
- A `changes/fix/v1` now counts only when its report has no critical, high
  or medium finding, so a fix of a medium finding needs a review of the fix
  range.
- `board review covered --change` no longer needs `--base`; it defaults to
  the branch the change's mount follows.
- `board projects new --name <slug> --title <title>` writes a project at
  `/projects/<name>.md` and a one-line README.md in each of its `tasks`,
  `decisions`, `questions`, `evals` and `skills` folders, in one commit,
  with optional `--parent`, `--repositories`, `--tasks` and `--brief`.
  `board projects edit --path <project>` changes a project's fields and
  keeps its brief. Both refuse, writing nothing, a taken name, a parent
  outside this board or one that makes a cycle, a repository that is not a
  `board/repo/v2` record, a root task that is not a local v3 task with no
  parent and no other project, and `paused` or `dropped` without a reason.
  `board projects check` lists folders with no project record, v2 project
  tasks, root tasks with a parent, tasks two projects list and parent
  cycles, and exits 1 when it lists any.
- `board projects migrate` proposes a project record for each v2 project
  task in this board and the notes repositories it mounts directly, as a
  `projects/proposal/v1` that `--out` stores for editing, and `--plan
  <path> --yes` applies the edited proposal. A folder pairs with a task
  only through a typed reference, such as a decision's `refs`, and never
  by title; when two tasks claim one folder, neither pairs and both list
  it as a candidate. A task in a notes repository gets a local stand-in. An
  entry whose task changed since the proposal is refused alone, and a run
  that stopped before a notes repository's commit finishes on the next
  run. References through a `/projects/<name>` pointer are rewritten to
  its target, and the output names the `board rm` that removes the
  pointer.
- `board tasks add --kind project` is refused with
  `tasks::add::project_kind`, whose hint names `board projects new`, and
  `board tasks migrate`'s refusal of project tasks names `board projects
  migrate`. On a board that enables projects, `plans.ask` and
  `plans.decide` warn `plans::project::no_record` when the project they
  name has no record, and still write.
- `board projects list` gives each project's `reason`, its
  `repositories`, and in `counts` its open and done tasks, read through
  `tasks.tree` as `show` reads them, and its answers. `board projects
  show` gives an `answers` section, newest first with each question's
  text, which `records` no longer holds; each child's open tasks and
  waiting questions; who made each decision; each task's holder, due day
  and first body line; the mounts of this board that read each
  repository; and a `workspaces` section from `places.list --project`.
- `board projects list` gives a null question count, and `show` an
  unavailable `questions` section, when `plans.open` stops at its limit
  and leaves questions out.
- `board init --personal` suggests `board projects new` for a first
  project.
- A rule can require that files contain a pattern, can leave named files
  out of a pattern rule, and can budget lines or each directory. These
  are additions to `rules/rule/v2`. A `contains` checker names a file of
  regular expressions, one per line, that the files the rule reaches must
  match, judged in each repository on its own as an exists rule is: with
  `each` true every file must match every expression, and with `each`
  false, the default, some file in each repository must match each one.
  A contains rule is missing in each repository it names where its paths
  reach no file, and leaves out and counts binary files. `board rules
  check` lists contains rules in a new `contains` list, with each lacking
  expression's line in the pattern file and the files (for `each`) or the
  repositories that lack it, at most 20 of each with a count of the rest,
  and never quotes the expression. A check of a folder inside a
  repository judges a contains rule by every file it reaches in that
  repository. A pattern checker's optional `except`
  holds GLOB patterns, from the board's root like `paths`, for files the
  pattern does not apply to. A budget's `unit` can be `lines`, counting
  each newline and a last line with none, which a tree rule's `unit` also
  admits, and its `per` can be `directory`, which holds each directory
  that holds a reached file to `max` by the files directly inside it and
  lists each directory over in `over`. `board rules evaluate` applies a
  contains rule to each part and a lines budget to its text. In
  `rules/report/v3` a contains rule's result is `within`, `missing` or
  the new `lacking`, with each row's new `lacking` list and a `lacking`
  count in each group. The rules Claude Code mod lists contains rules in
  session context, with every expression found, the number lacking, or
  the repositories missing.
- A workspace joins a project through places. `board places attach-project
  --project <name>` writes a `places/workspace-project/v1` record at
  `/places/<machine>/<workspace>/projects/<name>`, finding the workspace as
  `attach` does. It takes the project's name or `/projects/<name>.md`, and
  refuses with `places::project::not_found` unless the project is a
  `projects/project/v1` record or a folder under `/projects/`, and with
  `places::project::wrong_type` when the path holds another record type.
  `board places detach-project` removes the join. `board places here` names
  the workspace that holds the caller's directory, its id, and its change
  and project joins, with a null workspace outside every one. `board places
  list` gains `projects`, `projects_total` and `projects_truncated`, one row
  per project join with the project's title and status, and `--project`
  keeps one project's joins. `list` now leaves out joins whose workspace is
  archived, change joins included, and counts only the rows it shows;
  `--archived` lists them as before.
- A new built-in plugin, `projects`, reads projects. A project is a
  Markdown record at `/projects/<name>.md` whose frontmatter is a
  `projects/project/v1` record and whose body is its brief: `title`,
  `status` (`active`, `paused`, `done` or `dropped`), a `reason` that
  `paused` and `dropped` require, and local references to its `parent`
  project, its `repositories` and the root `tasks` of its task trees. Its
  members are the records under `/projects/<name>/`. `board projects list`
  lists the projects of this board and of the boards it mounts, each with
  its board, parent, realm, counts and last activity, and names each
  project record that cannot be read with Board's code. `board projects
  show --path <project>` gives one project with its ancestors, children,
  repositories, task trees with each task's depth, waiting questions,
  decisions and other records in its folder. A root task that stands for a
  task in another board shows that task's title and status in `through`.
  A section whose plugin is refused, such as `tasks` when that plugin is
  not enabled, is `{unavailable: <code>}`, and `changes` and `evals` are
  unavailable until changes and evals name their project. The type changes
  in place until a project view reads a real build; the capabilities and
  codes are frozen. The codes `projects::changes::unlinked` and
  `projects::evals::unlinked` are frozen too, because the released list
  takes every code Board ships, so they stay listed after changes and
  evals name their project and `show` stops returning them.
- Code marks each owed shortcut with a comment that names the obligation
  and the next step, written in docs as `owed: <rule path> - <next step>`.
  `board rules check` gains an `owed` section and fails with
  `rules::owed::orphan` when a marker names no obligation that lists its
  file or gives no next step, with `rules::owed::unmarked` when a file
  an obligation lists holds no marker, and with `rules::owed::deleted` when
  every file an obligation lists is deleted while the obligation remains.
  A marker that no obligation answers is an orphan only for a board that
  holds its rule path or another rule in the same folder, so another board
  that mounts the repository does not fail. A repository that holds
  markers carries the adoption line `owed: adopted` as a comment in any
  file, and fails with `rules::owed::undeclared` until it does; the line
  stays when the last marker goes, so a discharge that removes it while
  the obligation remains still fails. A listed file with comment syntax
  that is deleted beside a listed JSON file fails as deleted. A mounted
  repository with neither a marker nor the adoption line only warns, with
  `rules::owed::not_adopted` in the owed section and no session warning.
  `board rules owed
  --path <path>` lists each obligation with the file and line of each of
  its markers. Board's own obligations carry their markers, so
  `board rules check --path` on Board's repository passes the new section.
- A new Claude Code mod, `board-schedules`, fires Board schedules through
  Claude Desktop scheduled tasks. At session start and every hour after, it
  makes one `board-<name>` task match each schedule meant for Claude Code
  on this machine: it creates the missing ones, rewrites the changed ones,
  and deletes those whose schedule is gone or done. A schedule fires in one
  Desktop account, the one whose session created its task, and a schedule
  that comes back after its task was deleted gets a fresh id such as
  `board-<name>-2`. It never rewrites or deletes a `board-` task it did not
  create. When a scheduled task's session ends its turn, the mod records
  the run with `schedules.ran`, recognising the run by its scheduled-trigger
  origin, the app's task tag and a token written into the task's prompt. A
  run started with "Run now" counts as the schedule's run. A cadence
  that a cron in the machine's zone cannot express is named in the status
  line and left unmirrored. Install it with `claude plugin install
  board-schedules@board`.
- `plans.answer` accepts a later, different answer to an answered question.
  The new answer becomes the answer record's current choice, words and time,
  and the record's `earlier` list keeps each answer it replaced, oldest
  first. The same option and words still return `already_answered` and write
  nothing. A question with an answer at another path, or with several, is
  still refused with `plans::answer::already_answered`. An earlier
  answer's time is kept in UTC, ending in `Z`.
- Each board has an id of its own: 26 lowercase Crockford base32
  characters of random bits, held as `board_id` in the `min_board` object
  of `.board/board.json`, beside `version`, `built` and `ids`. `board
  upgrade apply` writes it in the same put that raises `min_board`, and
  `board init` writes it into every new board, so no one writes it by
  hand. A board that holds an id keeps it, and a put of `.board/board.json`
  that drops or changes it is refused with
  `board::config::board_id_changed`. A Board from before this release reads
  a board whose `min_board` holds the id and refuses every write and sync
  with `board::config::min_board_unreadable` until it is upgraded.
  `board id show` prints the id, or says the board holds none; its
  `--apply` writes one only for a board that holds none, such as one an
  older Board made, and prints `board/id-show-report/v1` with `--json`.
  A built-in plugin reads the id through `Host::board_id` and
  `Host::board_id_at`. A sync whose merge would replace the id a clone
  holds, such as when two clones each drew one before either pulled, is
  refused before HEAD moves: a plain sync with
  `board::config::board_id_changed`, and a guarded sync, which autosync
  runs, with `board::sync::conflicted`, since both sides changed
  `.board/board.json`. A merge that takes settings holding no id, such as
  ones an older Board changed before it pulled the id, keeps the id the
  clone holds. A
  `board_id` that is not an id keeps reads working and refuses writes with
  `board::config::min_board_unreadable`. `board upgrade check` prints the
  id beside the floor.
- Autosync names each board by its id, or by its canonical directory when
  it has none, never by its folder's name, so two boards in folders of one
  name keep their own status and task. Each status entry gains `board_id`
  and `path`, and a failing board's task ends with `Board id: <id>`, or
  `Board path: <path>`. A task written before this release is found once
  by its title and rewritten with that line, and a status entry written
  before this release is matched by the board's name once.
- `share to` prints the destination's board id as `board`, and its `next`
  command passes it as `--board <id>`. A write whose `--board` names an id
  the destination does not hold is refused with `share::to::other_board`
  before anything is written.
- `board uri --by-id <path>` prints `board://~<id>/<path>`, which names the
  board by its id in place of its origin. `check`, `get`, `ls`, `refs` and
  `uri` resolve such a URI to the board that holds the id, and a board with
  no id is refused with `board::uri::no_board_id`.
- A plugin command's `--help` lists each input property that goes only on
  stdin on its own line, with the description its input schema gives it,
  so `board changes plan --help` explains `answers`, `considered` and
  `owed`. A property with no description is listed by name.
- The changes skill is a short entry file that names a guide leaf for each
  part of the work: `guide/plan.md`, `guide/build.md`, `guide/owner.md` and
  `guide/land.md`. `board skills install` writes every file under a
  plugin's `guide/` folder beside that plugin's skill. The changes, github,
  artifacts, tasks, share, notes and handoff-records skills no longer
  repeat what a refusal's message, a gate's remedy, a phase's instruction
  or a command's help already says.
- `cargo xtask lint` holds each Markdown file under a plugin's `guide/`
  folder to the skills budget, as it holds a skill's body.

- The changes gates count an answer or a decision as the owner's only when
  the owner signed it: an approved `changes round` names it with its current
  content. A signed `changes.approve` counts only as the owner's approval
  of the plan revision it names, for owner-approval and for flow-authoring's
  owner-confirms. An answer's
  `written_by` and a decision's `by.person` no longer pass an owner check.
  `changes round --records <path>...` asks the owner to sign up to 20
  answers and decisions with one Touch ID, and `changes round --unsigned
  true` lists the attached ones no signature covers. The questions pane
  asks one round of the answers it recorded when its list empties or the
  owner presses "Sign answers". A round binds each answer's question too, so
  rewriting the question voids it, and a round counts only when every item,
  rebuilt from the current records, is the one the owner was shown.
- Past plan, an approval no round covers yet still lapses when a revision
  adds a path that is not a test, doc or CHANGELOG path, and a change with
  no approving answer or decision attached at all waits on the owner.
- Owner checks read what an answer means only from typed fields of the
  option it chose. `plans.ask` writes a `plans/question/v2`, whose options
  may carry `approves` (the plan revision choosing it approves), `clears`
  (each UX difference it accepts, by conformance record and difference
  `id`) and `refs` (the understanding checks, flow drafts, evals and mockup
  versions it concerns), and refuses a field that names no record, a record
  of another type or an unknown difference id with
  `plans::ask::unread_reference`, `wrong_reference` or `unknown_difference`.
  `plans.answer` and the questions pane write a `plans/answer/v2`. A
  decision approves or signs off only what its `decides` names.
  `changes ask` fills `approves` and `refs` itself. No gate searches an
  option's, a question's or a decision's text for a path any more, except
  a waiver's `<change>#<check>`, so an answer to a `plans/question/v1`
  approves, clears and agrees nothing.
- A round, and a signed `changes.approve`, binds the plan revision an
  answer's `approves` or a decision's `decides` names, by its record and
  the SHA-256 of its text, and the understanding check, flow draft, eval,
  mockup version or conformance record its typed fields name, so editing
  any of them after the owner signs voids the approval. An approval counts
  only when its round binds the revision it approves. A typed field that
  names a record the board holding the answer does not hold refuses the
  round with `changes::round::unbound`.
- A round's lines hold at most 1,200 characters together, which the owner
  can read in the signer's 20 seconds, so a long list takes several rounds.
  Each line shows who wrote its record and the chosen option's typed fields
  in full, and `changes round` refuses a record whose shown text holds a
  character Board's paths refuse as hidden, such as a control,
  bidirectional or zero-width character, with
  `changes::round::hidden_character`. `changes approve` refuses an answer
  the owner could not read whole with `changes::approve::too_long` or
  `changes::approve::hidden_character`, and refuses with
  `changes::approve::unshown` an answer whose option sets `clears`, or
  `refs` naming a record its statement does not list. A line shows each
  typed path with a backslash doubled and any unusual whitespace, invisible
  or format character, or space beside a comma or slash escaped, so two
  different paths never read the same and one path never reads as two. The
  questions pane halves a round of several answers refused for a reason
  asking again cannot fix, including an answer that is gone or no longer an
  answer, and drops an answer no round can name on its own from its queue,
  so the answers after it are still asked.
- A conformance difference clears only when the owner's signed answer chose
  the `accept` option of a question that blocks the change and whose
  `clears` names the conformance record and the difference's new optional
  `id`. A question whose answer chose another id, such as `keep`, clears
  nothing. The detail names why a difference still blocks
  with a `changes::ux::question_*` or `changes::ux::acceptance_*` code. A
  conformance record that gives two differences one `id` clears none of
  them (`changes::ux::repeated_difference`), and `plans.ask` refuses a
  `clears` entry naming such an id with `plans::ask::repeated_difference`.
- A signed decision counts for a check whose `where` names `owner_signed`
  only when its round binds each flow draft or eval its `refs` name, so a
  decision kept in a mounted board adopts nothing in this board.
- `board call rules.check --path /` is faster. It reads the files each
  rule's `applies_to` reaches from the references the index already keeps
  for the rule, through the same snapshot as its other queries, in place of
  a second snapshot of the whole board. A rule the index keeps no
  references for is still answered through `refs`. The output is unchanged.
- A task can stand for a task in another board. `board tasks add --title
  <t> --stands-for <path>`, with the far task's path through a mount,
  writes a foreign reference to it with `foreign.add`, or reuses the one
  there is, and writes the task in the board's own tree with a new
  optional `stands_for` field naming it. `board tasks available` and
  `board tasks tree` give each task a `through` row read live with
  `foreign.resolve`: the far task's state, path, title and status, or
  `{"unavailable": <code>}` for a stand-in whose reference does not
  resolve, while the others still resolve. A stand-in's status follows the
  far task's until it is marked done or dropped locally; a far status
  other than open, done or dropped leaves the local one and sets
  `through.status_ignored`.
  `tasks/task/v3` gains `stands_for` in place, and a board that still
  holds the earlier copy of that schema refuses a task that carries it
  until it holds the new one.
- A rule can hold a docs tree to a word or byte budget for each folder
  level, and can require that each repository it names holds one of its
  files. A tree rule counts only `.md` files as docs, so an image under
  docs/ is not measured. These are the `tree` and `exists` checkers of a new rule type,
  `rules/rule/v2`, which is `rules/rule/v1` with the two checkers; Board
  reads both, and a v1 rule reads as before. From a repository's root,
  DOCS.md is level 1, docs/<a>.md level 2, and so on, a folder's README.md
  counts at the folder's level, a doc deeper than the rule's `levels` is
  too deep, and `exclude` leaves files out, such as `docs/decisions/*`.
  With `links` on, a tree rule also lists each doc that no chain of
  relative Markdown links from DOCS.md reaches and each relative link
  whose target is missing; a link inside a fenced code block is never
  followed. `board rules check` lists both kinds in a new `trees` list,
  at most 20 findings a row with a count of the rest, and any finding makes
  `passed` false. An exists rule's row appears under any checked path that
  holds a repository it names, even when no file matches. The rules Claude
  Code mod shows a tree rule as
  `(now 3 docs over budget, 2 too deep, 5 unreached in 14 repositories)`
  and an exists rule as `(now every required doc exists)` or
  `(now missing in 2 of 14 repositories)`.
- `board rules report` prints `rules/report/v3`. Its rows give a pattern
  rule's matches in `findings` and its result as `within` or `matched`,
  where v2 gave `written`; a tree rule's `over_level`, `too_deep`,
  `unreached` and `broken_links`, with the result `over`, `unlinked` or
  `within`; and an exists rule's `missing`, the repository's name, with
  the result `missing` or `within`. A pattern rule whose file cannot be
  read or whose expression is invalid is one `unreadable` row, and the
  report still answers. Board still ships the `rules/report/v2` schema for
  readers of older reports. A reader of the report, such as a dashboard,
  must accept `rules/report/v3` before a release with this change reaches
  the CI runs that publish reports.
- The new `foreign` plugin writes foreign references, `foreign/ref/v1`
  records at `/foreign/<slug>` that stand for a record in another board, a
  page, or a thing that is only named. `board foreign add --title <t>
  --target <path>` names a record in a mounted board by its repository
  record and its stable id, never its path, and writes the repository
  record when the board lacks it. `--target` works only for a record that
  has an id, and records get ids only from the record-ids backfill, which
  a later release brings, so until then a reference names a page or a
  named thing. The boundary checks the title, slug, description, url and
  the far board's remote before anything is written. `board foreign resolve` reads each
  reference's far record live, so a rename or a move there keeps it
  resolved, and `board foreign list` lists them with how many local
  records name each.
- A priorities entry's `covers` may name a foreign reference, and
  `board priorities list` shows its resolved row. The `priorities/list/v1`
  schema gains the type in place. A board that still holds the earlier
  copy of that schema refuses priorities calls with
  `board::plugin::schema_differs` until it holds the new one.
- Board has a built-in `service-map` plugin. `board service-map publish`
  reads each checkout's needs and provides with `mxv needs` (mxv 0.10.0 or
  later) and writes them as `service-map/need/v1` and
  `service-map/provide/v1` records under `/service-map/repos/<remote>/`,
  where `<remote>` is the repository's remote in Board's identity form,
  such as `example-org/app` for a GitHub remote, replacing that
  repository's records in one commit. `--repo <dir>` names a
  checkout, and `--mounted` reads the checkout of every repository the
  board mounts under `/repos`. `board service-map list` prints each need
  with its status, `met`, `unknown_from`, `unpublished` or `contract`, and
  each provide no need names. No record holds a variable's value or a
  secret reference.
- `board rules check` applies each pattern rule that names `paths` to the
  files it covers under the checked path, and lists it in a new `patterns`
  list with the number of files read and the first 20 matches, each with
  its file, line and matched text, and how many more there were. A match
  makes `passed` false. In a Markdown file, lines inside a fenced code
  block are skipped, so sample output in a fence is not reported; line
  numbers stay those of the file. Before, `check` listed a pattern rule as
  stated and gave it no verdict. The rules Claude Code mod shows such a
  rule as `(now 3 matches in 14 files)` or `(now no match in 14 files)`.
  `rules evaluate` still reads every line of a part, fences included.
- `board call changes.open` and every changes word that reads a change's
  attached records answer faster: the gather of those records looks up
  each named path instead of reading every record on the board. The output
  is unchanged.
- `board handoff write`, its settling and `board handoff adopt` group
  records by the board that holds them as well as by kind, subject and
  role. A write for `/projects/lead` in a board that mounts another board
  with a current `/projects/lead` handoff now succeeds and leaves that
  record current; before, its put tried to supersede the mounted record and
  was refused with `board::put::through_mount`. `board handoff show` without
  `--role` prints the newest current record that has no role, and warns
  `handoff::show::several_current` only when one board holds two current
  records with the same role. When only records with a role are current,
  it refuses with `handoff::show::none`, whose hint names each role's
  `--role`, and `--kind` when the kind asked for is not handoff.
- A commit after a review that edits the change's lifecycle doc keeps the
  review counting only when the doc is a Markdown file. When the lifecycle
  record names another kind of file as its doc, such as a crate's
  `src/lib.rs`, a later commit that edits it needs a review of the head, and
  the review check's detail names the doc and says it counts only as a
  Markdown file. The Review line of `changes pr` says the same.
- `board github push`, `pr-create` and the pre-push hook scan every binary
  file a commit changes except fonts and images (`woff2`, `woff`, `ttf`,
  `otf`, `png`, `jpg`, `gif`, `ico` and `webp`, in any case), so a token or
  a private name inside a SQLite fixture, a PDF or a zip is refused. Since
  0.1.2 such a file was left out when most of its bytes were NULs or not
  UTF-8. `binary_skipped` and the hook's warning now list only fonts and
  images. A commit whose diff is larger than 16 MiB, the most the boundary
  reads from git, is refused with `github::push::too_large`, which names
  the commit and the limit; it used to fail with `github::git::failed`.
- A board sets its WIP limit in a `changes/settings/v1` record at
  `/settings/changes`, whose `wip_limit` replaces the default of five; a
  bad record refuses moves into build with `changes::wip::bad_limit`.
- `board upgrade check` prints the running Board, the newest release, the
  board's `min_board`, each enabled plugin whose stored schemas differ, the
  steps a session may take, and the notes in `/notes/` from the last 14
  days. It finds the newest release with `git ls-remote` and keeps the
  answer for 24 hours. Board prints the install step and never runs it.
  Check names `board upgrade apply` while the board's `min_board` is below
  a release build's version, so a rerun follows an apply that refused, and
  names `board skills install` while a Board skill in `~/.claude/skills`
  differs from the running Board's. When a folder that is not Board's sits
  at a shipped skill's name, check names no install step and says in its
  `notices` that only the person may move that folder.
- `board upgrade apply` enables each plugin whose schemas are older, runs
  the release's migrations, and then raises `min_board` to the running
  release unless an enable or a migration refused. It writes this machine's
  note at `/notes/<date>-board-<version>-on-<machine>.md` and names each
  machine with no note for this release, which installs it before it writes
  the board again. A Board below `min_board` still reads, and its refusal
  names the install step. On a board with no `min_board`, the first apply
  enables `rules`, `changes` and `github` and runs the github plugin's
  migration. Apply stamps the schemas it enables only when the `min_board`
  it found is at or above 0.1.10; below that it writes its note, naming the
  plugins it enables, before the first enable. On a board below 0.1.10,
  while a recent note names a newer release, apply leaves the plugins that
  note planned to enable, runs no migration and leaves `min_board`, and
  check names the install step, so an older Board never replaces a newer
  release's unstamped schemas. A note dated after today holds no such
  guard, and apply dates its note by the UTC day. Apply never lowers a `min_board` that
  another machine raised after the board was opened, and refuses with
  `board::put::stale` when it finds one it cannot read.
- `plugin enable` stamps each schema with `x-board-release` once
  `min_board` is at or above 0.1.10. A Board that finds a schema stamped by
  a newer release runs the call against it and warns with
  `board::plugin::schema_newer`, and `plugin enable` refuses to replace it.
- The rules mod's session-start hook runs `board upgrade apply` on a release
  build when check names it, and its block gives one line saying what apply
  did, each other step, and each note another machine left that this machine
  has not shown.
- Upgrading: this release needs no step by hand. The first `board upgrade
  apply`, which the rules mod's session-start hook runs, enables each plugin
  whose stored schemas are older and raises the board's `min_board` to
  0.1.10. The first run of this build rebuilds the index once for its new
  format. Board now needs gitleaks 8.27.0 or later at Homebrew's path,
  because `board put` scans every write. The crumbkit tap's `board` formula
  depends on gitleaks, so installing or upgrading Board with `brew` installs
  it too.
- A board's record ids turn on only when its `min_board` is an object that
  holds `"ids": true`, such as `{"built": "2026-12-02T00:00:00Z", "ids":
  true}`, which `board id backfill --apply` will write. A `min_board` that
  names a date at or after 2026-12-02T00:00:00Z without the key no longer
  turns ids on, so raising `min_board` for another reason gives no record
  an id and adds no `board::id::missing` to `board check`. An `ids` that is
  not true or false makes the `min_board` one Board cannot read, so writes
  are refused with `board::config::min_board_unreadable` and reads still
  work. Board 0.1.9 and older builds read any `min_board` that holds `ids`
  that way too, so they cannot write a board whose ids are on, whatever
  their build date.
- A pending effect and an answer that Board writes into a personal board
  whose ids are on refresh the index kept in the run's cache, as other
  puts do, rather than building an index of the whole board in memory. An
  effect or an answer that holds an `$id` reads as its type, so `board
  answer` and a plugin's `board decide` work in such a board.
- `board check` reports `board::repo::path_mismatch` and
  `board::repo::duplicate_remote` for repo and repository records that
  hold an `$id`, which it skipped before, and a clone finds its board
  through a repo record that holds one.
- Board has a built-in `preferences` plugin. It keeps the owner's
  preferences as `preferences/preference/v1` Markdown records at
  `/preferences/<name>.md` in any board, each with optional `when`
  conditions on the session's board, repository, owner and path, and an
  optional `refines` naming the preference it narrows. `preferences load`
  gives the preferences that apply to the calling session from its board
  and the personal board, shows only the most specific member of a
  `refines` chain, marks two refinements of one preference that both apply
  as conflicting, and writes them as one block of at most 45 lines and
  9,000 bytes. `preferences find` ranks preferences by shared words,
  `preferences write` adds or replaces one, requires `when` or
  `everywhere` so the writer says where it applies, and refuses a
  credential, a refinement that does not narrow its parent and a near
  subject without `replaces` or `new`, and `preferences migrate` lists the
  untyped preference files of a board, refuses in the dry run each file
  Board's check would refuse or that holds a line the standard layout has
  no place for, naming the line, and, with `--yes`, rewrites them all in
  the layout `write` renders, on each file's own date, in one
  commit. `when.board` names a board by its id, so two boards whose
  folders share a name stay apart. A session in a directory that no board
  holds, or in a board that holds no id, gets no board facet, so only the
  preferences that name no board apply there. The `board-preferences` Claude Code mod adds the
  block at session start. A board that does not enable the plugin reads
  its preferences as before. `preferences.load` has a 100 ms session-start
  budget in `board timing check`.
- Sync reads conflict records and records of a type whose schema both
  sides changed when they hold an `$id`. When two clones merge each
  other's conflict, sync now corrects the `kept` of a conflict record
  that holds an `$id`, and keeps that `$id`, well-formed or not; before,
  such a record was skipped and kept a stale `kept`. A local record judged
  against a schema both sides changed is judged without its `$id`, so a
  schema that denies unknown fields no longer lists every such record
  with an id in `failing`, and a guarded sync, such as autosync's, no
  longer names such a record among the paths it refuses on.
- In a board whose ids are on, sync gives each conflict record it writes
  under `conflicts/` a fresh `$id`, so `board check` no longer reports it as
  `board::id::missing`, and a conflict record without an `$id` whose `kept`
  sync corrects gets one too. The record keeps the name it had without an
  `$id`, and a record already at its path is still kept as it is. In a board
  whose ids are off, sync writes the same bytes as before.

- Board ships a `suite-loop` skill, which `board skills install` installs.
  It sets up a weekly Claude Code Desktop scheduled task whose prompt runs a
  suite, records the run, opens one task for each failing case, closes the
  task when the case passes and drops it when the suite no longer lists the
  case. The scheduled firing stops when a run was recorded less than six
  days ago. A session that starts more than 15 minutes after the scheduled
  time, such as Run now or a catch-up run, counts as started by hand and
  records even within six days, and so does a session whose prompt has no
  scheduled day and time filled in. A `runs/suite/v1` gains the optional
  `runner` and `standard` fields, which say how a program runs the suite,
  and a `runs/run/v1` result gains the optional `task` reference to the
  task that tracks its case. The apply-standard skill writes `runner` and
  `standard` for a standard file stored in the board.
- `board search` matches every entry of the board and its mounts, not only
  typed records. A word matches a Markdown file's first heading and its
  prose after any frontmatter, a Markdown record's prose, and the text of a
  JSON file with no `$type`, up to 64 KiB of each; any other file matches by
  its path. An untyped entry is titled by its first heading or its file
  name, and the text output prints `doc` as its type. `type:doc` matches
  entries with no `$type`, and `path:/notes` matches entries whose logical
  path starts with the characters `/notes`; a value without a leading `/` is refused with
  `relative_path`. Results of equal rank, and a query of filters alone,
  come newest first. A `--after` cursor printed by an older build is
  refused; run the search again. A word of three or more characters finds
  its texts through `texts_fts`, a trigram index of the prose, and matches
  a text in any Unicode case; a shorter word scans the prose. The index
  directory is created with mode 0700, or set to 0700 when an older build
  left it readable by others, and the index file and its journals with mode
  0600, because the index keeps the board's prose. Every
  connection to the index maps up to 1 GiB of the file into memory, so a
  warm query reads its pages with no system call each. The index
  format is 33, so the first run of this build builds a new index.
- `rules for-path`, `rules for-paths` and `rules check` also list the
  rules a mounted repository holds itself, such as
  `/repos/board/rules/one-resolver`, beside the board's own. Each such rule
  belongs to the deepest mount that holds it, and its `paths` run from
  that mount's root. `for-path` reads the mounts that hold the asked path,
  `for-paths` the mounts each file or each pattern's literal prefix can
  reach, and `check --path P` the mounts that hold P and those nested
  beneath it, so `check --path /` lists the same rules as before. When the
  board holds `/rules/<mount name>/<rest>` and the mount holds
  `<mount>/rules/<rest>`, only the board's copy is listed, and its new
  `shadows` field names the repository's copy. A repository's rule Board
  marks degraded fails `check` at its mount with `rules::rule::degraded`,
  as a board rule does, and `for-path` leaves it out. When Board cannot
  read a mount it would read, the answer adds a warning coded as Board
  codes the mount, such as `board::mount::commit_missing`, and `check` does
  not pass; `for-path` and `for-paths` gain an optional `warnings` list.
- The changes gates that name a rule `/rules/{repo}/<name>`, such as
  `lifecycle-declared`, `lifecycle-paths`, `not-small` and the review
  check's record paths, read the board's copy when the board holds one and
  otherwise the copy at `<mount>/rules/<name>` in the change's repository.
  A passing check that finds neither names both places. A board copy that
  Board marks degraded is never replaced by the repository's copy.
- The new built-in `handoff` plugin keeps handoffs, research reports, retros
  and role state as `handoff/doc/v1` Markdown records beside their subject,
  each `current` or `superseded`. `board handoff write` writes one, fills
  `$type`, `by`, `written` and `status`, prints its path, and marks the
  current handoff or role state with the same kind, subject and role
  superseded in the same commit; a research report or retro supersedes
  another only when `--supersedes` names it. `board handoff show` prints the
  current record with its body, `board handoff list` lists the current ones
  and `--all` adds the superseded. `board handoff adopt` gives existing
  Markdown files the frontmatter where they lie, keeping each body byte for
  byte below the frontmatter fields it carries into it, and `--dry-run`
  prints what it would write with notes for the owner to check. Two writes,
  or an adopt and a write, for one subject and role at once leave one
  current record. The plugin's skill is `handoff-records`, so it installs
  beside a home's own `handoff` skill. The board-handoff mod's prompt names
  `board handoff write` only for a board that enables the handoff plugin.
- `board changes plan-amend --paths <path>` adds a path to the change's
  plan without a rewrite. The flag repeats, takes a mounted path or one
  inside the repository, and may stand alone or beside `--proves` and
  `--does-not-prove`. A test, doc or CHANGELOG path keeps the owner's
  approval of an earlier revision, with the warning
  `changes::amend::paths_added`. Any other path lapses that approval, with
  `changes::amend::approval_lapsed`. The plugin README defines which paths
  count: paths under `bin/`, `scripts/`, `.github/`, `skills/`,
  `.claude/` or another root dot-directory, scripts and configuration
  files, agent instruction files and any glob are never among them, and
  the test-name rule reads only source-language files. An
  amendment that only adds paths writes no `changes/amendment/v1`, so no
  record schema changes, and its output's `amendment` field names the new
  plan version in place of an amendment record.
- `owner-approval` treats a plan path added since the approved revision as
  a change in substance unless it is a test, doc or CHANGELOG path, however
  the path was added. Build, review and land carry the check from plan,
  and `next` waits on the owner there only when such a path lapsed the
  approval, or when Board cannot list the plan's revisions to tell.
- Each answer item of a `changes round` names its question's path in a new
  `question_path` field, beside the question's digest, so a reader of the
  round sees which question the answer names. A round counts only when that
  path is the one the answer names. A round signed before this release has
  no `question_path` and still counts. A Board older than this release
  refuses a round item it does not know, so until a machine upgrades, its
  older Board ignores a round asked with this release: its owner checks
  read missing, and it may ask the owner to sign the same answer again.
  The round counts there once that machine runs this release; nobody needs
  to do anything else.
- The new built-in `schedules` plugin stores schedules and their runs.
  `board schedules add` writes `/schedules/<name>` with one cadence (a cron
  expression in an IANA zone, an interval from a start, or one moment), a
  grace, and one action (a prompt, a task or a plugin call). `board
  schedules ran` records a run under `/schedules/<name>/runs/` with its
  outcome, `ok`, `failed` or `skipped`, for the latest slot unless `--due`
  names one. `board schedules due` gives each schedule's state at `--at`,
  `missed`, `due`, `ok` or `done`, with its latest slot and its latest run,
  missed rows first, and with `--apply true` keeps one open task for each
  missed schedule until a run is recorded. Board never fires a schedule;
  a harness reads `due` and records each run. A board that holds no
  schedule is unchanged.
- Record schemas gain the shared shapes `Cron`, `Duration`, `TimeZone` and
  `CallName`.
- A difference in a `changes/conformance/v1` can carry an optional
  `accepted`, the path of the owner's answer that accepted it, in the
  change's folder or its repository's project folder. The
  `design-conformance` check reads that answer and its question itself, so
  neither needs to be attached, and a record whose differences are all
  settled passes whatever its `verdict` says. When `accepted` names
  something else, the check's detail names the difference with a
  `changes::ux::acceptance_*` code, such as `acceptance_dangling` or
  `acceptance_elsewhere`.
- `board put` sends every write to gitleaks before it commits: each file
  whose text differs from HEAD, each new path, and the commit message. This
  covers `put` and its batch and file forms, `rm`, `mount add`, `type
  add`, `plugin enable`, puts through a mount, built-in plugins' writes and
  the personal board's pending effects and answers. A credential refuses
  the whole write with `board::put::credential`, which names the path, the
  gitleaks rule, the line and the JSON pointer, and never prints the
  value; a finding on lines HEAD already held is ignored. Put runs only
  the gitleaks at Homebrew's path for the platform, 8.27.0 or later, and
  never searches `PATH`. When that gitleaks is missing, too old, fails or
  passes its deadline, the write is refused with `board::put::unscanned`
  and nothing is written. Autosync's push scan also reads each pushed
  commit's message and the paths it changes.
- `board call rules.check` asks `runs.latest` once for each suite that zero
  rules name, and the runs plugin selects a suite's runs by a range of
  paths, so a board with many runs answers faster. The output is unchanged.
- `rules.for-paths` reads the rules and the files once, whatever the number
  of paths, so `changes next`, `changes brief` and `changes advance` answer
  faster on a plan with many paths. The output is unchanged.
- The rules Claude Code mod's session-start block lists one line per rule:
  its name with up to five of its path globs, or its current usage, and
  whether it is an obligation. A rule with neither globs nor usage, and a
  rule whose paths all lie in the board's own record folders, keeps its
  full requirement. The first edit of a file under any other rule appends
  that rule's full requirement, and an edit through NotebookEdit does so as
  Edit and Write do.
- board-types re-exports the failure document types from crumbkit-client,
  so reading a failure through board-types refuses what the failure schema
  forbids, such as a `null` optional field or a label line of 0. Board
  prints none of these.

## 0.1.9 (2026-11-29)

- A plugin call's string flag, and each item of a list flag, takes a value
  that starts with `-`, such as `board changes plan-amend --proves '- a
  line'`, which clap refused before as an unexpected argument. When the
  next word is `--` or one of the command's flags, as in `--title --json`
  or `--title --open=false`, the line is still refused as
  `board::cli::usage` naming `--title` as the flag without a value.
- `board github pr-create --path /changes/<name>` runs as `--change
  /changes/<name>`, with `note: github pr-create reads --path as --change`
  on stderr. A line that gives both flags is still refused.
- `board changes advance` runs `changes sync` first when the last sync
  was before today and some open change has a pull request to read, so
  pull request state no longer waits for someone to act on
  `changes::sync::stale`. Its gh calls take at most 30 seconds. The output
  lists the changes that sync ended in `synced`. When gh fails, or the
  sync runs out of time, the advance still runs and its `warnings` carry
  `changes::sync::gh_failed` or `changes::sync::stale`. `changes open`
  and `changes next` still never run gh and keep the warning.
- `changes sync` writes a `changes/change/v1` change it ends as a v1, as
  `advance` does, where it wrote a v2 with no flow.
- A plugin call given flags and `--stdin`, or a lone `-`, reads the JSON
  object on stdin to its end and sets each flag over it, so a flag replaces
  stdin's field of the same name. stderr names the fields merged. Without
  `--stdin`, a call given flags still never reads stdin, and when its flags
  fail validation and stdin is not a terminal, the refusal's hint says to
  add `--stdin`. `stdin` is now a reserved flag name.
- `plans.ask` reads a question's fields given at the top level beside
  `project`, reads `recommended` as `recommendation` unless
  `recommendation` is also given, and drops a field a `plans/question/v1`
  does not hold, with a warning naming each field moved or dropped. A
  refused flat question names the fields dropped. A built-in capability may
  reshape its input this way before its schema judges it.
- `board changes open`, `changes next` and `changes sync` read and write
  the day of the last sync without resolving `/`, so a `changes open` with
  no recent done change that owes a check takes one snapshot of the board
  where it took two. The day stays in the cache under the same key, so a
  day recorded before the upgrade still reads.
- Up to five active changes of a kind per repository may be in build at
  once, up from three; the sixth is refused with `changes::wip::full`.
- `changes attach` checks a target the board's index holds, and counts
  the attached records, from the snapshot it reads the change through, so
  it takes one snapshot in place of three. A target the index does not
  hold, such as a path beneath a link, is still checked through `refs`.
- `board about <subject>` prints, in one read of the index, what is open on
  a subject: the open changes, each with the `board changes next --path`
  command for its next step, the questions no answer names, the five newest
  decisions, the open tasks, and the handoff and research files. The subject
  is a path, a mount name such as `board`, a pull request as `owner/repo#n`,
  a topic's title or alias, or words. Each section prints five rows, then
  how many more there are and the command that prints them all. A path or
  pull request the board does not hold prints the three nearest paths.
  `--json` prints `board/about-report/v1`, which is not frozen yet.
- `board where <kind>` prints the folder a kind of record goes in, such as
  `/projects/board/decisions/` for `decision`, and the one command that
  writes it in this board. `--project` fills `{project}`, or the checkout
  the run started in does. A plugin capability names the types it writes in
  a `writes` list in its `_meta`; the plans, tasks, review and changes
  plugins declare theirs. A manifest whose `writes` is not a list of types
  it ships is refused with `board::plugin::bad_manifest`. `--json` prints `board/where-report/v1`, which is
  not frozen yet.
- A record can carry a stable id, `$id`: 26 lowercase Crockford base32
  characters that spell 128 random bits, beside `$type` in a JSON record and
  quoted on the first line of a Markdown record's frontmatter. Board reads
  the id apart from the record's value, so no schema names it, a schema
  with `additionalProperties: false` admits it, and a command-line put
  never drops it. A put keeps the id a record holds when the body leaves
  `$id` out, and a `put --batch` that removes a record and writes the same
  body at another path moves the id with it. A put that gives another id is
  refused with `board::id::changed`, an id another path holds with
  `board::id::taken`, an id that is not 26 such characters with
  `board::id::malformed`, and a record its id takes past 16 MiB with
  `board::json::too_large`; each writes nothing.
- A board whose `min_board` names a build date at or after
  2026-12-02T00:00:00Z gives each new record a fresh id, and `board check`
  reports a record there without one as `board::id::missing`. Board 0.1.8,
  and every build of main before the ids change merged, cannot read `$id`
  and is dated before that, so such a board refuses its writes with
  `board::config::board_too_old` rather than letting it drop ids. Board
  0.1.9 is also built before that date, so such a board refuses its writes
  too. Two paths of a board that hold one id are `board::id::duplicate` in
  any board. No board has its ids on yet: `board id backfill`, which gives
  every record an id and sets `min_board`, comes in a later release built
  on or after 2026-12-02, so this release writes no id that a put was not
  given. Until the backfill runs, a board's `min_board` should not name a
  build date at or after 2026-12-02, because `board check` would then
  report every record as `board::id::missing`.
- `board id find <id>...` prints the paths that hold each id, through the
  index, so a renamed record is found at its new path. `board get --json`
  prints a record's `id` beside its `record`, which leaves `$id` out, so a
  get, an edit and a put keep it. The index's `entries` and `records` views
  gain `id`, and the index rebuilds once for its new format. A built-in
  plugin finds records by id with `Host::locate`.
- `board search` reads a short type's plural, such as `type:changes`, as
  the type, with a note on stderr. A `type:` value that names no type, such
  as `type:review`, is searched as a word with a warning, and the search
  exits 0; before, both were refused with `board::cli::usage`. Beside other
  values, as in `type:task,quesiton`, such a value is dropped with a
  warning, and so is an excluded `-type:` value that names no type.
- `board ls` takes several paths and lists each in turn. With `--json` it
  prints one `board/ls-report/v2` document per line.
- `board get` of one folder prints its `ls` listing with a note on stderr.
  When the listing is cut off, the note says to run `board ls <folder>
  --all`. A folder among several paths is still refused, and its hint now
  names `board ls`.
- `cargo xtask lint` caps the words in each shipped skill's body and in
  its front matter's `description`, with the `[skills]` budget in
  `lint.toml`. It also checks that each mod that adds a block to a
  session's context measures that block against the `[mod_context]`
  budget, 400 fixed words and 60 per item. The attention, orders and rules
  mods each gain a test that fails when their block is over budget.
- The changes skill's body holds about 2,270 words, down from about
  3,750. It keeps when and why to take each step and what to do on each
  refusal that needs judgement, and points to `board changes <word> --help`
  and `plugins/changes/README.md` for flags, input shapes, the full approval
  rules and the long refusal list. The skills word budget in `lint.toml`
  comes down from 3,900 to 2,350. Its entry for `changes::sync::gh_failed`
  says `advance` leaves the change in its phase and sync ends no change,
  where it said sync wrote nothing.
- Upgrading: the changes and plans skills changed in this release. On each
  machine, run `board skills install` after installing 0.1.9, so the
  installed copies take the new text.
- `board rm` refuses to remove a record while a typed reference field in
  another record names it, with `board::rm::referenced`, and removes
  nothing. The message names up to 20 referrers with the JSON pointer in
  each and counts the rest, and the hint gives `board refs <path>` to list
  them all. A reference from a record the same `rm -r` removes, or from the
  record to itself, does not count. When only a Markdown link or a change's
  `surfaced` list names the record, rm removes it, exits 0, and prints one
  `warning: board::rm::referenced_softly` line per referrer on stderr; the
  JSON report lists them in `warnings`. `board rm --leave-dangling` removes
  without looking, and `board check` then reports each reference as
  `board::ref::dangling`. When files appear beneath an `rm -r` directory
  between its search and its lock three times running, rm refuses with
  `board::rm::changed`. Removal lines of `put --batch` and removals a
  plugin makes are not checked.

## 0.1.8 (2026-11-29)

- GitHub pull request and issue records have new types, `github/pull/v2`
  and `github/issue/v2`, which name their repository through a
  `repository` reference to its `board/repo/v2` record in place of the
  `owner`, `repo` and `url` strings, so `board refs`, `board check` and
  `share.to` follow it. The records stay at their paths. `github ref`,
  `github pr-create` and `github issue-create` write v2 and, in the same
  commit, the repository record when the board lacks it. `github ref`
  refuses a v2 record at its path that names another pull request or issue
  with `github::record::path_mismatch`, and one whose repository is not on
  GitHub with `github::record::not_github`. A file at the repository
  record's path that is not that record is refused with
  `github::repo::occupied`. The shipped flows' `pull-request` check names
  `github/pull/v2`.
- `board github migrate` lists each `github/pull/v1` and `github/issue/v1`
  record with the v2 record and repository record that replace it, and
  `--apply` rewrites them at the same paths in one commit per type. A v1
  record in a mounted board is listed with the command to run in that
  board.
- Upgrading: the github plugin ships the new v2 schemas, and this release
  changes `changes/change/v1`, `changes/change/v2`, `rules/rule/v1` and
  `controls/control/v1` in place. A board refuses github calls with
  `board::plugin::schema_missing`, and changes and rules calls with
  `board::plugin::schema_differs`, until `board plugin enable github`,
  `board plugin enable changes` and `board plugin enable rules` write the
  new schemas. Once one machine has done that, an older Board on any other
  machine that reads the same board refuses every changes and rules call
  with `board::plugin::schema_differs`. A Board older than 0.1.8 also
  reads a `github/pull/v2` or `github/issue/v2` record as
  `board::record::unknown_type`, including the v2 records that 0.1.8
  writes after step 2 and that the migration writes in step 3. So upgrade
  in this order:
  1. Install 0.1.8 on every machine that reads the board.
  2. In each board, run `board plugin enable rules`,
     `board plugin enable changes` and `board plugin enable github`.
  3. Then, in each board that holds v1 pull or issue records, run
     `board github migrate --apply`.

  Until the migration runs:
  - `github ref` refuses a v1 record at the path it would write with
    `github::record::old_version`, whose hint is
    `board github migrate --apply`.
  - `github merge`, `changes sync` and the land gate's `pull-request`
    check cannot read a v1 pull record, and each names the migrate
    command.
  - `changes attach --pull` refuses a `github/pull/v1` record, and
    `changes attach --ticket` a `github/issue/v1` record, with
    `changes::ref::wrong_type`, which names the types it accepts.
  - `rules report` warns with `rules::report::owed_by_unreadable` for a
    rule whose `owed_by` names a v1 pull record.
  - `changes pr` refuses with `changes::pr::not_migrated` when the
    change's newest pull request or one of its tickets is a v1 record,
    names those records, and points to the migrate command, so it never
    offers `gh pr create` for a pull request that is already open or
    drops the issue a body closes.

## 0.1.7 (2026-11-28)

- `board rules report` measures each rule a mounted repository holds
  itself over the repository's files, as it measures an imposed rule, so
  its row reads `within`, `over`, `behind`, a zero rule's state, `written`
  or `unreadable` with its code, where it read `unmeasured`. A group's
  member pattern may match a compliance suite, such as `/suites/*-review`:
  each `suites[]` row lists its `groups`, and each `groups[]` row counts
  its member suites' newest runs in `suites` as `pass`, `fail` and
  `no_run`. A group is `failing` when a member suite's newest run failed,
  and otherwise `stale`, a new group state, while a member suite has no
  qualifying run. The fields are new in `rules/report/v2`.

- `board rules for-stage --path <repository> --stage <stage> --agent <kind>`
  prints the skills and context that rules under `/rules/imposed/` register
  for one kind of agent at one workflow stage, in at most 150 words. A
  `rules/rule/v1` registers by setting `show` to
  `{"stage": ..., "agent": ...}` and `provides` to a skill's `SKILL.md` or a
  context file. The stages are `orient`, `plan`, `mockup`, `build`,
  `review`, `land` and `handoff`, and the kinds are `lead`, `ux`, `builder`
  and `reviewer`. A rule whose `show` is an object must set `provides`. A
  registration whose file is missing is one `refused` row with
  `rules::stage::file_missing`, one that Board marks degraded for another
  reason is one with `rules::stage::degraded`, and the others are still
  given. `rules check`, `rules for-path` and the rules mod never list a
  registration; `rules check` still fails on a degraded one, except an
  imposed one whose file is missing. A board refuses rules calls with
  `board::plugin::schema_differs` until `board plugin enable rules` writes
  the new schema. Once one machine has done that, an older Board on any
  other machine that reads the same board refuses every rules call,
  including the rules mod's at session start, whether or not a
  registration exists, so upgrade every machine before any machine
  re-enables the rules plugin. A program that reads the schema finds
  `show`'s values at `/properties/show/anyOf/0/enum`, no longer at
  `/properties/show/enum`.
- A built-in plugin call keeps the board snapshots it took across other
  sessions' commits, until a refresh of the shared index or its own effects
  move them, so a plan-phase `changes next` no longer takes a new snapshot
  after each foreign commit. Its two snapshots always show one board. It
  still takes new ones after its own
  put, sync, mount update or decide, a nested call that may write, a process
  in the board's tree, and a process or read-only installed plugin during
  which HEAD moved, and before it takes its second snapshot when HEAD
  moved since the first. A host a call opens on the same board shares its
  snapshots. Each record a plugin call writes after reading it now carries
  the blob it read as its expect: the flow version that `changes start`,
  `reflow`, `migrate` and `changes run --sandbox` write, a boundary
  crossing, which expects whatever its path holds, valid or not, and the
  task autosync rewrites. When another writer stores that path first, the
  call fails with
  `board::put::stale` and writes nothing, and a rerun reads the newer
  record. Of two concurrent starts of one flow version, the second is now
  refused as stale.

- Only `tasks done` declares `outcome` and `line` in its output schema;
  `tasks add`, `claim`, `defer`, `drop` and `reviewed` never returned them
  and no longer declare them. A repeated `tasks done` reports the code of
  its own sync in `unsynced`, so on the board's own tree it reports
  `tasks::repo::not_synced` as the first call did, where it reported null.

- A warm board run reads what the index knows about the working tree in
  one pass, and no longer opens a record beside its directory whose blob
  the index already knows holds no pointer. Every command that reads the
  board, such as `search`, `query`, `check` and each plugin call, spends
  less time on its snapshot. On a copy of a board of about 36,000 files,
  a warm search's snapshot took a median of 132 ms, against 221 ms before.
  Output is unchanged.

- `board changes next` and `board changes advance` record the HEAD of the
  caller's checkout as the head of a change that has none, when the
  checkout is of the change's mount, on a branch other than the one the
  mount follows, and holds a commit that branch lacks, and when the
  change's plan has paths that the commits since that branch touch. When
  the plan has no paths or they are untouched, or another open change on
  the mount records that commit or one on its line of work, or another
  open change in build, review or land with no head plans paths those
  commits touch, or the checkout's branch has another open change's name,
  they only suggest it. A change with no route takes the route its mount's
  CODEOWNERS gives, as `changes start` derives it, and `unowned` when
  CODEOWNERS names no owners. Each prints what it recorded or suggests in
  `filled`, and each refusal of `advance` after a fill carries `filled`
  too; `changes attach` sets another value. A change with no task is not
  filled, but when exactly one open task has the change's title, the
  `task` check's remedy in `next` and `advance` names the `changes attach
  --task` command for it. `changes attach --head` accepts a unique
  abbreviation of 7 or more hex digits and stores the full commit from the
  mount's clone; an abbreviation that names several commits is refused
  with `changes::attach::head_ambiguous` and the matches, and one that
  names none with `changes::attach::head_unknown`. `github ci` reads a
  short head as the one commit it names in the checkout, and records that
  full commit on the change only with the run it writes.

- A plugin call refused with `board::plugin::not_enabled` in a board's own
  tree, such as a linked worktree of a repository that holds its own board,
  now names in its hint each known board that mounts that repository and
  enables the plugin, as `board --board <dir> call <plugin>.<capability>`
  to run with the same input, in place of suggesting `board plugin enable`.
  When a plugin word such as `board plans open --limit 5` was given flags,
  the hint gives that input as the JSON object to send on stdin. A board
  path that a shell would split is quoted.
  This happens only when no `-C`, `--personal` or `--board` chose the
  board. The refusal's code, message, fields and exit code are unchanged,
  and the call does not run through the other board.

- Three commands that refused a repeat of something already done now
  succeed and write nothing, so an agent that retries after a timeout, or
  two sessions acting on one message, no longer need a second call to learn
  whether the first one took. Each success has an `outcome` field and a
  `line` field holding one sentence such as
  `already done: /changes/x is done (merged as 5d8fcd9c)`.
  - `board plans answer` on a question already answered with exactly the
    same option and words returns the stored answer with
    `outcome: already_answered`. A different option or different words are
    still refused with `plans::answer::already_answered`.
  - `board tasks done` on a task already done returns the task as stored
    with `outcome: already_done`. `done` on a dropped task, and `drop` on a
    done task, are still refused with `tasks::task::finished`.
  - `board changes advance` on a change already done returns
    `outcome: already_done`, `from` and `to` both `done`, and the
    `merge_commit_url` the change records. `advance` on a dropped change,
    and `reopen`, `plan`, `lifecycle`, `reflow` and `run` on any done or
    dropped change, are still refused with `changes::phase::final`.

- A reference that Board cannot follow because a mounted repository or its
  pinned commit could not be read is now `board::ref::unreadable`, a new
  code, where it was `board::ref::dangling`. Board does not know whether
  such a target exists. `board::ref::dangling` now means Board read where
  the target would be and found nothing there. `put` and `check` give the
  same code. The detail's `at` names the path Board could not read, and
  the hint says the record is not known to be broken, names
  `board check` on that path, and says not to delete the record. A record
  with an unreadable reference and a dangling one is coded dangling, with
  both counted. A script that looks for `board::ref::dangling` to find
  broken records no longer sees failed reads. A UI binding's view or slot
  that Board cannot read through such a mount is coded the same way.

- `rules.check` no longer fails with `rules::rule::degraded` for a rule
  whose only fault is an unreadable reference. It checks the rule as a
  live rule, names it in `warnings` with code `board::ref::unreadable` and
  each reference it could not read, and sets `passed` to false. A rule
  degraded for any other reason still fails the call. Plugins that read a
  record degraded only by a reference, such as `tasks` and `boundary`,
  read one degraded by `board::ref::unreadable` the same way. The warning
  names the mount Board could not read on the way to each reference, and
  says to run `board check` on that mount. When Board now reads every
  reference, the warning says the index is behind. When Board now reads
  where a reference would be and finds nothing, the warning says the index
  is behind and the reference dangles, names `board check` on the rule,
  and no longer says not to delete the rule. The rules mod prints these
  warnings in its session-start block and in the row it adds when a fresh
  check answers, under "Board warns about rules it could not fully check:"
  when it lists no rules.

- `board changes next` takes `--through <phase>`, a phase of the change's
  flow such as `land`. Its output then adds `ahead`, which lists each phase
  after the current one up to that phase, with each check's id, whether it
  blocks, and whether it applies under the plan's answers. A check that
  reads only the plan or the change record, such as `test-sections`, is
  judged now as `pass` or `missing` with its remedy. A check that needs
  later work, such as a suite run, a review, the head or the pull request,
  is `later`, with its remedy, and a value not known yet, such as the head,
  appears there as `<head>`. A check whose `when` reads an answer the plan
  leaves out is `missing`, as the gate in its phase would report it.
  A `--through` that names no phase of the flow is refused with
  `changes::next::bad_through`, which names the flow's phases. Without
  `--through`, `next` prints what it printed before. The changes skill says
  to run `changes next --through land` once when the plan is written.

- A query that a Board command runs for itself may take 5 seconds before
  it is stopped. That covers every query a plugin runs through the host,
  so a slow query inside a command such as `board changes next` or
  `board tasks available` finishes where it used to fail the whole
  command, and the query `board enable` runs to find the records that use
  a removed type. A statement an agent types with `board query`, and a
  `board search`, keep their 1-second limit. The `board::query::timeout`
  refusal names the limit that applied, as in "the query ran longer than
  5s". Its hint no longer names a fixed time. When the query was one a
  Board command ran for itself, the hint says there is no SQL to change
  and to run the command again or report it. The timing log records a
  plugin's query through the host that finished after more than 1 second
  as the phase `query.slow`.

- `board get` of an open `plans/question/v1` prints one line on stderr, in
  text and in `--json`, that names the answer at the question's id under
  `answers/` with its time, choice and first 80 characters of words. When
  no answer to the question is there, the line says so and names
  `board refs <question>` to find one at another path. stdout keeps the
  file's bytes, `board/get-report/v2` gains no field, and the question's
  stored status stays `open`. A built-in plugin declares such a line with
  the new `Plugin::get_notes`.

- The development flow's suite-run remedy names only commands that exist.
  When the change names no suite, it says to name one with `board changes
  attach --suite`, or to write a `runs/suite/v1` with `board put
  /suites/<name>` and then name it with `board changes attach --suite`, or
  to ask the owner to waive the check. Otherwise it says to record CI's
  run with `board github ci --change`, or to write the run with `board put
  --new --var suite=<name>`, where `<name>` is the last segment of the
  suite's path, and attach it with `board changes attach --ref`. It no
  longer names `board runs define` or `board runs run`, which the runs
  plugin does not offer. A test fails when an instruction or remedy in a
  shipped flow names a `board` command, or a dotted capability such as
  `changes.attach`, that no built-in plugin offers and Board does not
  have, or follows a Board word such as `plugin` or `mount` with a
  subcommand it does not have. A change already on an older
  stored flow version prints the old remedy until `board changes reflow
  --path <change>` moves it to the shipped one.
- `board rules report` prints `rules/report/v2`. Each rule row gains
  `pins`, every version a version rule found with its file and line, behind
  or not; `targets`, `file` and `body`, where `body` means a boundary that
  reaches the repository checks the rule; `judged_by`, the suite a rule's
  new optional `judged_by` names; and `owed_by`, an obligation's record
  with a pull request's number and URL. A rule only a boundary reaches is
  now a `written` row and leaves `drift.not_reached`. Each `refused` entry
  gains `severity`, `warning` or `refusal`, and the new codes are
  `rules::report::boundary_unreadable`,
  `rules::report::judged_by_unreadable` and
  `rules::report::owed_by_unreadable`. A rule whose `judged_by` or
  `owed_by` reaches nothing is still measured, with one warning. Board still ships the
  `rules/report/v1` schema. A board refuses rules calls with
  `board::plugin::schema_differs` until `board plugin enable rules` writes
  the new schemas.
- Each skill that ships with Board has a description of at most 200
  characters that says what the skill is for and when to use it. Claude
  Code and Codex list every installed skill's description in each
  session's context, and 22 of Board's were longer, the longest 644
  characters. The example commands and the closing "SKILL.md and README.md
  ... say more" sentence left the descriptions; each command is in its
  skill's steps, which load when the skill is called. Each plugin's
  description in `board plugin list --long` is the same shorter text. A
  test fails when a shipped skill's description passes 200 characters,
  naming the skill and its length. Run `board skills install` to update
  the installed copies.
- Under `--checkout`, a clone of a board's own repository is read through
  the known board that mounts that repository, at the clone's HEAD, where
  it was refused with `board::cli::usage`. A new root flag, `--board
  <DIR>`, names the board to read through, so a clone that two known
  boards mount is no longer refused as ambiguous. `--board` must name a
  board's root, and a board that does not mount the repository is refused
  with `board::config::not_found`. Without `--checkout`, `--board` reads
  the chosen board's mounts at their pinned commits. A relative `--board`
  path is read from the directory Board started in. It conflicts with
  `--personal`. The
  `board::config::ambiguous` hint for two boards now names `board --board
  <dir> <command>`.

## 0.1.6 (2026-11-28)

- The plans and effects Claude Code mods run `board` on their minute's tick
  only when the board's HEAD commit or Git index changed since their last
  read that worked. They read both as files, with no process. On a board
  with no new commit, a session's two mods run no `board` between the
  owner's own reads, where they ran about 1 s of `board` each minute. The
  pane and an answer still read at once, and a new commit shows within one
  tick.
- A change's plan can list tasks under a `## Closes at merge` heading,
  one board path each. The build gate's `tasks` check passes an open
  attached task listed there, says which tasks close at merge, and misses
  a listed path that is not a task of the change's, saying to attach it or
  remove it. When the pull request merges, `changes advance` (which
  `board github merge --change` runs) and `changes sync` close each listed
  task through `tasks.done` before they write the change as done. A
  refused close leaves the change in its phase: `advance` refuses with
  `changes::land::tasks_not_closed` and `sync` reports `owed`, and a rerun
  skips the tasks already closed. `sync --dry_run true` names the tasks it
  would close and closes none. `advance` into done refuses with
  `changes::land::tasks_open` while an attached task the plan does not
  name is open, and with `changes::land::no_merge` while a named task is
  open on a change that records no pull request, which never closes a
  task. Only a level-two heading counts, a fenced code block is not read,
  and a Markdown link's target counts as a path.
- A `plans/decision/v1` can name the one board entry it decides in
  `decides`, which `board plans decide --decides <path>` sets. The
  `owner-approval` check counts only an explicit approval of the plan that
  names the revision it approves: the owner's answer choosing the
  `approve` option of an attached question that blocks the change and whose
  `approve` option names a plan revision, as the question `changes ask`
  files does; a Touch ID approval; or an owner decision whose refs name the
  change and whose `decides` is a plan revision. Any other decision or
  answer, such as a choice to revise or a Data sign-off that names the
  current revision in its refs, no longer approves the plan, and an
  existing approval decision without `decides` must be asked again. A
  board whose `.board/types/` holds the earlier `plans/decision/v1` copy
  refuses `decides` until `board plugin enable` replaces it. The check binds each approval to the plan revision it
  approved, and stops counting it once a later revision changes the plan's
  typed answers or its Outcome, Out of scope, UX or Data section, or once
  Board no longer reads that revision. A rewrite of the plan's paths, Tests
  sections or other routine parts keeps the approval, including a Touch ID
  approval, and the check's detail names the approved revision and what
  changed since. The `mockups` check counts an agreement that names a
  mockup version only for that version. It reads the version anywhere in
  the agreement's words when the agreement names one mockup, and only right
  after each mockup's name when it names several.
- A notes repository that the board reaches through two mounts, such as
  `/repos/notes-personal` and the same repository mounted again by a board
  mounted at `/repos/team`, counts as one repository. `board tasks add`,
  `board changes start` and `board notes daily` used to refuse with
  `tasks::repo::ambiguous` or `notes::repo::ambiguous`, naming both mounts.
  They now write to the mount whose pointer is in the board's own tree,
  and the output's `about` names it. Among nested mounts, the one with the
  shortest path stands for the repository. Mounts count as one repository
  when Board read them from the same clone. `board tasks available` and
  `board tasks tree` show the repository's tasks once, including after a
  sync moves a pin onto the other mount's commit. Two different
  repositories that both cover the remote still refuse as before.
- The `board-changes` mod's edit guard remembers the last verdict on each
  agent's edits of each repository, counting an edit that needed no advice.
  A later edit by the same agent whose line would say what that verdict
  said, apart from the file, runs with no line. A line that says something
  new, such as another phase, branch or change, is given in full, and so is
  advice that returns after an edit that needed none. Advice
  that a lookup failed is still given on every edit, and an edit of a
  board record is still refused every time. The memory lasts until the mod
  reloads, as on `/clear` and `/resume`.
- A refusal with `board::path::not_found` names, in a `nearest` field and
  in its hint, at most 5 entries in the deepest ancestor that resolves
  that are close to the segment that missed: first each that starts with
  it, such as `notes.md` for `notes`, then each within an edit distance of
  a third of its length, such as a stamp one minute off, then each that
  shares a long prefix with it, such as a slug cut at another length. The
  hint reads `nearest entries in /projects/p/decisions: <names>; run
  board ls /projects/p/decisions for all`. A directory of over 10,000
  entries, or one with no close name, offers none, and the hint says to
  run `board ls` as before. Board never reads a nearest path in place of
  the one asked for.
- A word an agent guesses after a plugin's name runs the capability it
  means: `changes show` and `changes status` run `changes next`,
  `changes list` runs `changes open`, and `tasks list`, `plans list` and
  `evals list` run `tasks available`, `plans open` and `evals open`, with
  the same flags. `board call <plugin>.<word>` does the same. Each prints
  `note: board changes show is board changes next` or the like on stderr.
  A plugin that offers the word itself still runs its own. `runs run` and
  `runs record` are still refused, and their hint says to write the run
  with `board put --new --var suite=<name>` and attach it with
  `board changes attach --ref`.
- `board changes plan` writes a plan it used to refuse for a fault the
  gates catch at `advance`, and lists the fault in `warnings`. A plan over
  3,000 words warns `changes::plan::too_long` and used documents over
  3,000 words in all warn `changes::plan::uses_too_long`, each with the
  word count; a plan over 6,000 words is still refused. A reference in
  `uses`, `considered` or `owed` that reaches nothing is left out of the
  plan and listed under `changes::ref::dangling`. The new warning
  `changes::plan::sections_missing` names each heading a `sections` check
  of the change's flow requires and the text lacks, in any phase, so a
  development plan learns of its two test sections at plan time. A
  directory in `uses`, a path outside the mount, a build plan with no
  paths and a plan headed by another change's title are still refused.
  `changes plan-amend` keeps its 3,000-word refusal.
- `board tasks available` does not fetch a notes clone that was fetched
  less than a minute ago and already holds what that fetch brought, so a
  sweep of calls in a row fetches once. A task pushed from elsewhere in that
  minute is listed by the first call after it. `board refs`, and each plugin
  call that asks `host.refs`, finds each path's references by a lookup built
  once per run in place of a scan of every reference for each path. The
  answers are the same as before.
- `board timing check` goes live one command at a time. A command turns
  live once it has 100 judged local results, 14 CI results once CI has
  timed it, and under 1 in 10 of its over-budget results cleared at the
  next one, and it never turns silent again. Only a live command over
  budget opens `/tasks/board-speed-<command>.md`. The first live command
  writes the zero rules `/rules/board/speed-budgets` and
  `/rules/board/speed-budgets-ci`, so the rules badge shows a live command
  over budget in every session. Once the lines changed in `/repos/board`
  since the task opened pass `overflow-agent-grace` (200 by default), a
  check run with `--session <local_ id>` files one question for the owner,
  named as that session's; the rules mod now passes it. The check also
  judges a median budget, prints each command's median budget and mode,
  and gains budgets for `ls`, `changes.advance` and `changes.brief`.
- On each push to main, timing.yml times every budgeted command on Linux
  with `cargo xtask bench --hot` on a generated board with 100 open
  changes, reporting only, and uploads the run. `board timing check
  --record` imports the newest one into `/suites/board-speed-ci` through
  gh; when gh cannot, it warns and still records the local run.

## 0.1.5 (2026-11-27)

- `board --personal requests threads` returns the thread of every pending
  request in one call, as `{"threads": [...]}`, each item shaped as
  `requests.thread` returns it. It reads the effects once and the replies at
  most once, however many threads it lists, so a caller such as Board.app's
  request relay need not run `requests.thread` once per request.
- The Board band draws a green `Ready to land N` button before Waiting when
  at least one change stands in its flow's last phase and waits only on the
  owner's checks, or is done with rechecks still owed. Pressing it opens a
  pane that lists each change with the check it waits on and the step that
  clears it. A new read-only capability, `changes.ready`, lists these rows,
  and the band's Waiting button leaves out the questions these rows name,
  so each check is counted once. Rows that fail CI, conflict with the
  branch or have a stale review still count in N; the red `· N failing`
  part stays off by default.
- `board changes plan-amend --path /changes/<name>` writes a new plan
  version that only adds text under the "What the tests prove" and "What
  the tests do not prove" headings of the change's current plan, so an
  agent no longer resends the whole plan at land for those sections. It
  takes no paths and no owed entries, which still need the owner's resend.
  It records each addition in a `changes/amendment/v1`, which `changes
  next` lists as `amended` and the pull request body lists under "Plan
  amendments". At land, `changes next` and the `test-sections` check's
  remedy name `changes plan-amend` in place of a whole-plan resend.
- A query that looks entries or records up by logical path, blob or record
  type reads an index in place of every entry, so plugin calls that look
  records up, such as `plans open` and `changes next`, answer faster. The
  rows every view returns are the same as before. The index format moves to
  31, so the first run after the upgrade builds a new index from scratch.

## 0.1.4 (2026-11-26)

- A warm `board refs`, and each plugin call that asks `host.refs`, reads the
  references of each source the index keeps a decision for, with where they
  resolved, from a new `resolutions` table, and decides only the sources
  whose decision it does not hold. The answers are the same as before. The
  index format moves to 30, so the first run after the upgrade builds a new
  index from scratch.
- `board changes open` and `board changes owed` choose which recently done
  changes may still owe a check from their flows and plan answers, read in
  a few queries, and observe only the changes left. On a board with about
  600 changes done in the last 14 days, `changes open` takes about 2.6 s in
  place of 84 s. The output is the same as before.
- `board plans decide --project <project> --decision <text> --why <text>
  --session <local_ id>` records a `plans/decision/v1` under the project's
  decisions folder and prints its path. It fills in `$type`, `decided` and
  `by`, takes `--person`, `--program`, a bare `--review` and repeated
  `--alternatives`, `--refs` and `--urls`, and refuses a call that names
  neither a session nor a person with `plans::decide::no_author`. When the
  project held nothing before, it still writes the decision and warns with
  the three nearest project names. The plans skill now records decisions
  with it in place of a hand-built record and `put --new`.
- `board put`, `put --new` and `put --batch` fill a field Board knows when
  the record leaves it out: a question's or a decision's `by`, from
  `BOARD_SESSION` or a `local_` Claude Code session id, its `asked` or
  `decided` time, a question's `status` of `open`, and a review report's
  `patch_ids`, from its `range` in the directory the put runs in. They also
  drop a field the schema does not name, at any depth, with one warning on
  stderr per field that names a known field one edit away, such as
  `/alternatives`. A field one edit from a field the record lacks is
  refused with a hint to rename it, and a fill that could not run prints
  why. `--json` lists both in `filled` and `dropped`, and `--strict`
  refuses as before. A plugin's write through its host fills and drops
  nothing.
- Board runs the command an agent meant for a few common guesses that
  clap refused: `board cat` and `board show` run `get`, `board list` runs
  `ls` and `board schema` runs `schemas`; a long flag given with hyphens
  for underscores, or the reverse, such as `--task-repo` or `--dry-run`,
  runs with the flag's own spelling; and `--path` given to `get`, `ls`,
  `check`, `log`, `refs`, `uri` or `mount update`, such as
  `board get --path /a`, is read as the path. `board cat` used to be
  refused with a hint to run `get`.
- The rules plugin's README lists each code `board rules report` can put
  in `refused`, says which are warnings that leave every row as it is, and
  says that `rules::report::run_commit_unnamed` also covers a malformed
  `versions.commit` and a run Board cannot read.
- `board schemas show` prints the schema each built-in plugin ships for its
  record types, such as `rules/report/v1`, as `board plugin enable` writes
  it, in any directory and whether or not a board enables the plugin.
  `board schemas list` does not list them.
- An `obligations` check on a change with a head fails, with git's reason,
  when git cannot list the change's diff. Before, it passed on the plan's
  paths alone. It asks `rules.for-paths` about the files a change adds 100
  to a call, so a large diff no longer sends them all at once.

## 0.1.3 (2026-11-25)

- `board rules report --path <path>` prints one `rules/report/v1` document
  of every rule, group and compliance suite that reaches a repository, for
  its CI to upload: each rule's result, each group's rolled-up state, each
  suite's newest clean full run with the commits since it, where the
  repository's own rules differ from the imposed set, every refusal, and
  the GitHub Actions run that made it. It writes nothing and exits 0
  whatever the rules found. A degraded rule is one `unreadable` row, and
  the other rules are still measured. A new `rules/group/v1` record names a
  group of rules. A board refuses rules calls with
  `board::plugin::schema_differs` until `board plugin enable rules` writes
  the two new schemas.
- Two shared record shapes join `board_plugin::shape`: `CodeName`, a code
  such as `board::ref::dangling`, and `DottedVersion`, such as `1.99.1`,
  which a version rule's `at_least` now uses with the same pattern.

## 0.1.2 (2026-11-25)

- The review gate's `paths` check passes when the change's diff edits files
  that no path of its plan matches. Its detail says that these files are
  outside the plan's paths and that the change adds them to its paths
  without a new plan, and names them. `changes pr` lists them in the pull
  request body under "Files added to the plan's paths", or says there that
  the diff could not be listed and why. An agent no longer writes its plan
  again to add a file it needs. The check still refuses with
  `changes::paths::outside_plan` when the plan has no paths or git cannot
  list the diff. The `ui-paths` and `data-paths` checks still read every
  edited file. An `obligations` check in any phase counts the obligations on
  the added files as well as on the planned paths, and says so in its
  detail. The detail names at most ten added files and the body at most 50,
  each with a count of the rest. A change in flight keeps
  the review instruction of the flow version it stored, which still says
  the gate refuses such a file; run `board changes reflow --path <change>
  --flow development` to take up the new instruction.

- Board marks its cache directory, `~/.cache/board` or
  `$XDG_CACHE_HOME/board`, as a cache. It writes `CACHEDIR.TAG` there, which
  backup tools that honour the tag skip, and on macOS it first excludes the
  directory from Time Machine, as `tmutil addexclusion` does. A directory
  Board cannot mark usually gives the warning `board::cache::unmarked`, and
  the run goes on; the next run tries again.
- `board call rules.check --path /` answers within Board's 1-second query
  limit on a board that mounts many repositories. Before, it failed there
  with `board::query::timeout` on every run, and the rules mod's session
  start fell back to asking `rules.for-path` before each edit.
- A warm `board ls` reads the decision Board kept for each mounted source
  wholly in its scope instead of deciding every source again. Its output is
  the same as a cold run's.
- The Claude Code rules mod starts a session with the rules from its last
  good check of the repository, says when that check ran, and runs
  `rules.check` again in the background with a 120-second limit. A
  repository it has not checked before waits up to 5 seconds, as before.
- A mounted source read from a partial clone, whose repository lacks some
  blobs, is kept between warm runs until its repository's objects change.
- A warm run opens a mounted repository only when its stamp changed, and
  after a working-tree change decides again only the entries the change
  could alter. A warm query, call or check of an unchanged board reuses the
  working tree's kept decision and lists no directory.
- `board changes next` and `board changes advance` read through one board
  snapshot, so each takes about half the time.
- Board records how long each hot command takes, and
  `board timing check` judges each one's p90 against the owner's budgets.
  The check is silent: it opens no task and files no question yet.
- The built-in `orders` plugin checks signed orders against
  `~/.config/board/allowed_signers`, falling back to the attention file
  with the warning `orders::signers::legacy`. `board orders pinned`,
  `verify`, `sign` and `signers` replace the `attention.*` calls, which
  keep working in this release and print their replacement.
- The handoff mod prompts a session once when it reaches the
  `handoff-context-tokens` limit, and stops telling sessions to hand off
  once the usage window is back under its share.
- `board github push` and `pr-create` no longer refuse a diff because the
  bytes of a binary file match a text rule; the result lists each binary
  file that was not scanned.
- `tasks.claim` in a notes repository whose clone still stores the
  `tasks/task/v2` schema from before the shapes migration refuses with the
  new code `tasks::repo::schema_stale`, whose hint names the commands that
  migrate the clone. Before, the claim failed with `board::record::invalid`.
  The claim syncs the clone before it checks, so a repository another clone
  migrated and pushed is claimed without a refusal.
- A review with no high finding still counts after one fix round when a
  `changes/fix/v1` record names the report and the commits that answer its
  findings.
- The development flow asks the owner's data rechecks at land without
  blocking the merge, and `board changes owed` lists each change done in
  the last 14 days that still owes one. A plan that answers `ux` none and
  `data` none needs no owner approval. `board changes ask` files one
  question whose approving option passes the owner approval, data and
  mockup checks together. A review still counts after later commits that
  edit only record paths or cleanly merge main.
- A `runs/suite/v1` record has an optional `kind`: a compliance check, a
  benchmark, an eval or a test. `runs.migrate` adds it to existing suites,
  and classifies a suite whose name ends in `-tests` as a test suite. Run
  `board plugin enable runs` first: while the board holds 0.1.1's
  `runs/suite/v1` schema, `runs.migrate` refuses with
  `board::plugin::schema_differs` and writes nothing.
- The Claude Code questions badge reads Board only for a session whose band
  is drawn.

- In the plan phase, `board changes next` and `board changes advance` ask
  the rules plugin for the rules on the plan's paths once, where they asked
  twice, and read both the obligations and the rules on the planned paths
  from that answer. The gate's checks and their details are unchanged.

- `board call tasks.add` reads each `--after` and `--refs` value as a board
  path. A value without a leading `/` is read from the current directory, and
  a value that joins paths with a comma, such as
  `--after /tasks/a.md,/tasks/b.md`, is refused with a hint to repeat the flag.
  Before, such a value was written as one prerequisite that names no task.
  Each `after` path is now written as a path in the task's own repo, as
  `parent` and `brief` are, so `/repos/work/tasks/a.md` on a task in
  `/repos/work` is written as `/tasks/a.md`, and an `after` in another repo
  is refused with `tasks::add::cross_repo`.
  The `changes.plan` descriptions now say that `uses` and `paths` can be
  given as repeated flags.

- `tasks add` says where the task went. Its output gains `about`, one
  sentence naming the repo that took the task and whether it left this Mac,
  `remote`, the remote that repo pushes to, and `leaves_this_mac`, true when
  the call pushed it. `--repo /` now needs `--reason`, and is refused without
  one with `tasks::repo::reason_needed`, which names the personal notes repo.
  The hints of `tasks::repo::origin_unread` and `tasks::repo::ambiguous` give
  a full command for each repo that could take the task. A script that
  passes `--repo /` must add `--reason`.

- `board call` takes a capability's input property that is a list of
  strings as a flag given once for each item, in the order given, such as
  `board call tasks.add --title t --after /tasks/a.md --after /tasks/b.md`.
  `--after none` alone sends an empty list. An item whose schema marks it
  as a board path is read from the current directory, as a single path flag
  is, and one that holds a comma is refused with a hint to repeat the flag.
  A list of objects, such as `considered` on `changes.plan`, still goes on
  stdin, and a call with no flag still reads its whole input, lists
  included, as JSON on stdin. `board commands list --json` marks each of these flags
  `many: true`.

- A `plans/question/v1` whose `blocks` names a `tasks/task/v3`, and an
  `artifacts/artifact/v1` whose `subject` names one, are no longer degraded
  with `board::ref::wrong_type`. Run `board plugin enable plans` and
  `board plugin enable artifacts` to replace a board's copies of the two
  schemas, then `board check` to clear the degraded records.

- `board search '<query>'` lists the records of the board and its mounts
  that match a query in the first slice of Flare's search syntax: words,
  `"phrases"`, `type:` and `from:` filters, commas for any-of and a leading
  `-` to exclude. `--json` prints the canonical query, its parsed parts,
  the results and a cursor for the next page, and `--filters` lists the
  filters and short type names. docs/commands/search.md describes it.

- `board changes plan` refuses a plan whose first heading is the title of
  another change that is not dropped, with `changes::plan::other_change`,
  and warns with `changes::plan::title_differs` when the first heading
  differs from the change's title in any other way. With
  `"correct": true` it writes a new plan for a done or dropped change, which
  keeps its phase.

- A confirmed priority in `board priorities list` also turns stale 7 days
  after its confirmation, even on a board with few commits.

- `board changes advance` moves a change that records a pull request into
  `done` only once GitHub reports the pull request merged, and records its
  merge commit. Before the merge it refuses with
  `changes::land::not_merged`, which says to merge with
  `board github merge --change`; a gh failure is
  `changes::land::gh_failed`. A run whose stop is `done` no longer lets a
  change end before its pull request merges.

- The new `map` plugin keeps a map as one `map/layout/v1` record at
  `/maps/<name>`: a sheet, titled regions, items with a stored position
  and label side, typed lines, and notes anchored to an item or a line.
  `board map check --path /maps/<name>` lists what a reader would see as
  broken, with the box it estimated for each text, and counts the findings
  the map accepts apart.

## 0.1.1 (2026-11-23)

- `board github push`, `board github pr-create` and the pre-push hook work
  with git 2.39, the git that Xcode 16 ships. Board needs git 2.39 or later.

- The new `priorities` plugin keeps the owner's priorities in one
  `priorities/list/v1` record at `/priorities`, ranked in a short and a
  long horizon. `board priorities list` gives each entry with what it
  covers and whether the owner must confirm it again; `set`, `move`,
  `drop` and `confirm` keep it current.
- `board share to` no longer copies a back-ref whose type's schema carries
  `"x-board-goes-with-share": false`, and lists it in `not_copied` with the
  reason `withheld`.
- The params plugin ships the heuristic `priorities-reconfirm`.

- A task is a `tasks/task/v3` record, which names its records and files in
  `refs`. `board tasks add` writes v3 for every task except a project, and
  `board tasks migrate` rewrites v2 tasks as v3.
- A notes repo whose `.board/types/tasks/task/` holds only `v2.schema.json`
  still gets v2 tasks from `board tasks add`, and `add` refuses `refs` there
  with `tasks::add::no_v3_schema`. To write v3 tasks there, copy
  `.board/types/tasks/task/v3.schema.json` from the board into the notes
  repo and commit it.
- A Board 0.1.0 reader does not know `tasks/task/v3`, so it lists no task
  migrated to v3. Upgrade every Board that reads a board before you run
  `board tasks migrate --yes` in it.
