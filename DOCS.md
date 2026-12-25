# Docs

- `AGENTS.md`: what Board is and the rules tooling cannot enforce, one sentence each. Every agent loads it.
- `STANDARDS.md`: code standards, the detail behind the rules in `AGENTS.md`, and the gates that enforce them. CI runs `bin/lint` and `bin/test` on Linux for each pull request, split across parallel jobs, and runs the tests that spawn git against git 2.39. The slow lane runs the scripts on macOS weekly, and the tests marked `#[ignore]`, fuzzing, timing and mutants nightly. A scheduled slow-lane job that fails opens or comments on its own `red-lane` issue, and the next scheduled run in which it passes closes that issue. A release runs CI only.
- `docs/guide/getting-started.md`: from `brew install` to a decision Board checks against your code, then projects, tasks, questions and evals.
- `docs/guide/check-in-ci.md`: a GitHub Actions workflow that runs `board check /decisions` on each pull request, so one that deletes a file a decision names fails.
- `docs/guide/exchange.md`: the request and reply files one board's agents leave in another board, and the boundary checks on both sides.
- `docs/architecture.md`: boards, records, paths, links and mounts, the index, writes, codes, testing and performance.
- `docs/plugins.md`: the plugin contract and how plugins are written.
- `crates/board-cli/docs/commands.md`: every command with its arguments, examples and effects, generated from the help.
