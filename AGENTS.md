# Board

Board indexes a git tree fast, validates its records and resolves links
and mounts. Plugins are Rust crates built into Board. DOCS.md is the map.

Run `bin/lint` and `bin/test` before every push.
[STANDARDS.md](STANDARDS.md) lists their checks and explains these rules.

## Rules tooling cannot enforce

1. **Stay small.** Add only what a present need requires.
2. **The tree is the truth.** A cold rebuild gives every answer.
3. **One resolver.** Only `board-tree` reads git and knows links and mounts.
4. **Validate in, report out.** `put` refuses invalid records; `check` marks them degraded.
5. **Mounting brings data and schemas, never code.**
6. **Copy, don't invent.** Follow git, POSIX, JSON Schema and SQL.
7. **Pair refusals.** Each refusal test has an admitted twin and asserts the code.
8. **Docs say what exists.** docs/ says what is built.
9. **The CLI serves agents and people equally.** See STANDARDS.md 23 to 26.

## Owner preferences

The owner decides scope, budgets, repositories and merges. Keep growth
lean and push back on scope, even the owner's. Name error codes after the
domain. Say what a test proves and does not. Name everything board. Write
short, plain sentences, and say each thing once.
