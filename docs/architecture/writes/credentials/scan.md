# Credential scan

This file holds detail for docs/architecture/writes.md, Credentials.

## Threat model

The scan protects against a credential leaving the machine by mistake
when `board sync` pushes commits to a remote or when `board put --file`
uploads an attachment to a configured store, and it fails closed when
gitleaks cannot run. It does not try to stop someone who means to push a
credential and shapes the input to get past gitleaks. Known limits:

- Encodings not decoded by gitleaks or Board's escape-layer decoder
  (such as `IBM037`, UTF-16, compressed bytes, rot13, or tokens split by
  zero-width characters).
- Matches cut across a blank line of the input, across Board's windows,
  or longer than the 12,000 bytes two windows share.
- Commit author/committer names and emails (which come from git config).
- A `Board` opened in code without `Board::scan_with`, which syncs and
  uploads unscanned (the CLI always calls `Board::scan_with` for `sync`
  and `put`).

## Where scanning runs

1. **`board sync` (the push boundary)**:
   - Runs right before EVERY `git push` — across `Plain`,
     `AcceptRewrite`, and `Guarded` modes (running alongside any guard's
     `before_push` check), on first push to an empty remote
     (`fetched == None`), and on every retry after a rejected push.
   - Pushes the exact commit OID that was scanned, so concurrent local
     puts cannot slip unscanned commits into the push.
   - Scan time is excluded from git's network deadline.
   - `--no-push` and syncs with 0 outgoing commits (`new == fetched`) do
     not invoke gitleaks.
   - Walks all commits in `fetched..new` (or `..new` when `fetched` is
     `None`) directly via `gix` (no extra git subprocesses), collecting
     each commit's raw message bytes, added/modified file paths, and
     added/modified file/symlink blobs (diffing against every parent
     tree; any outgoing blob over `MAX_RECORD_BYTES` fails closed with
     `board::sync::unscanned`).
   - Sends all collected messages, paths, and file contents (raw,
     `decoded_strings`, and up to `DECODE_LIMIT = 4` `decoded_layers`,
     with NUL bytes replaced so they cannot truncate the input) to a
     single `Gitleaks::stdin` run.
   - A finding in a file blob is ignored only when at least one parent
     commit's blob at the same path already held every line the finding
     spans consecutively and in order. Lines still escaped after
     `DECODE_LIMIT` decodes are refused with rule `board-escape-depth`.
   - Refusals (`board::sync::credential` / `board::sync::unscanned`)
     stop the sync before `git push` and NEVER echo the matched secret,
     commit message, or any flagged file path. Path findings take
     precedence over message and file findings so a file finding only
     names a path that passed the same scan.
2. **`board put --file` remote attachment upload**:
   - When `.board/board.json` configures a `store` and `--file` uploads
     bytes over 1 MiB or non-UTF-8 bytes outside the git tree, Board
     scans those bytes (and the attachment's path) before uploading to
     the store, refusing with `board::put::credential` or
     `board::put::unscanned` without uploading.
   - Normal local `board put`, `put --batch`, `put --file` (inline, no
     store upload), and `put --as-is` do NOT invoke gitleaks.
3. **`plugins/autosync`**:
   - Keeps its independent pre-push scan via `Host::gitleaks()`
     (`plugins/autosync/scan.star`).

## How `Gitleaks::stdin` runs

- Runs only the trusted gitleaks binary at Homebrew's fixed prefix
  (`board_ops::gitleaks::TRUSTED`, never searching `PATH`), version
  `>= 8.27.0`, in an empty `scan-` scratch directory under
  `<cache>/board/gitleaks`, with `GITLEAKS_CONFIG` and
  `GITLEAKS_CONFIG_TOML` stripped and `--ignore-gitleaks-allow --redact`
  passed so no repository config or `gitleaks:allow` comment can bypass
  it.
- Every stdin payload starts with `LEAD` (`board\n`), replaces blank
  lines with backticks to preserve line numbering, splits inputs over
  20,000 bytes into overlapping windows (12,000-byte overlap), and ends
  with a random `Checked` canary token. A missing canary, missing
  binary, old version, missing cache dir, timeout, non-zero exit,
  unreadable report, or out-of-bounds finding line fails closed as
  `board::sync::unscanned` (or `board::put::unscanned` for attachments).
- Deadlines start at 30 s and grow by `PER_MIB` (4 s per MiB read).
