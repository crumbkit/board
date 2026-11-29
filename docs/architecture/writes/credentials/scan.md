# Credential scan

This file holds detail for docs/architecture/writes.md, Credentials.

Every write that reaches `Board::write_all` is checked for credentials
before `stage_commit`, so no git object holds a credential Board refused.
This covers `board put`, `put --file`, `put --batch`, a put through a
mount and a built-in plugin's `Host::put`. The command line turns the check
on when it knows a cache directory; a board opened without one, as tests
open it, checks nothing.

- A credential is anything gitleaks 8.19.0 or later finds with its built-in
  rules. `board_ops::gitleaks` runs it, and autosync uses the same version
  check, hidden variables and report reader.
- An in-process prefilter, `put::credential::could_hold`, reads each line a
  write adds, meaning a line the file it replaces does not hold. When no
  such line passes, gitleaks does not run. A line passes when it holds
  `-----BEGIN`, a word that starts with a known token prefix such as
  `ghp_` or `AKIA`, a URL with a password, or a run of 20 or more
  `A-Za-z0-9+=` characters mixing two of capitals, small letters and
  digits that is not a hex object id or a timestamp.
- Otherwise one `gitleaks stdin --redact` reads every such file on stdin,
  in an empty `scan-` scratch directory under the cache, with
  `GITLEAKS_CONFIG` and `GITLEAKS_CONFIG_TOML` dropped, so no gitleaks file
  can widen what passes. Board maps each finding's line to its file and
  keeps only the rule, file and line. It never reads gitleaks's Secret,
  Match or Line fields.
- A finding on a line the replaced file already held is ignored.
- Any other finding refuses the whole write with `board::put::credential`,
  naming the path, the rule, the line and, for a record, the pointer of the
  value on that line in `fields.pointer`. A batch names the line.
- When the prefilter asks for a scan and gitleaks is not on `PATH`, the
  write goes on and prints `warning: board::put::unscanned`; `put --json`
  sets `unscanned`. Autosync scans every push and refuses to push without
  gitleaks.
- A gitleaks older than 8.19.0, another exit code, a 10 s timeout or an
  unreadable report refuses with `board::put::unscanned`.
- A scratch directory a killed scan left is removed by a later scan once
  it is ten minutes old. A newer one may be another put's scan.

The prefilter misses a secret shorter than 20 characters with no known
prefix, one that `/`, `-`, `_` or `.` splits into short runs, and a hex
secret of exactly 40 or 64 digits. Autosync's push scan has no prefilter,
so it catches these before they leave the Mac.

## Storing a credential on purpose

`board put --allow-credential <rule>`, repeatable, lets one put or
`put --file` store values its rules find, once the owner approves with
Touch ID ([approval](approval.md)). A batch refuses the
flag with `board::cli::usage`, and a run under `BOARD_PLUGIN` refuses it
with `board::settings::from_plugin`. The written report lists each allowed
finding with its autosync fingerprint, `<commit>:<file>:<rule>:<line>`.
Autosync refuses to push that commit until the owner adds the line to
`~/.config/board/autosync/gitleaksignore`, which Board never writes. A
value on a line ending `gitleaks:allow` passes both scans.
