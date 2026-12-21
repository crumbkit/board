---
name: autosync
description: 'Keeps each board the owner listed in step with its remote on an interval, pushing only commits a gitleaks scan passed. Use it to see why a board stopped syncing.'
---

# autosync

## See why a board stopped syncing

1. Run `board --personal call autosync.status`. A board that failed on this
   machine has its last `outcome` and the path of its open `task`.
2. Read the task with `board --personal get <task>`. Tell the owner what it
   says. Do not fix a refused board yourself: each refusal waits for the
   owner.
3. For findings, run `board --personal call autosync.run --dry-run`, which
   prints each finding's rule, file, line and fingerprint and changes
   nothing. Never print the secret.
4. The task is titled `Board sync stopped for the <name> board on
   <machine>`. It closes itself after the next clean round on that machine.
5. When no task explains it, read the launchd agent's log,
   `~/.local/state/board/autosync/autosync.log`, with the log before it in
   `autosync.log.1`. It holds each round's report and errors.

## Add a board

- Only the owner adds a board. `board --personal call autosync.add --name
  <name> --path <directory> --origin '<url> <url>'` writes the record.

## Codes

- `autosync::origin::not_allowed`: the board would push to a URL its record
  does not list. Tell the owner the URL.
- `autosync::board::nested`, `autosync::board::missing`,
  `autosync::board::invalid`: the record or its path is not a checkout of
  its own. A board inside another checkout syncs only when that checkout's
  `.gitignore` ignores its folder and tracks nothing there. Tell the owner.
- `autosync::scan::found`: the scan flagged commits. The only way through
  is a fingerprint the owner adds to
  `~/.config/board/autosync/gitleaksignore`; a `gitleaks:allow` comment
  does not let a finding through.
- `autosync::scan::board_config`: the board holds `.gitleaks.toml` or
  `.gitleaksignore`. Tell the owner the message.
- `autosync::scan::scanner_missing`: gitleaks 8.27.0 or later is not at
  Homebrew's fixed path (`/opt/homebrew/bin/gitleaks` on an Apple silicon
  Mac). Autosync never runs a gitleaks found on PATH.
- `autosync::scan::failed`, `autosync::push::failed`: the scan or the push
  failed, and nothing unscanned left the Mac. The next round tries again.
  When the message names a push URL that refused the push, or says the
  commits are more than one round scans, the next round fails the same
  way: tell the owner the message.
- `board::sync::*`: the guarded sync refused. Tell the owner the message.
- Any other code: tell the owner the message.
