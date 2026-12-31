# boundary

A Board plugin, shipped as a Starlark folder, that documents what must not
reach a destination and checks text against it. Board enforces nothing.
The owner and their agents decide how to enforce a boundary; the plugin
ships two example scripts that do, a pre-push hook with its helper and a
gh wrapper, in `examples/`, which SKILL.md says how to install.

## The boundary record

`boundary/boundary/v2` records live under `/boundaries/` in the board that
calls the check, usually the personal board:

```json
{
  "$type": "boundary/boundary/v2",
  "to": ["github:octo/*"],
  "except": ["github:octo/hq"],
  "says": "No client names or internal hostnames.",
  "patterns": "/Users/me/.config/board/boundaries/octo.txt"
}
```

| Field | Says |
| --- | --- |
| `to` | the destinations it covers, at least one; an entry matches without case, and a trailing `*` matches any rest |
| `except` | destinations under `to` it leaves out, in the same form |
| `says` | what must not reach the destination, for people |
| `patterns` | the absolute path of the pattern file on this machine |

The record holds the path, never the patterns, so the patterns stay outside
git and the board. A pattern file holds one regular expression per line in
ripgrep's syntax, the syntax of Rust's regex crate. A blank line matches
every line of text, so leave none.

## boundary.check

`boundary.check` takes `to`, the destination, and `text`, the text that
would leave, and writes nothing. It reads every record under
`/boundaries/` before any program runs, and refuses with
`boundary::boundary::invalid` when any is not a valid v2, naming each in
`fields.boundaries`. For each boundary whose `to` covers the destination
and whose `except` does not, it runs the declared program

    rg --json --no-config --text --file <patterns> -

with the text on stdin, in an empty directory with no shell.

| Answer | Result |
| --- | --- |
| no boundary covers `to` | passes with `boundaries` empty and a `note` |
| each covering rg exits 1 with its summary of no match | passes, naming the boundaries checked |
| a match | `boundary::check::failed`, naming each boundary, line and matched text, the first 20 in the message and all in `fields.findings` |
| rg is not on `PATH`, the pattern file is missing, a pattern does not compile, or the program answers in any other way | `boundary::check::cannot_run`, naming the boundary in `fields.boundary` and rg's error in `fields.error` |
| the call passes its 30-second ceiling | `run_deadline` |

When rg ran but did not answer as ripgrep does, the `cannot_run` hint
says that Board runs rg in an empty directory, so a version manager's shim
needs a ripgrep version set for every directory (for mise, a global
ripgrep version) or ripgrep's own folder ahead of it on `PATH`. The
example pre-push hook tries each rg on `PATH` with `rg --version` in an
empty directory for the same reason, and gives board the first that
answers.

Every failure refuses, so a check that cannot run never lets text through.
The message quotes the matched text and never the pattern.

To check text you have not read, such as a file, without copying a match
to your terminal, ask for JSON, discard stderr and print only the code and
each match's boundary and line:

    env -u PERL5OPT -u PERL5LIB -u PERLLIB -u PERL_UNICODE -u PERLIO perl ~/.config/board/hooks/boundary-json github:octo/board < file.txt | board --personal --json call boundary.check --stdin 2> /dev/null | jq -c '{code, found: [.fields.findings[]? | {boundary, line}], checked: .data.output.boundaries}'

`boundary-json`, from `examples/`, reads the file as bytes and writes the
JSON; a missing or empty file gives a `code`, or in fish a shell error,
and never a pass. `code` null with a non-empty `checked` list means the
text passed. `code` null with an empty `checked` list means no boundary
covers the destination, so nothing was checked. The example pre-push hook
refuses the same way: it names the place and the pattern-file lines of
each match and quotes none of them.

## Developing

The folder holds `plugin.json`, the record schema under `types/`,
`main.star`, `SKILL.md` and `examples/`. board-plugins' build script embeds
it when the `boundary` feature is on (docs/plugins/starlark.md). The tests
are in `crates/board-cli/tests/built_in_boundary/boundary.rs`, and
`boundary/examples.rs` beside it runs both scripts with the real `board`,
rg and jq. They need rg, jq and perl on `PATH`.
