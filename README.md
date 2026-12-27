# Board

Board keeps the decisions your coding agents work from in git, links each one to the code and docs it is about, and tells you when a link breaks.

A board is a git repository of small typed records, such as decisions,
tasks and questions. Board mounts your other repositories into it, so a
record can name a file in them, and `board check` tells you when the file
it names has gone.

## Install

On macOS and Linux, install Board with Homebrew, then write the skills Board
ships for Claude Code:

```sh
brew install crumbkit/tap/board
board skills install
```

For an agent that reads `~/.agents/skills`, run
`board skills install --dir ~/.agents/skills` too. Board needs git 2.39 or
later. Without Homebrew, install a release archive as "Installing a release"
below says.

## Try it

Board commits every write, so git needs your name and email. Each of these
prints a value; set one that prints nothing with
`git config --global user.name 'Your Name'` or
`git config --global user.email you@example.com`.

```sh
git config --global user.name
git config --global user.email
```

Make a board in `~/board`, and a small repository for it to mount:

```sh
mkdir -p ~/board && cd ~/board && git init -b main
board init --personal
mkdir -p ~/board-example && cd ~/board-example && git init -b main
printf '# Retries\n\nA failed upload is tried three times.\n' > retries.md
git add retries.md && git commit -m 'Describe retries'
```

`board init --personal` refuses when `~/.config/board/config.json` already
names another personal board. In that case run `board init` instead; the
commands below run from `~/board` either way.

Mount the repository, record a decision about its file, and ask Board what
refers to the file:

```sh
cd ~/board
board mount add /repos/example ~/board-example
board plans decide --refs /repos/example/retries.md --decision 'A failed upload is tried three times, then reported.' --why 'Most failures clear within three tries.' --person "$(git config user.email)"
board refs /repos/example/retries.md
```

`plans decide` prints the path of the decision it wrote,
`/decisions/<id>.md`. `board refs` prints one row, `to /decisions/<id>.md /refs/0`:
the decision refers to the file in its first `refs` entry.

Delete the file, move the mount to the new commit, and check the board:

```sh
cd ~/board-example && git rm retries.md && git commit -m 'Remove the retries page'
cd ~/board
board mount update /repos/example
```

```sh exit=1
cd ~/board
board check
```

`board check` exits 1 on purpose here, and names the decision:
`degraded board::ref::dangling /decisions/<id>.md holds a reference at "/refs/0": nothing is at /repos/example/retries.md`.
A mount reads its repository at one commit, so `board mount update` is what
lets the board see the deletion.

[docs/guide/getting-started.md](docs/guide/getting-started.md) explains each
step, adds `board search`, and then introduces the other plugins. `DOCS.md`
maps the rest of the documentation.

To run the same check on every pull request of a repository that keeps its
decisions in its own tree, copy the GitHub Actions workflow in
[docs/guide/check-in-ci.md](docs/guide/check-in-ci.md).

## Installing a release

A release is a tag `v<version>`. It attaches `board-<version>-<target>.tar.gz`
for aarch64-apple-darwin, aarch64-unknown-linux-gnu and x86_64-unknown-linux-gnu,
each holding the `board` binary, and `SHA256SUMS`. Check the sum, extract
`board` onto `PATH`, and confirm `board --version` prints the version and,
after a `+`, the commit it was built from. A build outside the checkout, such
as in a copy with its own git repository or from a source tarball, sets
`BOARD_BUILD_COMMIT` at build time to the commit the source was taken from,
and the version names it. Setting it asserts that the source is that commit:
the local git still decides whether `.dirty.` follows, and with no local git
the build reads as clean and shares index decisions with every build that
names the same commit. A development or test build, which does not use
Cargo's release profile, asks git nothing and names no commit unless
`BOARD_BUILD_COMMIT` gives one, so it keeps no index decisions; to measure
how fast Board reads a board, build with `--release` or set the variable.
Every plugin Board ships is built into the binary.
Board runs git, and needs git 2.39 or later on `PATH`.

On a Mac, use Homebrew: a browser quarantines a downloaded archive, and
macOS then blocks the unsigned `board` inside it.

Then run `board skills install`, which writes the skills built into `board`
into `~/.claude/skills`. For an agent that reads `~/.agents/skills`, run
`board skills install --dir ~/.agents/skills` too. Run them again after each
upgrade, so the skills match the binary.

## Usage log

Each run of `board` appends one line to `usage.jsonl` in Board's folder of
the state directory: `$XDG_STATE_HOME/board/usage.jsonl` when
`XDG_STATE_HOME` is set, and `~/.local/state/board/usage.jsonl` otherwise.
A line holds the command, the names of the flags it was given, the exit
and failure codes, how long the run took, how many bytes it printed, the
program that ran Board, such as a coding agent, Board's version, trace
ids, and keyed hashes of the session and of the whole argument list. It
never holds an argument's value, a path, a record, query text or stdin.
The folder and its files are readable only by your account, and nothing
uploads them. Past 10 MB, the next run keeps the newest 5 MB.

`board self usage`, `board self figures list`, `board self runs list` and
`board self runs export` read the log back.

`BOARD_USAGE_LOG=off` turns the log off, and so does any non-empty value
other than `1`, `on`, `true` or `yes`, in any letter case. Board then
writes no line and creates no folder.

## Reading Board's output from Rust

A program that reads the JSON Board prints with `--json`, or writes Board
records, can use the types in
[crates/board-types](crates/board-types/README.md), which Board prints
through.

## Licence

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in this project by you, as defined in the Apache-2.0 license,
shall be dual licensed as above, without any additional terms or conditions.
