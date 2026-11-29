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
- An in-process prefilter, `put::credential::could_hold`, reads every line
  of each file whose text differs from the file's blob in HEAD, each new
  path, logical and in the working tree, and the commit message with its
  `Board-Bulk` trailer. Bytes that are not UTF-8 are read with each invalid
  byte replaced. When no line passes, gitleaks does not run. A line passes
  when it holds `-----BEGIN`, a known token prefix such as `ghp_`, `AKIA`,
  `ABIA` or `dop_v1_` at the start of a word or anywhere 16 letters and
  digits follow it, a URL with a password, a `hooks.slack.com` URL, a
  generic key assigned a 40- or 64-digit hex value, such as
  `api_key = <hex>`, or a run of 20 or more `A-Za-z0-9+=` characters
  holding a letter and a digit that is not a hex object id, a 26-character
  record id or a timestamp. A line also passes when, decoded up to five
  times from percent escapes, `\u` escapes, or hex runs of 32 or more
  digits and base64 runs of 16 or more characters that decode to printable
  text, it would pass, since gitleaks decodes the same encodings. These
  rules live in `put::credential::prefilter`.
- Otherwise one `gitleaks stdin --redact` reads the whole of every such
  file on stdin, since a line the prefilter skips, such as a private key's
  END line, can complete a credential,
  in an empty `scan-` scratch directory under Board's cache folder,
  `<cache>/board/gitleaks`, with
  `GITLEAKS_CONFIG` and `GITLEAKS_CONFIG_TOML` dropped, so no gitleaks file
  can widen what passes. Board maps each finding's line to its file and
  keeps only the rule, file and line. It never reads gitleaks's Secret,
  Match or Line fields.
- A finding is ignored only when HEAD's blob holds its lines from
  StartLine to EndLine consecutively and in the same order, so a key whose
  END line a later put adds, or whose lines HEAD held in another order,
  counts. A finding on a line Board did not send refuses with
  `board::put::unscanned`.
- A finding in a path or the commit message refuses the whole write with
  `board::put::credential`, naming only the rule, and `--allow-credential`
  cannot admit it.
- Any other finding refuses the whole write with `board::put::credential`,
  naming the path, the rule, the line and, for a record, the pointer of the
  value on that line in `fields.pointer`. A pointer shows `*` for each key
  on a line a finding spans, whatever its length, and for each key of 20 or
  more characters or that the prefilter passes, since a key can be the
  credential. The path shows `*` for each segment the prefilter passes,
  since a plugin can make a path from content, as `tasks add` does from a
  title. A batch names the line.
- A refusal raised before the scan, such as a bad `$type`, runs gitleaks
  on a path the prefilter passes, and refuses as a finding in a path when
  it finds one, so no refusal prints a path that holds a credential. A
  put into a mount that takes no writes is checked the same way.
- No put refusal or warning echoes text the prefilter passes. A schema
  refusal that quotes a value or a key, a pointer through a map key, a
  batch line's refusal and the dropped-field warning show `*` for each
  word, key or path segment the prefilter passes (`put::credential::shown`).
  Board redacts by the prefilter alone, with no gitleaks run, because the
  prefilter passes everything the scan sends to gitleaks, so the shown
  text never holds what the scan would flag. The cost is that a long
  mixed run that is no secret, such as a macOS temporary folder's name,
  also shows as `*` in a refusal.
- An owner's put under `effects/`, which he signs before it is written, is
  scanned before Board builds the statement, with its path when HEAD lacks
  the file, and any finding refuses it. The record a built-in plugin asks
  the owner to sign through `Host::sign_owner_write`, as `autosync add`
  does, is scanned with its path the same way before the statement is
  built.
- Put and autosync's push scan run only the Homebrew gitleaks at
  Homebrew's fixed prefix, `board_ops::gitleaks::TRUSTED`:
  `/opt/homebrew/bin/gitleaks` on an Apple silicon Mac. They never search
  `PATH`, so a program earlier on `PATH` that calls itself gitleaks is
  never run. This guards against a mistake in `PATH` only: a process
  running as the owner can replace the program at that path, or commit
  with git directly.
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
secret of exactly 40 or 64 digits with no key word before it. Autosync's
push scan has no prefilter, so it catches these before they leave the Mac.
Autosync runs gitleaks under `/usr/bin/nice`, by its absolute path, so a
program earlier on `PATH` that calls itself nice cannot stand in for the
scan.

Neither scan can refuse a credential stored in pieces, because gitleaks
finds nothing in any one piece: a private key put without its BEGIN or
END line, or a token split across two lines or two files, is written and
pushed. Once the missing piece is added, the put that adds it is refused,
but the pieces already in history hold the secret. A put that passes is
therefore no proof that a file holds no secret.

## Storing a credential on purpose

`board put --allow-credential <rule>`, repeatable, lets one put or
`put --file` store values its rules find, once the owner approves with
Touch ID ([approval](approval.md)). A batch refuses the
flag with `board::cli::usage`, and a run under `BOARD_PLUGIN` refuses it
with `board::settings::from_plugin`. A put through a board that a
plugin's `Host::board` opens, and the personal board's writes of answers
and pending effects, allow no rule. The written report lists each allowed
finding with its autosync fingerprint, `<commit>:<file>:<rule>:<line>`,
whose commit holds the file: through a mount, the mounted repository's.
Autosync refuses to push that commit until the owner adds the line to
`~/.config/board/autosync/gitleaksignore`, which Board never writes.
Autosync's push scan still honours `gitleaks:allow` on a line edited by
hand.
