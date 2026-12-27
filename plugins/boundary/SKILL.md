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
missing, or a pattern does not compile. It also means the rg on `PATH` is
a version manager's shim with no ripgrep version set for the empty
directory Board runs rg in; then set a version for every directory (for
mise, a global ripgrep version) or put ripgrep's own folder ahead of the
shim on `PATH`. `boundary::boundary::invalid` means
an entry under `/boundaries/` is not a valid `boundary/boundary/v2`. Both
refuse the text: a check that cannot run never passes. Ask the owner to fix
the record or file. A destination no boundary covers passes with a `note`.

## Enforce it

The plugin ships two example scripts, a pre-push hook with its helper
`pre-push-check` and a gh wrapper, each with `boundary-json` beside it to
write the check's JSON, in `plugins/boundary/examples/` of
the Board repository. They guard against an agent or a person sending
text to the wrong repository by mistake, through ordinary gh and git
settings; they are no defence against someone who sets out to get around
them. Where they cannot tell which repository a push or a write goes to,
they refuse it. Each calls `board --personal call boundary.check --stdin`
and refuses when it refuses, or when board, jq, git, perl or
`boundary-json` is missing. Each
passes unchecked on a machine with no Board config file.

Both read a GitHub URL in every spelling gh reads: any case, `www.` or
another name under github.com, port 443 or 22, a user name, and the
https, http, ssh, git+ssh and `git@host:path` forms. They resolve an ssh
host alias with `ssh -G`, as gh does, and refuse a URL whose host ssh
cannot resolve or whose path is not `owner/repo`.

- `pre-push` maps the URL that git pushes to onto
  `github:<owner>/<repo>` and checks what each pushed ref sends. A
  pattern file depends on the shapes of the lines it prints:
  - `branch: <ref>` for each pushed ref.
  - Each tag, for every tag in a chain of tags that point at tags, up to
    10; it refuses a longer chain. Its `tagger ` line is printed as git
    stores it: the tagger's name, then the address between `<` and `> `,
    then the time. Its other header lines are printed after `header: `
    and each line of its message after `message: `.
  - Each commit read twice: once converted to UTF-8 from the encoding the
    commit names, whatever `i18n.logOutputEncoding` says, and once as
    stored, whatever encoding the commit names. Each read prints
    `email: <address>` and `name: <name>` lines for the author and the
    committer, and each line of the message after `message: `. The second
    also prints each mergetag's tagger, which a merge of a signed tag
    copies from the tag, as an unindented `tagger ` line, and every other
    header line after `header: `, except the BEGIN and END markers and
    the lines made only of base64 and `=` inside the signature block of
    a `gpgsig` header or of a mergetag's tag.
  - Each diff's added lines, which start with `+`, including the lines a
    merge adds, a root commit's lines and files git's attributes call
    binary, and its `diff --git` and `diff --cc` lines. In a binary file,
    whose added lines hold over 16 control bytes, over 1 in 32 of their
    bytes, and over 1 in 8 bytes not valid UTF-8, lines with a control
    byte, most of its text, are left out.

  A person's name and address appear only on `email: `, `name: ` and
  `tagger ` lines that start at the first column, and no message line can
  take one of those shapes. A pattern that skips those lines should skip
  them only at the first column. The hook runs git with the settings that
  change these shapes, such as colour, decoration, mailmap, notes and diff
  prefixes, forced to the values it reads, whatever the repository config
  or `git -c` say. It unsets each environment variable that changes what
  grep, awk, sed, sort, jq or git print, such as `GREP_OPTIONS`, and runs
  every tool in the C locale, so its text tools read bytes. It turns each
  NUL byte of a tag or a diff into `?`, and refuses a commit that holds
  one, which git log does not read past. When the stored read holds a
  line of another shape, or a commit holds a second `commit` header,
  which git never writes and which could hide a mergetag's tagger, it
  refuses the push. A header line with no value is read like any other
  header. Each line goes to the check once, where it first appears, so a
  match is named once. Board reads at most 16 MiB from stdin, so the
  lines go in parts of at most 15 MiB, whole lines only; a line too long
  for a part refuses the push.

  A refused push quotes no matched text, since a pushed file can hold
  text the pusher never read. For each of the first 20 matches the hook
  prints the boundary, where the match is, and the numbers of the lines
  of the boundary's pattern file that match there, or `pattern line not
  found`, and then how many matches it left out. A match in a file's
  added line names the file and the line in the commit that adds it. A
  match in a branch or tag name, a file's path, a message, a header, or
  an author, committer or tagger line names only that kind and its
  commit or tag. When the path of a file with a match also matches, the
  hook names the line and the commit and leaves the path out. When the
  check cannot run, the hook prints the rg command that shows rg's
  error, which can quote a pattern. For any other failure it prints the
  check's code and a command that runs the check by hand without
  printing a match.

  A new branch sends its history less what the target's branches and
  tags hold. An existing branch sends what the
  target's branch lacks, less what the target's branches and tags hold.
  When the target's branch points at a commit the checkout does not have,
  as when another machine pushed since the last fetch, the hook refuses
  the push before it reads anything and says to fetch first.
  The hook reads those with `git ls-remote`, once per push, only when the
  tracking refs of the remotes of the same repository would leave commits
  out; otherwise it checks the whole range. A remote counts only when its
  fetch URL and every push URL name the target. `git ls-remote` is the
  hook's one network call and the one command that runs with the
  environment git gave the hook, so it uses the pusher's own credential
  helper and ssh command; it never prompts, and when it fails the hook
  refuses the push and shows what git said. When `url.<base>.insteadOf`
  rewrites the target's URL, the hook says so and checks the whole range.
  Both messages, and the refusal of a URL whose repository the hook
  cannot tell, name the URL as git prints it, without the user part of
  a `scheme://user@host` URL, which can hold a credential.
  In a partial clone the hook reads only the objects the checkout holds,
  with git 2.45 or later, and a read of a missing object refuses the
  push. An older git may fetch the object, but never prompts for it:
  git's own prompts are off, and ssh runs the pusher's ssh command with
  `-o BatchMode=yes`. Other refs, such as GitHub's `refs/pull/*`, do not
  count, because a push does not see them. A ref deletion sends nothing.
  It then runs the checkout's own `.git/hooks/pre-push`.
  The hook gives board the first rg on `PATH` that answers `rg --version`
  in an empty directory, because board runs rg in a new empty directory.
  A version manager's shim answers there only when a ripgrep version is
  set for every directory (for mise, a global ripgrep version). When no
  rg answers, the hook refuses the push and says to set one or to put
  ripgrep's own folder ahead of the shim on `PATH`.
- `gh` sits ahead of gh on `PATH`. A short list of reads runs unchecked
  when its command and subcommand are the first two arguments: `pr view`,
  `list`, `diff`, `checks` and `status`; `issue view`, `list` and
  `status`; `repo view`; `run view`, `list` and `watch`; `auth status`;
  and `api` with no field, no input and no method but GET. A first
  argument that is not one of gh's own commands, such as an alias or an
  extension, is refused. Every other call counts as a write, including an
  alias such as `pr new`. The wrapper checks a write's arguments, and each
  body, notes, input, release asset or gist file they name (stdin is read
  and handed on to gh), against every repository the call may reach: each
  `--repo` or `-R` in any spelling, `GH_REPO`, each GitHub URL, an `api`
  endpoint under `repos/`, each argument shaped like `owner/repo`, the
  fetch and push URLs of every remote of the checkout, and the repository
  gh itself says the checkout's calls go to (`gh repo view`), which covers
  `gh repo set-default`. A `content` field sent to the contents or git
  blobs API is decoded from base64 before it is checked. It refuses a
  write when it finds no repository, gh cannot say where a call that names
  none goes, it cannot read a remote, a named file or base64 content, a
  pull request or issue URL disagrees with `--repo`, or an `api` write's
  endpoint names no repository. It refuses `pr create --fill` in every
  form and `release create --notes-from-tag`, because gh copies their
  text from commits and tags, and a gist file pattern, which gh expands
  itself. An `api graphql` write needs `GH_REPO`. Outside a checkout, a
  call off the list that names no repository, such as `gh auth login`, is
  refused; run it with gh's full path.

Install them, once per machine, with the wrapper in a directory of its
own:

    mkdir -p ~/.config/board/hooks ~/.config/board/bin
    cp plugins/boundary/examples/pre-push-check ~/.config/board/hooks/pre-push-check
    cp plugins/boundary/examples/boundary-json ~/.config/board/hooks/boundary-json
    cp plugins/boundary/examples/boundary-json ~/.config/board/bin/boundary-json
    cp plugins/boundary/examples/pre-push ~/.config/board/hooks/pre-push
    cp plugins/boundary/examples/gh ~/.config/board/bin/gh
    chmod +x ~/.config/board/hooks/pre-push ~/.config/board/bin/gh ~/.config/board/bin/boundary-json
    git config --global core.hooksPath ~/.config/board/hooks

Board runs the first gh on the `PATH` it was started with, so
`~/.config/board/bin` must come first there. When another gh comes first,
Board's posts go out unchecked, with no message. Make this the last line
of every startup file your shell reads, such as `~/.zprofile` and
`~/.zshrc`, or `~/.bashrc` and bash's login file. It works in bash, zsh
and fish:

    export PATH="$HOME/.config/board/bin:$PATH"

A version manager such as mise can still put its own gh first, because it
changes `PATH` again at a prompt or a `cd`. With mise, also put these keys
in its global config, `~/.config/mise/config.toml`, with the directory
first in `_.path`, and run `mise install gh`:

    [env]
    _.path = ["~/.config/board/bin"]

    [tools]
    gh = "latest"  # or the version you already set

Then check it in a new shell. Run this, `cd` into a project, one with its
own mise config if you have one, and run it again:

    type -a gh; gh --version

Both times the first line must name `~/.config/board/bin/gh`, and gh must
print its version. Have an agent do the same in a new session. With mise,
do the same in the shell this starts, which has the wrapper's directory on
`PATH` but none of mise's variables, as an app's terminal can:

    env -i HOME="$HOME" TERM="$TERM" PATH="$HOME/.config/board/bin:$__MISE_ORIG_PATH" "$SHELL" -i

A shell, app or agent session started before the install keeps its old
`PATH` until you restart it. A job that sets its own `PATH` needs the
directory first there too.

With `core.hooksPath` set, git runs no other hook from a checkout's
`.git/hooks/`; copy a pass-through like the end of `pre-push` for each
other hook a checkout needs.

A checkout's own `core.hooksPath`, which husky and similar hook managers
set, overrides the global one, and git then never runs this hook there,
with no message. This lists such checkouts under `~/Code`:

    for checkout in ~/Code/*/ ~/Code/*/*/; do git -C "$checkout" config --local --get core.hooksPath > /dev/null 2>&1 && echo "$checkout"; done

In each, make that folder's `pre-push` run
`~/.config/board/hooks/pre-push "$@"` first, handing on its stdin, or
unset the checkout's setting. README.md gives the record's fields.

## Known limits

The scripts do not catch these:

- `git push --no-verify`, the web UI, and a gh reached by its full path.
- Text typed into gh's prompts or editor. An agent has no terminal.
- `gh secret set` and `gh variable set` reading a value from stdin or a
  file (`-f`, `--env-file`), and `gh workflow run --json` reading inputs
  from stdin.
- A pull request from a fork, which brings the fork's commits into the
  base repository after the hook checked them against the fork.
- A remote URL GitHub redirects after a rename or transfer, which the
  hook checks under its old name. The wrapper also checks the new name,
  because gh answers with it.
- An `api graphql` write, which is checked only against `GH_REPO`
  because it names its target by ID, and base64 content inside one.
- A repository on a host other than github.com, such as `GH_HOST`, and an
  ssh alias whose host name is one of GitHub's IP addresses.
- An ssh host alias defined only in a config file that `core.sshCommand`
  or `GIT_SSH_COMMAND` names, such as `ssh -F <file>`. `ssh -G` reads only
  the default config, so both scripts read the alias as a host other than
  GitHub and check nothing for it.
- Content stored with Git LFS. The hook reads the pointer files git
  pushes, never the content git-lfs uploads.
- A file read by a flag the wrapper does not know, such as `--template`.
- Bytes that are not UTF-8, which `boundary-json` replaces with U+FFFD
  before the check, so a pattern that spans them may miss.
- The repository gh picks when it prompts: the wrapper asks gh with
  prompts off.
- A gh in a directory that a project's own mise config adds to `PATH`, and
  sometimes mise's gh in a command that `mise exec` starts. Either can come
  ahead of the wrapper.

The wrapper takes the next other gh on `PATH` as the real gh. When that is
a mise shim and mise has no gh version set, the shim finds the wrapper
again, and mise stops the call with nothing sent. Keep one copy of the
wrapper on `PATH`: two copies run each other without end.

The wrapper's list of gh's own commands is gh 2.103's, so it refuses a
command a later gh adds until the list names it.
