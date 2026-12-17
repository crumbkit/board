# Credential scan

This file holds detail for docs/architecture/writes.md, Credentials.

## Threat model

The scan protects against a credential written by mistake into a record,
an attachment, a path or a commit message, and it refuses the write when
gitleaks cannot run. It does not try to stop someone who means to store
or push a credential and shapes the input to get past gitleaks. Some
defences below go further, but these are known limits, not guarantees:

- Encodings. A message stored under another encoding header such as
  `IBM037`, text in UTF-16, compressed bytes, rot13 or a token split by
  zero-width characters.
- NUL bytes inside a message or a file.
- File-type signatures that make gitleaks skip its input, at byte 0 or at
  a fixed offset.
- Matches cut across a blank line of the input, across Board's windows,
  or longer than the 12,000 bytes two windows share (Open cases below).
- A `Board` opened in code without `Board::scan_with`, which commits
  unscanned.

Every write that reaches `Board::write_all` is checked for credentials
before `stage_commit`, so no git object holds a credential Board refused.
This covers `board put`, `put --file`, `put --batch`, a put through a
mount, a built-in plugin's `Host::put` and a put through a board that
`Host::board` opens. A `put --file` that goes
to the board's store as an attachment, because it is over 1 MiB or is
not UTF-8, sends its bytes to the same scan before they reach the store,
and any finding refuses it, so nothing is stored. The command line always turns the check on. A run
that knows no cache directory refuses every write with
`board::put::unscanned`, because the scan has nowhere to run. A board
opened in a test that names no gitleaks checks nothing.

- A credential is anything gitleaks 8.27.0 or later finds with its built-in
  rules. `board_ops::gitleaks` runs it. The autosync plugin runs the same
  trusted gitleaks through its `gitleaks` program, which hides the same
  variables, and checks the version itself. Releases 8.19 to 8.26 number
  each chunk's lines from 1, so a finding past the first chunk would map to
  an early line that HEAD may hold; 8.27.0 numbers lines from the start of
  the input.
- gitleaks 8.27.0 to 8.30.1 still read stdin in fragments and match each
  alone: one read of up to 100,000 bytes, of whatever size the pipe gives,
  then byte by byte, up to 25,000 more, until a blank line. gitleaks
  counts a line of only spaces, tabs and carriage returns as blank too. A
  match that crosses a fragment's end is in neither fragment, so an input
  with no blank line for 25,000 bytes once hid a token at a fixed byte, and
  an input's own blank line, such as the gap after an encrypted private
  key's headers, often ended a fragment inside the key. Board sends each
  blank line of the input as a line holding one backtick, which keeps the
  line count, so the only blank lines gitleaks sees are Board's own. The
  generic rules allow a backtick where they allow whitespace between a
  key word's `=` or `:` and its value, but at most five such characters,
  so a value that a blank line parts from `api_key:` is found only when it
  is indented by 2 spaces or fewer, or quoted and indented by 1 or fewer
  (Open cases below). Board then sends
  an input over 20,000 bytes as windows of at most 20,000 bytes
  (`board_ops::gitleaks` windows), each ending at a line start when one is
  within 2,000 bytes, neighbours sharing at least 12,000 bytes, and each
  followed by a blank line and the line `board`. A blank line then comes
  within 20,008 bytes of every byte, so every fragment ends between two
  windows, and every match up to 12,000 bytes long, which takes in a
  16384-bit RSA private key, is whole in at least one window. Board numbers
  each finding back to its input line and column, keeps a finding two
  windows both report once, and widens one that crosses from one window
  into the next to the whole lines either holds of it. The line `board`
  also comes before the check token, so an input whose last line ends with
  `api key:` cannot make a match with the token. A match cut at a window's
  edge can be reported where the input holds none whole, and Board refuses
  it as a finding. The open cases that remain are listed under Open cases
  below.
- Every write sends gitleaks the whole of each file whose text differs
  from the file's blob in HEAD, each new path, logical and in the working
  tree, and the commit message with its `Board-Bulk` trailer. No prefilter
  decides whether gitleaks runs (the owner's answer
  /projects/board/answers/20261129T2137Z-469f). Bytes that are not UTF-8
  are read with each invalid byte replaced. One `gitleaks stdin --redact`
  reads them all on stdin, in an empty `scan-` scratch directory under
  Board's cache folder, `<cache>/board/gitleaks`, with `GITLEAKS_CONFIG`
  and `GITLEAKS_CONFIG_TOML` dropped, so no gitleaks file can widen what
  passes. gitleaks 8.30.1 reads the first bytes of stdin as a file type
  and scans nothing, exiting 0, when they match a type it does not read.
  Some types match at byte 0, such as a Windows or ELF program, or a
  bzip2, zip or PDF file (`MZ`, `\x7fELF`, `BZh`, `PK\x03\x04`,
  `%PDF`), and others at a fixed offset further in: `DICM` at byte 128,
  `ustar` at byte 257 and `CD001` at byte 32769. Every input starts with
  the line `board` (`board_ops::gitleaks::LEAD`), so a write that starts
  with a byte-0 signature is still scanned. No first line can cover every
  offset, so every input also ends with a line holding a check token
  (`board_ops::gitleaks::Checked`): a token in the shape of gitleaks's
  `github-pat` rule, made for that scan from a fixed prefix and 36 random
  letters and digits. The token holds no letter l, in either case, so a scan
  of an input that gitleaks read is never reported as skipped because of the
  token. A report that does not hold a finding on the token's line
  means gitleaks skipped the input, and the write is refused with
  `board::put::unscanned`, so any input gitleaks skips, for a reason known
  today or one a later release adds, fails closed. Board drops the token's
  finding, takes one from each other finding's line, maps it to its file
  and keeps only the rule, file, lines and columns. It never reads
  gitleaks's Secret, Match or Line fields.
- A file whose text holds a JSON string escape is also sent as a copy with
  each escape as spaces of its own length: `\b`, `\f`, `\n`, `\r`, `\t`,
  `\"`, `\\` and `\/` as two, and `\u` with four hex digits as six
  (`board_ops::gitleaks::spaced_escapes`). In JSON text a newline is the
  two characters `\n`, so a key right after one sits after a letter,
  where a rule that needs a word boundary, such as aws-access-token, does
  not match it. The copy has the file's lines and columns, so a finding in
  it counts as one in the file, and a finding in both counts once.
- A finding is ignored only when HEAD's blob holds its lines from
  StartLine to EndLine consecutively and in the same order, so a key whose
  END line a later put adds, or whose lines HEAD held in another order,
  counts. A finding on a line Board did not send refuses with
  `board::put::unscanned`.
- A finding in a path or the commit message refuses the whole write with
  `board::put::credential`, naming only the rule.
- Any other finding refuses the whole write with `board::put::credential`,
  naming the path, the rule, the line and, for a record, the pointer of the
  value on that line in `fields.pointer`. A pointer shows `*` for each key
  on a line a finding spans, counted or held, since gitleaks's match may
  take in the key. A batch names the line.
- A refusal raised before the scan, such as a bad `$type`, sends its path
  to gitleaks and refuses as a finding in a path when it finds one, so no
  refusal prints a path that holds a credential. A put into a mount that
  takes no writes is checked the same way.

### What a refusal shows

[refusals.md](refusals.md) says what a put refusal, a schema fault, a
placeholder and the help of a plugin command show in place of a
credential.

## Open cases

These gaps are known and not closed by this scan.

- A match longer than 12,000 bytes that a window cuts is found only if the
  rule still matches the part one window holds. A JSON Web Token on one
  line of about 27 KB was written, though plain `gitleaks stdin` found it,
  because no 20,000-byte window held the second `.` the `jwt` rule needs.
  Plain gitleaks misses such a token too once the line is longer still,
  near 53 KB. Autosync's `gitleaks git` found the 27 KB token in a file,
  so its push would be held, but the same token in a commit message would
  pass the names scan, which uses the same windows.
- A rule that allows only whitespace across a blank line, and not a
  backtick, no longer matches across it.
- A value that a blank line parts from its key word can be missed. The
  generic-api-key rule allows at most five quotes, whitespace characters
  or `=` between the `:` and the value, and the backtick Board sends for
  the empty line adds one to that run. So `api_key:`, an empty line, and
  then a value indented by 3 or more spaces, or quoted and indented by 2
  or more, is found by plain `gitleaks stdin` but not by Board. A put
  writes it, an `rm -m` message holding it is committed, and autosync's
  scan of commit messages and paths passes it, since that scan uses the
  same windows. Autosync's `gitleaks git` reads a file's own text, so a
  push of a file holding it is held. This is a known limit under the
  Threat model: no fix is planned.
- A `Board` opened in code without `Board::scan_with` commits unscanned,
  and nothing enforces the call. Every production writer the reviews
  traced scans: the command line, the asker's personal board, the timing
  recorder, `Host::board` and `Board::open_like`. A future writer that
  forgets the call would write unscanned without a warning.

## Storing a credential on purpose

No flag lets a put store a value gitleaks finds: every finding refuses
the write. A test value is a placeholder gitleaks allows, or is built at
run time. Autosync's push scan ignores `gitleaks:allow` too; only a
fingerprint in its fingerprints file lets a finding in a file through.
