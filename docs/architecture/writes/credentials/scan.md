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
  characters. A report that does not hold a finding on the token's line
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

No put refusal or warning shows a span gitleaks flags.
`Gitleaks::redact` sends every text a refusal shows, such as a schema
refusal's message, its hint, its pointer, a batch line's refusal and a
dropped or kept field's pointer, to one gitleaks process and shows each
span a finding covers as `*`; a second scan checks the result, and a text
gitleaks still flags shows as `*` whole. When gitleaks skips the texts read
together, each is redacted alone, and a text it still skips alone shows as
`*` whole, since nothing proves what it holds. A text that holds a JSON
pointer's `~1` or `~0` escapes, as a refusal names a key, is also scanned
with each run of them decoded and padded to its length, and a finding in a
run cuts the whole run. The texts are sent in the
same windows as every scan, so a token is cut wherever it sits in a long
text. gitleaks 8.30.1 gives byte columns from 1 on a fragment's first line
and from 2 on later lines, and a window can start a fragment, so the span
cut starts one byte before the column counted from 2 and runs one byte
past its end. A decoded match, such as one in `U+` escapes, can end before
it starts, so the span then runs to the end of the line, and a match that
crosses from one window into the next is cut as the whole lines it spans. A text gitleaks finds nothing in is shown as it
is, however long. A text that holds a JSON string escape is scanned a
second time as its spaced copy, and a span found in
the copy is cut from the text at the same bytes. A text that holds `\u` escapes behind
an escaped backslash, as a refusal prints a value stored as
`\\u0067\\u0068…`, is scanned a third time with each such escape
written with one backslash, wherever it sits, and every other byte kept
(`board_ops::gitleaks::halved_escapes`). gitleaks decodes `\u` escapes
behind one or two backslashes but not four. The copy has no padding, so
a token with only some characters escaped reads as one word, and a span
found in it cuts the bytes of the text it came from, each escape whole.

A schema fault is read when its refusal is made, before anything escapes
it for printing, as the record holds it (`Board::shown_faults`): as the
line `at <pointer>: <fix>`, so a rule that needs the property's name
before the value, such as generic-api-key after `api_key`, sees both, and
as its pointer alone. When the scan changes the line, the fault's `fix`
prints as `*` whole. gitleaks reports a match it decodes, such as a key
written as `\u` escapes in a property name, with an end column of 0, and
the cut may then leave the key beside the `*`, so no part of a changed
line's fix is kept, and `fields.faults` never holds what the line cut. An
escape written later, such as `\0` for a NUL in a property name after a
backslash, cannot join a credential to the character before it, because
the credential is already cut. A put, `put --batch` (every refused line
with one gitleaks process), a plugin's input and output and `plugin run`
read their faults so. When gitleaks cannot finish this scan, each fault
text shows as `*`, and the refusal's own scan then fails closed as below.
The same scan reads the parts of each placeholder of the smallest input
(`board_validate::Placeholder`), each as its own text without the angle
brackets: the description or the property's name before the cut to 80
characters, and the fixed text the `pattern` starts with. A key in a
placeholder is followed by `>` or `<`, which no rule that needs a quote,
a space, `;` or a line end after the key accepts, as stripe-access-token
and generic-api-key need; and a key that the cut parts has a printed part
gitleaks no longer flags. Read alone, each still counts. When the scan
changes a part, the placeholder prints as `<*>`, with no prefix, and the
part keeps its changed text.
This first scan runs one round, because the refusal's own scan reads the
same texts again and checks what was cut. A placeholder part that the
first scan masked reads the same the second time, so the second scan
does not count it as a fault it cut, and the refusal lists every fault
at its pointer. A put's refusal is marked as
scanned once it has passed both, so a later step of the same put shows it
as it is: a put whose record fails its schema under a name that holds a
key runs gitleaks 4 times, as it did before refusals listed every fault.
A line of `put --batch` is not scanned on its own when it is refused;
the batch reads every refused line's faults with one process and then
its own refusal, so a refused batch runs gitleaks 4 times, or 5 when a
key is in a property name, as before. A plugin's refused input or
output is read in one process as its faults and as the refusal it prints
(`Board::shown_refused`). When that process finds nothing, the refusal
is marked as read with a hash of its texts, and the run's output scan
skips it when the run printed that refusal and nothing else, so `plugin
run` of a refused output runs gitleaks once, or twice when a key is in a
property name, as before. When it finds something, each fault whose line
it changed prints its fix as `*` and the run's output is scanned as any
failed run's is.

`-h` and `--help` of a plugin command are scanned the same way before
they print (`Grafted::shown`): each value of the example line as
`--<flag> <value>`, so a rule that needs the flag's name sees it, and the
smallest input of a stdin example, with the parts of each placeholder,
as a refusal reads them. Any other words that clap reads as help, such
as `-hh` or `-h=x`, end the parse with help that was not scanned; Board
then scans the example and parses again, so the help printed holds the
scanned example (`run::scanned_parse`). A value the scan cuts together with
its flag prints as `<flag>`, and a span inside a value prints as `*`. A
string of the stdin example that a span reaches into prints as `"*"`
whole, so the example stays JSON. When
gitleaks cannot finish the scan, the example gives every flag as
`<flag>` and prints no stdin example. A flag's description, which comes
from the schema, is printed as the schema holds it, as on main.
`board commands list` prints each plugin command's example from the same
values and exits 0, so it scans the examples of every command it lists
the same way first, with one gitleaks process (`graft::shown`).

The reason the index keeps for a degraded record, which `board check`
prints, is the first fault's line, and no scan reads it before it is
escaped. A property name in the line, the pointer and each name the fix
lists, is quoted as Rust's debug format writes it, which doubles every
backslash. Each escape of a control character in the rest of the line
doubles the backslashes right before it, as Rust's debug format writes a
backslash (`board_model::controls_escaped`): `\` and a NUL print `\\\0`,
which the spaced copy reads as an escaped backslash and then `\0`, so a
key after them starts a word and is found in the whole-output scan. A
fault's pointer writes `/` in a key as `~1` and `~` as `~0`, so a key
right after either follows a digit there; the pointer and the line are
each scanned with those escapes decoded as well, and a refusal that lists
eight faults masks a key in the pointer of any of them.

When gitleaks cannot finish that scan, because it is missing, runs past
its deadline or has no scratch folder, nothing proves what a text holds.
A put refusal raised before any write is then refused with
`board::put::unscanned` in its place, giving the scan's reason. A dropped
or kept field's pointer, which a put reports without refusing, shows as
`*`, and the put's own scan refuses next if gitleaks still cannot run.

The command line does the same for everything a failed run prints, on
stdout and stderr, whichever command refused, so a value clap quotes from
`--expect` or `--wait`, a path refused for an empty or `..` segment, a
missing path, `mount add`'s refusal of a directory that is no repository
and a plugin's refusal of its input show `*` too. A JSON document is read
string by string, keys included, each string once, and printed again in
its layout. When
gitleaks cannot finish that scan, a run refused with
`board::put::unscanned` prints that refusal again with the second scan's
reason, and any other failed run prints `board::run::unshown` instead.
The run keeps its exit code.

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
  `gitleaks:allow` is scanned like any other. Nothing lets a credential
  into a record.
- A gitleaks older than 8.27.0, a report without the check token, another
  exit code, a run past its deadline, an unreadable report or a scratch
  directory Board cannot make in its cache folder refuses with
  `board::put::unscanned`; the last names the folder. `gitleaks version` runs until it passes once in
  a run of Board.
- A scan's deadline is 30 s, or 4 s for each MiB gitleaks reads when that
  is longer (`board_ops::gitleaks::PER_MIB`), so a large attachment is
  never refused only for its size. gitleaks 8.30.1 read 20 MB of dense
  random text in 12 s on an idle Apple silicon Mac, so the allowance
  leaves a loaded machine about six times that. A scan past its deadline
  says how long it had and how many bytes it read, and running it again
  helps only once the machine is less busy. Past the deadline Board stops
  gitleaks's process group and writes nothing.
- A scratch directory a killed scan left is removed by a later scan once
  it is ten minutes old. A newer one may be another put's scan.

Autosync's push scan runs `gitleaks git` over what the pushed commits
change in files, which reads no commit message and no file name, so a
second `gitleaks stdin` reads each pushed commit's message and the paths
it touches before the push. `git log --name-only` lists the commits and
their paths, with `-c i18n.logOutputEncoding=UTF-8`, so a repository's
own setting cannot print them in UTF-16. Each message is read from the
commit object's own bytes with `git cat-file --batch`: the bytes after its
headers, with each invalid UTF-8 byte replaced and each NUL read as a
newline. `git log` would print a message re-encoded from the commit's own
`encoding` header, which prints a message stored as `IBM037` empty, and it
cuts a message at a NUL, which a commit object written directly can hold,
so neither is what the scan reads. That input also starts with the `board`
line, goes in the same windows with its blank lines sent as backtick
lines, and ends with a check token, and a report without the token stops
the push, so a message whose bytes make gitleaks skip the input cannot
carry a token to the remote. A finding there
names its commit, `commit message` or `file name` and its line, holds
neither text, and has no fingerprint, so no line in the fingerprints file
lets it through. Both scans pass `--ignore-gitleaks-allow`, so a
`gitleaks:allow` comment in a file or a message hides nothing. Both of its
gitleaks processes run through the plugin's trusted `gitleaks` program,
which starts them in an empty directory, because `gitleaks stdin` reads
`.gitleaks.toml` and `.gitleaksignore` from its working directory, and a
file there could otherwise let a secret in a message or a path through.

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
