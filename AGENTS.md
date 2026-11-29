# Board

Board is a fast, validated view of a git tree. It indexes every file in a
board, validates JSON records against schemas stored in the tree, resolves
typed references through links and mounts, and gives agents an easy way to
read and write records. Plugins add higher-level constructs; a new plugin
is a Rust crate built into Board, never a Python program. DOCS.md is the
map; PLAN.md says what is being built now.

## Gates

Run `bin/lint` and `bin/test` before every push. With no argument they also
run the ui part, which needs Docker. CI runs the same scripts on
Linux, split across parallel jobs, and runs the tests that spawn git against
git 2.39 on every pull request. A slow lane runs the scripts on macOS weekly,
without the ui part, which CI runs on Linux. The slow lane also runs fuzzing,
timing and mutants nightly. A scheduled slow-lane job that fails opens or
comments on its own issue labelled `red-lane`, and the next scheduled run in
which it passes closes that issue. A release runs CI only.
STANDARDS.md lists what they enforce and the rules they cannot.
The check suite is `/suites/board-gates`, which runs these gates on the commit
under test.

## Rules tooling cannot enforce

1. **Stay small.** Add code, a guard, a crate or a concept only for a need that
   exists now. A new core concept needs two plugins that use it. Every pull
   request states its net change in production lines.
2. **The tree is the truth.** No cache, index or database may be needed for a
   correct answer; every query answers the same from a cold rebuild. Key
   derived data by blob or tree hash, never by commit or time.
3. **One resolver.** Only `board-tree` reads git objects or the working tree,
   and only it knows that links and mounts exist. Everything else takes
   resolved Locations.
4. **Validate in, report out.** `put` refuses an invalid record. `check` and the
   index never refuse a file; they mark it degraded with a stable code.
5. **Mounting brings data and schemas, never code.**
6. **Copy, don't invent.** Use the semantics of git, POSIX symlinks, JSON
   Schema and SQL. There is no query language beyond SQL.
7. **Pair refusals.** A test that something is refused has an otherwise
   identical twin that is admitted, and asserts the exact code.
8. **Docs say what exists.** docs/ describes the design and says what is built.
   PLAN.md and its leaves in plan/ hold what comes next; when a milestone
   lands, its settled design moves into docs/ and its plan text is deleted.
9. **The CLI serves agents and people equally.** Output is bounded by default
   and says what it left out. Help lets a reader start from one line per
   command and drill down to examples. Every error carries its code, says what
   was wrong with which value, and suggests the next thing to try.
   STANDARDS.md 23 to 26 make this concrete.

## Owner preferences

The owner decides scope, budgets, repositories and merges. The owner wants lean, reluctant growth. Push back on scope, including the
owner's own. The owner writes Ruby, Rust and sometimes Elixir, and prefers
error codes named after the domain. When you report a test, explain what it
proves and what it does not.

All code, identifiers and docs are named board: the repository
(crumbkit/board), the crates, error codes, record types, plugin ids, config,
the `board` binary and its help.

## Writing

Use short sentences and plain words. Say each thing once. `lint.toml` sets word
budgets for this file with everything it imports, for DOCS.md, for docs/,
for PLAN.md, for each skill and for each mod's context block; `bin/lint` and
the mod tests fail when one is exceeded. Raise a budget only in a change that
says why.
