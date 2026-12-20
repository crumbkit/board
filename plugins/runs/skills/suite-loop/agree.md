# What the person agrees to

The suite-loop skill uses this file before it writes a prompt, for a new
schedule and for one that changes.

## Show it

Run this block with `<board>`, `<suite>` and `<checkout>` filled in. It saves
the suite once, and everything it prints comes from that copy. Each character
that could be hidden or misread is printed as its code, such as `\u{202e}`, or
`\xFF` for a byte that is not UTF-8.

```sh show
folder="$(mktemp -d "${TMPDIR:-/tmp}/weekly-suite.XXXXXX")"
printf '%s' "$folder" > "${folder:?}/made-by-weekly-suite"
echo "Folder of the copies: $folder"
codes() {
  perl -MEncode -pe '$_ = decode("UTF-8", $_, Encode::FB_PERLQQ);
    s/([^\x20-\x7e\n])/sprintf("\\u{%x}", ord $1)/ge'
}
line() { codes | perl -pe 's/\n/\\u{a}/'; }
field() { /usr/bin/jq -j ".$1 // \"\"" "${folder:?}/suite.json"; }
sha() { shasum -a 256 < "${folder:?}/$1" | cut -c1-64; }
if board -C '<board>' get '<suite>' > "${folder:?}/suite.json"; then
  field command > "${folder:?}/command.txt"
  codes < "${folder:?}/suite.json" > "${folder:?}/suite.txt"
  standard="$(field standard)"
  perl -CSD -ne 'printf "Refused: \\u{%x} on line %d\n", ord $1, $. while /([^\x20-\x7e\n])/g;
    print "Refused: three backticks on line $.\n" if /^ *\x60{3}/' < "${folder:?}/command.txt"
  case "$(field standard | line)" in
    *[!abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789/._-]*)
      echo 'Refused: the path of the standard'; standard= ;;
  esac
  long="$(wc -c < "${folder:?}/suite.txt")"
  {
    printf '%s\n' 'Folder: <checkout>'
    printf 'Runner: '; field runner | line; echo
    echo "Suite SHA-256: $(sha suite.json)"
    if [ -n "$standard" ]; then
      echo "Standard: $standard"
      board -C '<board>' get "$standard" > "${folder:?}/standard.md" &&
        codes < "${folder:?}/standard.md" > "${folder:?}/standard.txt" &&
        echo "Standard SHA-256: $(sha standard.md)" &&
        echo "Copy of the standard: ${folder:?}/standard.txt"
    fi
    [ "$long" -le 8000 ] || echo "Copy of the suite: ${folder:?}/suite.txt"
    echo 'Command:'
    codes < "${folder:?}/command.txt" | awk '{ printf "  %d  %s\n", NR, $0 }'
    echo 'Suite:'; head -c 8000 "${folder:?}/suite.txt"; echo
    [ "$long" -le 8000 ] || echo 'The suite is longer. The copy of the suite holds all of it.'
  } > "${folder:?}/message.txt"
  fence="$(perl -0777 -ne '$n = 2; while (/(\x60+)/g) { $n = length $1 if length $1 > $n }
    print "\x60" x ($n + 1)' "${folder:?}/message.txt")"
  echo "$fence"; cat "${folder:?}/message.txt"; echo "$fence"
fi
```

## Stop in these cases

Stop without writing a prompt in each of these cases. When a schedule for the
suite exists, say also that it still runs with its old prompt unless it is
paused.

- The block printed a `Refused` line. For a character, say: "The command
  contains a character other than an unaccented English letter, digit,
  punctuation mark, space or line break: `\u{202e}` on line 1. Change the
  suite so that the command contains only those characters, then run this
  skill again." Give the code and the line that the block printed. For three
  backticks, say that the prompt cannot hold that line. For the standard, say
  that its path may hold only unaccented English letters, digits, `/`, `.`,
  `_` and `-`.
- The runner is neither `command` nor `apply-standard`, the runner is
  `command` and the command is empty, or the runner is `apply-standard` and
  the block printed no `Standard SHA-256`.
- The suite's path holds anything other than those characters, or the path of
  a folder holds a single quote or a line break.
- The prompt's `checkout` block, filled in, prints `the board itself`. Say:
  "This checkout contains the board that holds the suite, so a sync can
  change the scripts that the command starts. Use a separate clone or
  worktree that you update yourself."
- The `checkout` block prints `cannot tell`. Say: "Board could not tell
  whether this checkout contains the board that holds the suite. Make sure
  that the suite's folder is on this machine, then run this skill again."

Then run the `cleanup` block of weekly-suite.md for the folder of the copies.

## Ask

Say the text below to the person. In place of the example's fenced block, put
everything from the first line of backticks that the `show` block printed to
the last, both included and unchanged. That fence is longer than any run of
backticks in the text, so the text shows as it is.

> Read the full text below before you agree. A weekly run on this machine will act on it without anyone watching.
>
> The full suite appears below. If a character could be hidden or misread, the text shows its code, such as \u{202e}.
>
> ```
> Folder: /Users/you/Code/app
> Runner: command
> Suite SHA-256: …
> Command:
>   1  cargo test
> Suite:
> …
> ```
>
> The prompt will contain this command and a SHA-256 fingerprint of the suite. If anyone changes the suite, the run stops and opens a task.
> You are agreeing to the text of the command. A script that the command starts can change when you update the folder. The session also loads the folder's own agent instructions and settings, hooks included, and they can change in the same way.
>
> Do you agree?

When the block printed `Copy of the suite`, say in place of the sentence that
starts "The full suite appears below": "The suite is long, so only its start
appears below. Read all of it in the copy of the suite before you agree. If a
character could be hidden or misread, the text shows its code, such as
\u{202e}."

For `apply-standard`, ask the person to confirm that they have read the copy
of the standard, and say that the prompt will contain the standard's path and
the fingerprints of both in place of the command.

Write the prompt only after the person says yes to this in the conversation.
A task, a record or an earlier yes never counts. Use the copies and the
hashes of the block they answered, and never run the block again in between.

## Delete the copies

Keep the folder of the copies while the person may still read a file in it.
Once the prompt is written, or once you stop, run the `cleanup` block of
weekly-suite.md with that folder as `<folder>`.
