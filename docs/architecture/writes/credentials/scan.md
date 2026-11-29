# Credential scan

This file holds detail for docs/architecture/writes.md, Credentials.

Every write that reaches `Board::write_all` is checked for credentials
before `stage_commit`, so no git object holds a credential Board refused.
This covers `board put`, `put --file`, `put --batch`, a put through a
mount, a built-in plugin's `Host::put`, a put through a board that
`Host::board` opens, and the personal board's writes of pending effects
and answers, which scan with no rule allowed. The command line turns the
check on when it knows a cache directory; a board opened without one, as
tests open it, checks nothing.

- A credential is anything gitleaks 8.19.0 or later finds with its built-in
  rules. `board_ops::gitleaks` runs it, and autosync uses the same version
  check, hidden variables and report reader.
- An in-process prefilter, `put::credential::could_hold`, reads each line a
  write adds, meaning a line the file's blob in HEAD does not hold; a file
  HEAD lacks adds every line. It also reads each new path, logical and in
  the working tree, and the commit message with its `Board-Bulk` trailer.
  Bytes that are not UTF-8 are read with each invalid byte replaced. When
  no such line passes, gitleaks does not run. A line passes when it holds
  `-----BEGIN`, a word that starts with a known token prefix such as
  `ghp_`, `AKIA` or `dop_v1_`, a URL with a password, or a run of 20 or more
  `A-Za-z0-9+=` characters mixing two of capitals, small letters and
  digits that is not a hex object id or a timestamp.
- Otherwise one `gitleaks stdin --redact` reads every such file on stdin,
  in an empty `scan-` scratch directory under the cache, with
  `GITLEAKS_CONFIG` and `GITLEAKS_CONFIG_TOML` dropped, so no gitleaks file
  can widen what passes. Board maps each finding's line to its file and
  keeps only the rule, file and line. It never reads gitleaks's Secret,
  Match or Line fields.
- A finding is ignored when every line from its StartLine to its EndLine
  is one HEAD's blob already held, so a key whose BEGIN and END lines HEAD
  holds still counts.
- A finding in a path or the commit message refuses the whole write with
  `board::put::credential`, naming only the rule, and `--allow-credential`
  cannot admit it.
- Any other finding refuses the whole write with `board::put::credential`,
  naming the path, the rule, the line and, for a record, the pointer of the
  value on that line in `fields.pointer`. A pointer shows `*` for each key
  of 20 or more characters or that the prefilter passes, since a key can be
  the credential. A batch names the line.
- Put runs only the Homebrew gitleaks at Homebrew's fixed prefix,
  `board_ops::gitleaks::TRUSTED`: `/opt/homebrew/bin/gitleaks` on an Apple
  silicon Mac. It never searches `PATH`, so a program earlier on `PATH`
  that calls itself gitleaks is never run.
- When the prefilter asks for a scan and no gitleaks is at that path, the
  write is refused with `board::put::unscanned` and nothing is written.
  Autosync's push scan stays as a second check.
- Put passes gitleaks `--ignore-gitleaks-allow`, so a line ending
  `gitleaks:allow` is scanned like any other. Only the owner's approval
  lets a credential into a record.
- A gitleaks older than 8.19.0, another exit code, a 10 s timeout or an
  unreadable report refuses with `board::put::unscanned`. `gitleaks
  version` runs until it passes once in a run of Board.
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
`~/.config/board/autosync/gitleaksignore`, which Board never writes.
Autosync's push scan still honours `gitleaks:allow` on a line edited by
hand.
