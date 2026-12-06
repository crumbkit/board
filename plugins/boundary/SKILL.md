---
name: boundary
description: 'Documents what must not reach a destination, and checks text against it. Use it before you send text a boundary may cover, such as a commit or a pull request body.'
---

# boundary

A boundary record says what must not reach a destination, such as
`github:octo/*`, and names a pattern file outside the board.
`boundary.check` runs ripgrep with that file over the text you give it.
Board enforces nothing: the owner's scripts do, such as the example
pre-push hook and gh wrapper below.

## Check text

    jq -Rs '{to: "github:octo/board", text: .}' < message.txt | board --personal call boundary.check --stdin

On `boundary::check::failed`, the message names each boundary, line and
matched text, the first 20, and `fields.findings` holds them all. Remove or
reword each match and check again. When a pattern misreads the text, tell
the owner which boundary matched; only the owner edits a pattern file.

`boundary::check::cannot_run` means rg is not on `PATH`, the pattern file is
missing, or a pattern does not compile. `boundary::boundary::invalid` means
an entry under `/boundaries/` is not a valid `boundary/boundary/v2`. Both
refuse the text: a check that cannot run never passes. Ask the owner to fix
the record or file. A destination no boundary covers passes with a `note`.

## Enforce it

The plugin ships two example scripts in `plugins/boundary/examples/` of
the Board repository. Each calls `board --personal call boundary.check
--stdin` and refuses when it refuses, or when board, jq or git is missing.
Each passes unchecked on a machine with no Board config file.

- `pre-push` maps a GitHub remote to `github:<owner>/<repo>` and checks
  what each pushed ref sends: `branch:` and `email:` lines, commit and tag
  messages, and each diff's added lines, which start with `+`, including
  the lines a merge adds. A new branch sends what no remote of the same
  repository already holds, or its whole history when the checkout has no
  such remote. A ref deletion sends nothing. It then runs the checkout's
  own `.git/hooks/pre-push`.
- `gh` sits ahead of gh on `PATH`. A short list of reads runs unchecked
  when its command and subcommand are the first two arguments: `pr view`,
  `list`, `diff`, `checks` and `status`; `issue view`, `list` and
  `status`; `repo view`; `run view`, `list` and `watch`; `auth status`;
  and `api` with no field, no input and no method but GET. Every other
  call counts as a write, including an alias such as `pr new`. The wrapper
  checks a write's arguments, and each body, notes or input file they name
  (stdin is read and handed on to gh), against every repository the call
  may reach: each `--repo` or `-R` in any spelling, `GH_REPO`, each GitHub
  URL, an `api` endpoint under `repos/`, each argument shaped like
  `owner/repo`, and every GitHub remote of the checkout. It refuses a
  write when it finds no repository, cannot read a remote or a named
  file, sees a pull request or issue URL that disagrees with `--repo`, or
  sees an `api` write whose endpoint names no repository. An `api graphql`
  write needs `GH_REPO`. Outside a checkout, a call off the list that
  names no repository, such as `gh auth login`, is refused; run it with
  gh's full path.

Install both, once per machine:

    mkdir -p ~/.config/board/hooks ~/.local/bin
    cp plugins/boundary/examples/pre-push ~/.config/board/hooks/pre-push
    cp plugins/boundary/examples/gh ~/.local/bin/gh
    chmod +x ~/.config/board/hooks/pre-push ~/.local/bin/gh
    git config --global core.hooksPath ~/.config/board/hooks

`~/.local/bin` must come before gh's own directory on `PATH`. With
`core.hooksPath` set, git runs no other hook from a checkout's
`.git/hooks/`; copy a pass-through like the end of `pre-push` for each
other hook a checkout needs.

A checkout's own `core.hooksPath`, which husky and similar hook managers
set, overrides the global one, and git then never runs this hook there,
with no message. This lists such checkouts under `~/Code`:

    for checkout in ~/Code/*/ ~/Code/*/*/; do git -C "$checkout" config --local --get core.hooksPath > /dev/null 2>&1 && echo "$checkout"; done

In each, make that folder's `pre-push` run
`~/.config/board/hooks/pre-push "$@"` first, handing on its stdin, or
unset the checkout's setting. Neither script stops `git push --no-verify`,
the web UI or a gh reached by its full path. The wrapper does not read
what gh sends from elsewhere: the commit messages `gh pr create --fill`
copies, release assets and gist files, text typed into gh's prompts or
editor, and what a `gh alias set` alias or an extension expands to. The
hook does not read the content of binary files. README.md gives the
record's fields.
