# What a credential refusal shows

This file holds detail for docs/architecture/writes/credentials/scan.md,
Threat model: what a put refusal, a schema fault, a placeholder and the
help of a plugin command show in place of a credential.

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
line's fix is kept, and `fields.faults` never holds what the line cut.
A fix that ends with a property's description, for a missing property
or a value of the wrong type, is also read as `at <pointer>: <fix>`
without the description, after the line and before the pointer. When the
scan changes the line but not that one, the fault prints the fix without
its description, such as `add "title"`, in place of `*`, so it names the
property and the type as 0.2.0 did. The fault then drops the fix without
its description, so a later scan reads the line it printed and the
pointer, and finds nothing more. An
escape written later, such as `\0` for a NUL in a property name after a
backslash, cannot join a credential to the character before it, because
the credential is already cut. A put, whether it refuses or warns, `put --batch` (every refused line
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
Each of these texts, and each property name of the smallest input, is
also read as a copy with every ASCII punctuation mark other than `_`,
`-`, `+`, `/` and `=` written as a blank, because a rule that needs a
blank, a quote or a line end after a key, such as Stripe's, reports
none in `such as sk_live_….` as written (`board_validate::faults`,
`spaced`). The copies go in the same gitleaks run. When only the copy
of a text shows a key, the fault prints without its description or as
`*`, the pointer and the property name print as `*`, and the placeholder
prints as `<*>`, so a later scan of the refusal finds nothing more and
the other faults print whole. `board check` runs no scan, so the reason
the index keeps for a degraded record names a property without its
description (`RecordError::reason`).
This first scan runs one round, because the refusal's own scan reads the
same texts again and checks what was cut. A placeholder part that the
first scan masked reads the same the second time, so the second scan
does not count it as a fault it cut, and the refusal lists every fault
at its pointer. A put's refusal is marked as
scanned once it has passed both, so a later step of the same put shows it
as it is: `put --strict` of a record that fails its schema under a name
that holds a key runs gitleaks 4 times, as it did before refusals listed
every fault.
A put that warns reads the faults with `Board::shown_faults`, whose second
round checks a cut, and then scans the warning made from them: its message,
the entry its task gets, its pointer and each of `faults`. No later scan
reads what a run that succeeds prints. It runs gitleaks 3 times with the
scan of the write, or 4 when a fault holds a key, and a batch runs it twice
for each warned line, or 3 times, and once for its writes. A batch line
with `"strict": true` is refused with its warning's texts, read in this
way. When a scan of a warning cannot finish, each of its texts shows as `*`.
A line of `put --batch` is not scanned on its own when it is refused;
the batch reads every refused line's faults with one process and then
its own refusal, so `put --strict --batch` of a refused line runs gitleaks 4 times, or 5 when a
key is in a property name, as before. A plugin's refused input or
output is read in one process as its faults and as the refusal it prints
(`Board::shown_refused`). When that process finds nothing, the refusal
is marked as read with a hash of its texts, and the run's output scan
skips it when the run printed that refusal and nothing else, so `plugin
run` of a refused output runs gitleaks once, or twice when a key is in a
property name, as before. When it finds something, each fault whose line
it changed prints its fix as `*`, or without the description when only the
description holds the credential, and the run's output is scanned as any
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
`<flag>` and prints no stdin example. After the scan, each value of the
example line escapes its control and format characters with
`board_model::controls_escaped`, and the stdin example writes each of
them as a JSON `\u` escape, so neither prints one raw and the stdin
example stays JSON. A flag's description, which comes from the schema,
is printed as the schema holds it, as on main.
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
lines, and ends with a check token drawn from the same letters and digits,
and a report without the token stops the push, so a message whose bytes
make gitleaks skip the input cannot carry a token to the remote. A finding
there names its commit, `commit message` or `file name` and its line, holds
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
