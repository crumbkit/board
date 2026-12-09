# autosync

The autosync plugin keeps each board the owner listed in step with its
remote, from a launchd agent, and pushes only commits a gitleaks scan
passed. It is a Starlark plugin in plugins/autosync/, and its README has the
commands and codes.

- Each board is an `autosync/board/v1` record at `/autosync/boards/<name>`
  in the personal board, with its path, branch and allowed push URLs.
- `add` writes the record. `run` skips a record that does not read as an
  `autosync/board/v1` record, with `autosync::board::invalid`.
- A run, for each board in turn:
  - Checks that the path is its own checkout and that every push URL is
    allowed, through `git` programs the manifest declares.
  - Runs `board sync --guarded --branch <branch> --no-push`, the
    [guarded sync](../../architecture/writes/sync/guarded.md).
  - Scans the commits from the fetched remote commit to the merged one,
    their messages and paths included, with the trusted gitleaks, and
    pushes the merged commit by id under a lease on the fetched commit
    only when the scan is clean.
- A board that fails gets one open task in the personal board per machine,
  written through the tasks plugin, rewritten when the outcome changes and
  closed when the board is clean. A notification is shown each time the
  task is written.
- The plugin keeps no file outside the board: no status file, log or lock.
- No finding's secret is kept. `run --dry-run` prints the rule, commit,
  file, line and fingerprint of each finding.
  [scan.md](../../architecture/writes/credentials/scan.md) has the detail.
