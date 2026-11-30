# Credential scan

This file holds detail for docs/architecture/writes.md, Credentials.

Every write that reaches `Board::write_all` is checked for credentials
before `stage_commit`, so no git object holds a credential Board refused.
This covers `board put`, `put --file`, `put --batch`, a put through a
mount, a built-in plugin's `Host::put`, a put through a board that
`Host::board` opens, and the personal board's writes of pending effects
and answers, which scan with no rule allowed. A `put --file` that goes
to the board's store as an attachment, because it is over 1 MiB or is
not UTF-8, sends its bytes to the same scan before they reach the store,
and any finding refuses it whatever `--allow-credential` names, so
nothing is stored. The command line always turns the check on. A run
that knows no cache directory refuses every write with
`board::put::unscanned`, because the scan has nowhere to run. A board
opened in a test that names no gitleaks checks nothing.

- A credential is anything gitleaks 8.27.0 or later finds with its built-in
  rules. `board_ops::gitleaks` runs it, and autosync uses the same version
  check, hidden variables and report reader. Releases 8.19 to 8.26 number
  each chunk's lines from 1, so a finding past the first chunk would map to
  an early line that HEAD may hold; 8.27.0 numbers lines from the start of
  the input.
- gitleaks 8.27.0 to 8.30.1 still read stdin in fragments and match each
  alone: one read of up to 100,000 bytes, of whatever size the pipe gives,
  then byte by byte, up to 25,000 more, until a blank line. A match that
  crosses a fragment's end is in neither fragment, so an input with no
  blank line for 25,000 bytes once hid a token at a fixed byte. Board sends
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
  `api key:` cannot make a match with the token. The windows leave three
  cases. A match that spans a blank line of the input itself, such as the
  gap after an encrypted private key's headers, is cut when a gitleaks read
  happens to end before that blank line, as in any gitleaks scan. A match
  longer than 12,000 bytes that a window cuts is found only if the rule
  still matches the part one window holds. A match cut at a window's edge
  can also be reported where the input holds none whole, and Board refuses
  it as a finding.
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
  characters. A report that does not hold a finding on the token's line
  means gitleaks skipped the input, and the write is refused with
  `board::put::unscanned`, so any input gitleaks skips, for a reason known
  today or one a later release adds, fails closed. Board drops the token's
  finding, takes one from each other finding's line, maps it to its file
  and keeps only the rule, file, lines and columns. It never reads
  gitleaks's Secret, Match or Line fields.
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
  on a line a finding spans, counted or held, since gitleaks's match may
  take in the key. A batch names the line.
- A refusal raised before the scan, such as a bad `$type`, sends its path
  to gitleaks and refuses as a finding in a path when it finds one, so no
  refusal prints a path that holds a credential. A put into a mount that
  takes no writes is checked the same way.

### What a refusal shows

No put refusal, warning or pending effect shows a span gitleaks flags.
`Gitleaks::redact` sends every text a refusal shows, such as a schema
refusal's message, its hint, its pointer, a batch line's refusal and a
dropped or kept field's pointer, to one gitleaks process and shows each
span a finding covers as `*`; a second scan checks the result, and a text
gitleaks still flags shows as `*` whole. When gitleaks skips the texts read
together, each is redacted alone, and a text it still skips alone shows as
`*` whole, since nothing proves what it holds. The texts are sent in the
same windows as every scan, so a token is cut wherever it sits in a long
text. gitleaks 8.30.1 gives byte columns from 1 on a fragment's first line
and from 2 on later lines, and a window can start a fragment, so the span
cut starts one byte before the column counted from 2 and runs one byte
past its end. A decoded match, such as one in `U+` escapes, can end before
it starts, so the span then runs to the end of the line, and a match that
crosses from one window into the next is cut as the whole lines it spans. A text gitleaks finds nothing in is shown as it
is, however long.

The command line does the same for everything a failed run prints, on
stdout and stderr, whichever command refused, so a value clap quotes from
`--expect` or `--wait`, a path refused for an empty or `..` segment, a
missing path, `mount add`'s refusal of a directory that is no repository
and a plugin's refusal of its input show `*` too. A JSON document is read
string by string, keys included, and printed again in its layout. When
gitleaks cannot run, each word the prefilter `put::credential::prefilter`
passes shows as `*` instead; the prefilter is a guess and misses shapes
gitleaks finds, and it never decides whether a write is scanned.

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
- When no gitleaks is at that path, every write is refused with
  `board::put::unscanned` and nothing is written. Autosync's push scan
  stays as a second check.
- Put passes gitleaks `--ignore-gitleaks-allow`, so a line ending
  `gitleaks:allow` is scanned like any other. Only the owner's approval
  lets a credential into a record.
- A gitleaks older than 8.27.0, a report without the check token, another
  exit code, a 30 s timeout or an unreadable report refuses with
  `board::put::unscanned`. `gitleaks
  version` runs until it passes once in a run of Board.
- A scratch directory a killed scan left is removed by a later scan once
  it is ten minutes old. A newer one may be another put's scan.

Autosync's push scan runs `gitleaks git` over what the pushed commits
change in files, which reads no commit message and no file name, so a
second `gitleaks stdin` reads each pushed commit's message and the paths
it touches, from `git log --name-only`, before the push. That input also
starts with the `board` line and ends with a check token, and a report
without the token stops the push, so a message whose bytes make gitleaks
skip the input cannot carry a token to the remote. `git log` runs with
`-c i18n.logOutputEncoding=UTF-8`, so a repository's own setting cannot
re-encode each message, such as to UTF-16, into bytes gitleaks does not
match. A finding there
names its commit, `commit message` or `file name` and its line, holds
neither text, and has no fingerprint, so no line in the fingerprints file
lets it through. Autosync runs gitleaks under `/usr/bin/nice`, by its
absolute path, so a program earlier on `PATH` that calls itself nice
cannot stand in for the scan. Both of its gitleaks processes run in a
fresh `scan-` scratch directory under autosync's state folder, because
`gitleaks stdin` reads `.gitleaks.toml` and `.gitleaksignore` from its
working directory, and a file in the state folder could otherwise let a
secret in a message or a path through.

Scanning every put costs one gitleaks process per write; the put row of
/suites/bench-put-row records what it takes against put's 300 ms budget.

Neither scan can refuse a credential stored in pieces, because gitleaks
finds nothing in any one piece: a private key put without its BEGIN or
END line, or a token split across two lines or two files, is written and
pushed. Once the missing piece is added, the put that adds it is refused,
but the pieces already in history hold the secret.

gitleaks also misses a credential in a form it does not decode, and both
scans pass it: text in UTF-16, even with a byte-order mark, since Board
reads bytes that are not UTF-8 with each invalid byte replaced; bytes
compressed with gzip; a token split across lines; a token in rot13; and a
token with zero-width characters between its letters. Neither scan reads
a commit's author or committer name or email, which come from git's
config or the `GIT_AUTHOR_*` and `GIT_COMMITTER_*` variables, so a token
there is committed and pushed. A put that passes is therefore no proof
that a write holds no secret.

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
