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
  messages, and each diff's added lines, which start with `+`. A ref
  deletion sends nothing. It then runs the checkout's own
  `.git/hooks/pre-push`.
- `gh` sits ahead of gh on `PATH`. It checks the arguments, and the files
  or stdin they name, of `pr`, `issue` and `release` writes and of `api`
  calls that write, then runs the next gh on `PATH` with the same
  arguments. Reads such as `gh pr view` pass through. It checks for the
  repository of each pull request or issue URL among the arguments and
  for `--repo` or `GH_REPO`, refusing when a URL and `--repo` disagree;
  with neither `--repo` nor `GH_REPO`, it checks for every GitHub remote
  of the checkout. An `api graphql` write needs `GH_REPO`.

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
the web UI or a gh reached by its full path. README.md gives the record's
fields.
