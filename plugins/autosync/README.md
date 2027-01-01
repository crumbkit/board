# autosync

A Board plugin that keeps each board the owner listed in step with its
remote on an interval. It pushes only commits that a gitleaks scan passed.

## Enabling

Board has the plugin built in. Enable it in the personal board:

    board --personal plugin enable autosync

Then, for each board, the owner runs `add`, which writes the record, and installs the launchd agent:

    board --personal call autosync.add --name team --path ~/Code/team --origin git@github.com:team/board.git
    board --personal call autosync.run --dry-run
    board --personal call autosync.install

## Records

`autosync/board/v1` is one board at `/autosync/boards/<name>` in the
personal board:

```json
{
  "$type": "autosync/board/v1",
  "path": "~/Code/team",
  "branch": "main",
  "origins": ["git@github.com:team/board.git"]
}
```

- `path` is absolute or starts with `~/`.
- `branch` is `main` when left out.
- `origins` lists every URL the board may push to.
- `signature` is a signature an earlier Board wrote. Board no longer
  reads it.

## Commands

- `add`: builds the record and writes it.
- `run`: one round over every record, one board at a time. It exits
  non-zero with `autosync::run::failed` when any board failed, and the
  refusal's fields hold every board's round. `--dry-run` checks each
  board's checkout and origins, scans the commits between its remote
  branch and its own, prints each finding with its fingerprint, and
  fetches, merges, pushes and writes nothing.
- `status`: each board's name, directory and branch, and for a board that
  failed on this machine, the outcome and path of its open task.
- `install`: writes `~/Library/LaunchAgents/board.autosync.plist` with
  `plutil` and bootstraps it. It runs `board --personal call autosync.run`
  through `/bin/sh -c` every 300 seconds, or `--interval`, 60 to 3,600,
  and at load, with the `PATH` and `HOME` `install` ran with. Each round's
  output and errors are appended to
  `~/.local/state/board/autosync/autosync.log`, made under `umask 077` so
  only the owner can read it. A log past 1 MiB is moved to
  `autosync.log.1` before the round, replacing the older one, so the two
  files hold at most about 2 MiB. The log holds each round's report and
  stays on the Mac. When the log cannot be made, moved or written, the
  round still runs and its output goes to /dev/null. A loaded agent is booted out first, so when the
  bootstrap fails no agent is loaded and the new plist stays; run `install`
  again. `--dry-run` prints the plist.
- `uninstall`: boots the agent out and deletes its plist.

## One board's round

1. The path must be the top of its own checkout (`autosync::board::nested`).
   When the nearest checkout above it holds it, that checkout must ignore
   its folder, so `git check-ignore` matches `<folder>/`, and track nothing
   under it, no file and no submodule, so `git ls-files` prints nothing. Any
   other answer, a git error or an exit code autosync does not expect is
   refused as `nested`. Add the folder to the outer checkout's
   `.gitignore` to let the board sync.
2. Every push URL of the remote its branch follows, as git gives it with
   `pushInsteadOf` applied, must equal an entry of `origins` once scheme,
   user, `.git` and trailing slash are dropped (`autosync::origin::not_allowed`).
3. `board sync --guarded --branch <branch> --no-push`
   (docs/architecture/writes/sync/guarded.md) fetches and merges. It refuses
   another branch, staged files and a git operation in progress before it
   fetches, and a merge with any conflict before HEAD moves. It never accepts
   a rewritten remote. Uncommitted edits are never staged, stashed or pushed.
   The fetch and the push get `SSH_AUTH_SOCK` from Board's environment, so
   a key an ssh agent holds reaches an ssh remote.
4. Before the push, autosync looks for `.gitleaks.toml` or
   `.gitleaksignore` in the tree at the commit it would push and in the
   working tree. Either one stops the push with
   `autosync::scan::board_config`, since gitleaks would read it. Shared
   boards keep them out.
5. Then it runs `gitleaks git --ignore-gitleaks-allow` over exactly the
   commits the push sends: `<fetched>..<new>`, or every commit reachable from
   `<new>` when the remote has no branch yet. A finding, an error or a
   missing gitleaks 8.27.0 holds the push; the board stays merged locally.
   gitleaks reads each commit's diff with `--text --no-textconv`, so a
   `.gitattributes` cannot hide a file as binary, and with
   `--diff-merges=first-parent`, so a merge resolved by hand is scanned
   too. A secret only the remote side added then also holds the push.
   A second `gitleaks stdin` scans each pushed commit's message and the
   paths it touches, ending with a check token whose absence holds the push.
   A finding there has no fingerprint, so the fingerprints file cannot let
   it through.
6. A clean scan pushes `<new>` by its id to every push URL with
   `--force-with-lease=refs/heads/<branch>:<fetched>`, `--atomic`, no tags
   and no submodules. A push URL whose branch moved after the fetch refuses
   the push with `autosync::push::failed`, and the next round fetches and
   scans again. Only commits the scan passed leave this Mac.
7. `--atomic` covers one push URL, so one URL can take a push another
   refuses. A board with several push URLs also pushes when in step, under
   the lease `<new>`, so a lagging URL keeps it `push_failed`, named in the
   message, until the owner pushes the branch there by hand.

## False positives

The fingerprints file is `~/.config/board/autosync/gitleaksignore` on each
Mac, and it is the only way a finding is let through: the scan ignores
`gitleaks:allow` comments and the `GITLEAKS_CONFIG` variable. Each line is
a gitleaks fingerprint. `<commit>:<file>:<rule>:<line>` ignores one finding
in one commit; `run --dry-run` prints it as each finding's `fingerprint`,
which the owner copies by hand. `<file>:<rule>:<line>` ignores that finding
in every commit.

## Reports

- A failing board has one open task in the personal board, under `/tasks/`,
  titled `Board sync stopped for the <name> board on <machine>`, with the
  board's record in its context. The task is written with `tasks.add`,
  rewritten with `tasks.edit` when its outcome or number of findings
  changes, and closed with `tasks.done` after the next clean round on the
  same machine. Its last line, `Outcome: <outcome>`, is what `status` reads.
- A notification shows each time a board's task is opened, rewritten or
  closed.
- After each round, autosync runs `board ls --json --all /plugins` in the
  personal board and in each board it could check, and looks for a folder
  named after a built-in plugin with starlark code: a board's own copy of
  that plugin's code, which Board runs only through `board plugin run`.
  While one is found, the personal board has one task about it, titled
  `The personal board holds its own plugin code, seen on <machine>` when
  every copy is in the personal board, and `One of the boards this Mac
  syncs holds its own plugin code, seen on <machine>` when one is in
  another board, which the task does not name. The task lists the plugins
  and names the first record under `/autosync/boards/` as its context. It
  is opened with `tasks.add`, rewritten with `tasks.edit` when the list
  changes, each time with a notification, and closed with `tasks.done` once
  the copies are gone, after its text is rewritten so that a copy that
  comes back opens a new task. When copies move to a board that calls for
  the other task, autosync closes the first task with a text naming the
  task that now lists the copies. A task the owner closed stays closed
  until the list changes. A dry run writes no such task. A failed task
  write is one of the run's warnings, and the next round tries again.
- No task, notification or report holds a secret's text.

## Limits

- autosync looks for copies only in the personal board and in the boards
  under `/autosync/boards/`. Each `board call` in another board still
  warns of a copy there with `board::plugin::customised`.

- A secret no gitleaks rule matches is pushed.
- Starlark frees nothing during a call, and a call's memory has no cap, so
  every board in a run adds to one call's memory, and the run's scans of
  messages and paths share one cap of 6,000,000 to bound it: each character
  read counts 1 and each line scanned 64 more, about 9,000 short commits. A board whose scan would pass what is
  left stops with `autosync::scan::failed` and its own task, and later
  boards still sync. A board past the cap alone, such as a long history's
  first push, needs a scan and a push by hand.
