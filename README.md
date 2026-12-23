# Board

A fast, validated view of a git tree. Start with `DOCS.md`.

## Getting started

The Board dmg is today's install route.
[docs/guide/getting-started.md](docs/guide/getting-started.md) takes you from
the dmg to a project and a task in your own board.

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
names the same commit. Every plugin Board ships is built into the binary.
Board runs git, and needs git 2.39 or later on `PATH`.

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
