# Standards

Rules 1 to 30 cover the Rust workspace, built-in plugins included. Each
rule says what enforces it. A rule without a gate is still a rule.

## The rules in AGENTS.md

AGENTS.md states nine rules that no gate can check, one sentence each,
because every agent loads that file. This section gives the detail behind
each one, under the same number.

- **AGENTS.md 1, stay small.** A pull request adds code, a guard, a crate
  or a concept only for a need someone has today. A new core concept waits
  until two plugins use it. Each pull request reports how many production
  lines it adds or removes.
- **AGENTS.md 2, the tree is the truth.** A correct answer never depends on
  a cache, an index or a database: a query run after a cold rebuild returns
  what it returned before. Data derived from the tree is keyed by a blob or
  tree hash, and never by a commit or a time.
- **AGENTS.md 3, one resolver.** `board-tree` is the one crate that reads
  git objects or the working tree, and the one that knows links and mounts
  exist. Every other crate works on the Locations it resolves.
- **AGENTS.md 4, validate in, report out.** `put` refuses a record that
  fails its schema. `check` and the index accept every file and mark a
  broken one degraded, with a stable code.
- **AGENTS.md 5, mounting brings data and schemas, never code.** A mounted
  board adds records and their schemas, and nothing in it runs.
- **AGENTS.md 6, copy, don't invent.** Board takes its semantics from git,
  POSIX symlinks, JSON Schema and SQL. SQL is the only query language.
- **AGENTS.md 7, pair refusals.** Each test that something is refused has a
  twin that differs only in what makes it valid, and that twin is admitted.
  The refusal test asserts the exact code (rule 19).
- **AGENTS.md 8, docs say what exists.** docs/ describes the design as
  built and marks what is not built yet.
- **AGENTS.md 9, the CLI serves agents and people equally.** Rules 23 to 26
  set out how output, help and errors meet it.

The owner's preferences in AGENTS.md carry this detail. The owner writes
Ruby, Rust and sometimes Elixir, which is why error codes read as domain
words. "Name everything board" covers the repository (crumbkit/board), its
crates, error codes, record types, plugin ids, configuration, the `board`
binary and its help. Starlark is the only plugin path: every built-in plugin
is a Starlark folder under `plugins/` that the build embeds in Board, never a
separate Rust plugin crate or an external subprocess plugin. The check suite `/suites/board-gates` runs `bin/lint` and
`bin/test` on the commit under test.

## Types

1. **Parse once at the boundary.** Convert input to its canonical type where it enters, and pass that type inward. A `.to_string()` that is parsed again further in is a defect. Use enums, not `bool`, `Option<Option<T>>` or `String`. Keep malformed, absent and unsupported values distinct.
2. **A newtype holds an invariant.** Add one only to hold an invariant, to tell apart values that are easy to confuse, or to own a shared rule. Keep the field private. Implement `FromStr` and `TryFrom<String>`, with `#[serde(try_from = "String", into = "String")]`. Constructors and deserializers enforce the same invariant. Wire-only structs are named `Raw*`.
3. **Board's own documents refuse what they do not understand.** Every `board/*` document (configuration, pointers, manifests) uses `#[serde(deny_unknown_fields)]`, refuses duplicate keys and carries `"$type": "board/<kind>/v<n>"`. A command's report and its failures are crumbkit documents named by `schema` instead (rule 17). User records are different: their own schema decides, `put` refuses an invalid one, and the index marks it degraded instead of refusing it. serde's derived structs refuse duplicate fields, but `serde_json::Value` and maps keep the last one silently, so every untyped JSON read goes through `board-model`'s duplicate-refusing parse.

## Errors

4. **Every refusal carries a stable code.** Each owning module has one `thiserror` enum. Each variant has a code `<app>::<area>::<reason>`, spelled once. The area is a stable domain noun (`mount`, `record`, `put`), never a module path, so moving code never changes a code. Reasons are snake_case. The message is one lower-case sentence that names the value at fault. Store typed fields, never a preformatted `String` or `Debug` output. A blanket `#[from] io::Error` is a fault. A degraded entry is a path and one of these codes. Gate: `cargo xtask lint` fails a production string literal whose whole text is a `board::` code anywhere but `crates/board-model/src/code.rs`; other code names the `Code` variant.

Rules 3 and 4 on change: after a release, a changed type is a new version and a code is never renamed; until a release or a second user, both change in place and every reader on the machine moves in the same step.

5. **`anyhow` only in a binary's `main`, if at all.** Library crates return typed errors.
6. **Production code does not panic.** No `unwrap`, `dbg!`, `todo!`, `unimplemented!` or `panic!`. Use `expect` only for a proven invariant, and state the invariant in its message. Recover a poisoned lock through a helper, never `.lock().unwrap()`. Tests may unwrap, expect and panic on a broken fixture. Gate: `unwrap_used`, `dbg_macro`, `todo`, `unimplemented` and `panic` deny; `clippy.toml` sets `allow-unwrap-in-tests`, `allow-expect-in-tests` and `allow-panic-in-tests`.

## Structure

7. **One owner for each effect.** The environment, child processes, signal handlers, file writes, locks and stdout/stderr each have one owning module. Signal handlers belong to `board-plugin`'s `process.rs`, which runs children and forwards stop signals to their process groups through crumbkit-process; no other module mutates process-global state. Read configuration once at the boundary. A library that performs an effect has one owning crate: only `board-tree` depends on gix, only `board-index` on rusqlite, only `board-validate` on jsonschema. Tests write fixture files through one test-support function; review keeps this rule for tests, because clippy does not check test code. Code compiled only for tests may call a disallowed method without an exception: each outermost test module file whose tests call one, such as `src/tests.rs` or `src/put/tests.rs`, starts with `#![allow(clippy::disallowed_methods, reason = "BASE-5: test code")]`, and each integration test file in `tests/` that calls one starts with `#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]`. The line stands only in test files, never in the root of a library or binary crate, so it adds no production line. A test module written inside a production file keeps its `#[expect]`, because it is not in a test file, and so does code built for other crates' tests, such as `board-scenario`, because it is compiled without `cfg(test)`. `cargo clippy --all-targets` still checks every production target with the lint on. Gate: clippy `disallowed-methods`, with a reason that names the owner; cargo-deny `wrappers` for crates. When you change the lint wiring, add a forbidden call and confirm that the gate refuses it.
8. **Decisions are pure; effects can be replaced.** Decision code does no I/O. Put an effect behind a narrow trait with a recording fake only when a test needs it; do not add a trait for every helper. Split crates on this line. Production code has no `#[cfg(test)]` branch: a test reads what a run did through a value the run is given, such as the CLI's `Traced`, or a test-only method lives in an `impl` block of a test module. Gate: `cargo xtask lint` counts each indented `#[cfg(..)]` attribute that names `test` in production source, read up to the file's inline test module, and fails unless the count equals `TEST_BRANCH_COUNT` in `xtask/src/source/branches.rs`, which is 0. A seam that defines a whole item in column 0 under `cfg(test)` and again under `cfg(not(test))`, as `put/seam.rs` does, is not counted.
9. **Narrow visibility.** Write `pub(crate)` by default. A `pub` item inside a private module is a mistake. Gate: `unreachable_pub`.
10. **Module layout.** Use `foo.rs` beside a `foo/` directory, never `mod.rs`. Import production items by name; use `use super::*` only in tests. Put large tests in a sibling `tests.rs`. Gate: `mod_module_files`, `wildcard_imports`.
11. **`unsafe` is forbidden.** Set `unsafe_code = "forbid"`. Where a platform needs `unsafe`, isolate it in one crate with `unsafe_op_in_unsafe_fn = "deny"`. Put a `SAFETY` comment on each block and a `# Safety` section on each `unsafe fn`. Gate: `undocumented_unsafe_blocks` deny; `missing_safety_doc` through `-D warnings`.
12. **Suppress with `#[expect]`, never `#[allow]`.** Write `#[expect(lint, reason = "...")]` on the smallest item that needs it. On code only some platforms compile, write `#[cfg_attr(target_os = "...", expect(...))]`, or the expectation goes unfulfilled elsewhere and fails `-D warnings`. The one `allow` is the inner test-code line of rule 7: an `expect` in its place would go unfulfilled on a platform or feature set where none of the file's compiled tests calls a disallowed method, and `allow_attributes` reports only outer attributes. Gate: `allow_attributes` and `allow_attributes_without_reason` deny. `cargo xtask lint` counts the `#[expect]` attributes in production source and fails unless the count equals `EXPECT_COUNT` in `xtask/src/source.rs`: adding one raises the number in the same change, removing one lowers it.
13. **No guard that nobody asked for.** Add a defensive check or a gate only for a failure that has happened or, for untrusted input such as a mounted board, a known class of attack: huge files, deep nesting, cycles, pathological patterns. A refactor deletes code; report the net change in production lines.
14. **Functions stay under 100 lines; a source file stays at 400 lines or fewer, and one already longer never grows.** Gate: `too_many_lines` through `pedantic`; each function over the limit carries its own `#[expect(clippy::too_many_lines, reason = "...")]`. The check `file-size / file-size` runs crumbkit/standards' `bin/file-size` (REPO-12) from the commit `standards/repo-standards.toml` names, on every pull request and in every run on main, where it compares the newest commit with its first parent and gives REPO-12 its result in trew's report; its header lists the files it leaves out, such as `tests.rs`, `tests/` and `vendor/`. Run `bash <crumbkit/standards clone>/bin/file-size origin/main` before you push. To change a file over the limit, trim it by as many lines as you add, or split it in a pull request of its own first. This limit passes rule 13: the old Board's `objects.rs` reached 11,000 lines.
15. **A comment says why, and only when it constrains.** Prefer names and tests. Keep a comment for an upstream quirk, a wire requirement or a measured figure. Do not narrate history. Write a doc comment only when the signature does not already say it. Put notes for agents in `AGENTS.md`.
16. **Secrets are never printed.** Wrap secrets in `secrecy`. Write a manual `Debug` that redacts them. Compare credentials in constant time.

## Interfaces

17. **A command returns one typed report.** A handler returns one `Serialize` report, and one module prints it. Exit codes are 0, 1 and 2 (2: the command line was refused). `--json` writes crumbkit's envelope: `schema` `board/<command>-report/v2`, the report as `data`, and a `board/failure/v1` document in `failures` for each refused path, with its `key` and `index`. A listing adds `total`, `truncated` and `summary`. A failed command prints one `board/failure/v1` document. Notes, such as an index held in memory, go to stderr in both formats. A built-in command has no aliases; a plugin's manifest alias (docs/plugins.md, Aliases) is the one way a word other than a built-in command runs. A read reports every entry even after one fails, and a check checks every entry and lists each degraded one; a write changes everything it was asked to or nothing. One exception: a sync that finds a file edited during its push keeps the edit and lists it in `kept` with `board::sync::kept`, because the push cannot be undone. `board check` exits 1 when any entry is degraded, so it works as a gate. `board refs` and `board get` exit 1 when any path they were asked is refused, and still print their report; a path left past the run's byte budget is refused in its place. `board query` cut at the byte budget exits 0, because it was asked for no path that it refused. Repository tooling follows this rule except `--json`, which it gains when something reads it. Gate: `print_stdout` and `print_stderr` deny.
18. **No async runtime.** Board is a local, synchronous CLI, and gix and rusqlite are synchronous. A dependency that brings in an async runtime states why in the change that adds it.

## Tests

19. **Tests come first and describe behaviour.** Keep unit tests inline or in a sibling `tests.rs`, and integration tests in `tests/`. Name each test as a sentence about behaviour. Test against real local dependencies: git repositories in temporary directories, SQLite, child processes. Pair every refusal test with an otherwise identical case that is admitted, and assert the exact code. Test a rule as a pure function over many generated cases (`proptest`). Integration tests prove the wiring, a few for each seam. Keep a property test over real repositories only for an invariant that crosses a seam: one at the index snapshot shows that a warm index decides as a cold one, and each command that reads the index has a short example that answers the same warm as cold. Freeze wire formats and canonical output with golden bytes. Fuzz every parser that reads untrusted input with a `bolero` target: it runs as a randomised test in the gate and as coverage-guided fuzzing in a scheduled job, so the target cannot rot. Nextest uses `retries = 0` (a flaky test is a defect) and `fail-fast = false`, and stops and fails a test still running after 90 seconds, so a hung test fails its shard by name and keeps its log; a test that needs longer gets a reasoned override in `.config/nextest.toml`. Run doctests separately.

## Performance

20. **Count work, not time, in the gate.** A work-count test asserts how much work an operation does: after one record changes, a refresh parses exactly one blob; resolving through `n` pointers reads at most `n` pointer records. Such tests never flake, and they catch work that should grow with the change but grows with the corpus. One timing job runs the reference boards against the budgets in `docs/architecture/performance/budgets.md`, reports every run and fails above three times a budget. A bound on what an agent receives (rows, bytes) stays small and explicit; a bound that only sizes Board's own work is set for realistic growth.

## Toolchain and gates

21. **The same gates everywhere.**
    - Use edition 2024 and the default rustfmt settings.
    - Pin the toolchain in `rust-toolchain.toml`, and state the reason when it holds back a version.
    - Declare `[workspace.lints]`, and set `[lints] workspace = true` in every member.
    - `bin/lint` runs `cargo fmt --all --check`, then `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`, then `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items --locked` (most items are `pub(crate)`, so without the flag their docs go unchecked), then `cargo xtask lint`.
    - `bin/test` runs nextest with the profile in `.config/nextest.toml`, then doctests. `bin/test rust [nextest options]` and `bin/test doc` run one part.
    - The pull-request lane, `ci.yml`, runs on Linux for each pull request and push to `main`. It runs the same scripts split across parallel jobs: `lint` (`bin/lint`, `bin/test doc`), six `test shard` jobs that each run a sixth of nextest's tests, chosen by a hash of the test's name, three `test` gate jobs, three `git-floor shard` jobs, which split the same way and run the tests that spawn git (board-tree and board-cli's `built_in::review` module) against git 2.39, the oldest Board supports, in a Debian bookworm container as an unprivileged user, and three `git-floor` gate jobs. The `git-floor shard` jobs run on a push to `main` and when `release.yml` calls the lane, and are skipped on a pull request. The three `git-floor` gate jobs keep the names `git-floor (1/3)` to `git-floor (3/3)` that the ruleset requires; on a pull request they pass when the shards were skipped, and in every other run they fail unless every shard succeeded, so a release still needs the shards to pass on the commit it tags. Apple's git on macOS 15 is built from git 2.39.5, so `git-floor` catches on Linux a git flag that a Mac would refuse. Each job restores the dependencies' build with `Swatinem/rust-cache`, and only `main` saves it. It also runs `cargo deny check`, `cargo shear` and `zizmor` on the workflows. On a pull request, the last step of `supply-chain` fails when the pull request changes a file that `.github/owner-paths` names and its body lacks exactly one line `Owner-answer: <id>`, the id of the owner's answer that approves it; the step reads the list and `bin/owner-answer` as the base commit holds them, and `xtask/tests/owner_answer.rs` tests both. On `main`, two more jobs then upload trew's report of `standards.toml`, which lists those jobs' results as the suite `gates`; they report only, and no merge waits for them. `mods.yml` runs `claude plugin test` on each `plugins/<name>/claude-code/` mod, checks that `.claude-plugin/marketplace.json` lists every mod, and validates the marketplace. It runs only when a change touches a file under a `claude-code/` directory or the marketplace. The lane takes as long as its slowest job. With the cache restored, `lint` takes about two minutes. On 29 November 2026 the tests ran in three jobs, which took 8.0, 10.3 and 8.0 minutes in run 46224169267. On 3 December 2026 they took 15.1, 16.3 and 13.5 minutes in run 47199149180, each using its runner's four cores fully, and on slower runners pull requests lost a job to the 20-minute limit. The tests now run in six `test shard` jobs, which take about 12 minutes each by that run's test time, so a shard is still the slowest job in the lane. In run 47227598123 on 3 December 2026 the six shard jobs took 6.5 to 9.3 minutes. The tests that took over a minute in CI start first in their shard, by a priority in `.config/nextest.toml`, and the hint-walk test in `tests::recoveries` reserves two of a runner's four threads, so the tests beside it do not slow its steps past their 10-second limit. The repository's ruleset requires the checks `test (1/3)` to `test (3/3)`, so three gate jobs keep those names. Each needs the shard matrix and the `file-size` job, runs under `if: always()`, because the ruleset counts a skipped required check as passed, and fails unless every shard succeeded. On a pull request each gate also fails unless `file-size` succeeded, so a file that breaks the 400-line limit stops the merge. In every other run a gate also passes a skipped `file-size`, because a release run skips it. A change to the shard count edits ci.yml alone, and `xtask/tests/ci.rs` checks that the gates keep the required names, the result check and the `file-size` step, and that each shard's partition count equals the matrix's length. `git-floor` ran as one job until 29 November 2026, when it took 15.9 minutes with a restored cache: 1.5 minutes to build and 13.7 to run 1,183 tests. Split in three, the `git-floor shard` jobs took 5.7, 6.8 and 5.3 minutes in run 46224169267 on 29 November 2026. Each spent 1.2 to 1.5 minutes building and 3.4 to 4.5 minutes running its tests, and they ran 407, 392 and 384 tests. A changed `Cargo.lock` still restores most of the cache. The build starts from scratch after a toolchain bump or a change to a `CARGO*` or `RUST*` variable, after GitHub evicts the cache, and on a pull request that runs before `main` has saved one.
    - The slow lane, `slow.yml`, runs nightly on `main` and by hand. It runs both scripts on macOS, fuzzing (rule 19), the timing job (rule 20), and `cargo mutants` over the Rust lines changed since a base commit, in the files that `.cargo/mutants.toml`'s `examine_globs` name: those that write, sync or delete a board's files, or scan what it writes for secrets. Mutants run in two passes: the first tests each mutant with its own crate's tests, and the second tests the mutants the first missed or timed out with the whole workspace's tests. The second pass gives each mutant at least 1800 s, twice the 900 s at the top of the 800 to 900 s that a run of the whole workspace's tests takes with no failure, so that a mutant no test catches is reported missed and not timed out; `xtask/tests/mutants_workspace.rs` checks that floor and that six mutants at it fit in a shard's timeout. Before the first pass, on a night that holds a mutant, the `mutants-baseline` job runs the whole workspace's tests once under nextest's `mutants` profile, those of the packages that hold a mutant first, because the second pass runs every package's tests. It fails when a test takes over 45 s, below that profile's 60 s limit, because every mutant would fail a correct test at that limit and count as caught; its summary lists each test over 30 s. `bin/baseline-times` runs those tests and reads their times, and `xtask/tests/baseline_times.rs` tests it. The first pass's shards skip their own baseline, and each mutant's test timeout is five times the test time of the packages that hold a mutant, and at least 180 s. Both passes print their list of mutants first and every result with `--caught --unviable`. They set the kernel's core pattern to a plain file with `sysctl` and the core limit to 0, and fail when the core pattern still pipes to a program, because each test that aborts on purpose otherwise starts a crash handler outside any memory limit; and they run `cargo mutants` in a systemd scope limited to 10 GiB with no swap and with `OOMPolicy=continue`, so a mutant that allocates without end has only its own process killed and the pass goes on to the next mutant. `bin/mutants-memory` logs each mutant's build and test peaks, its out-of-memory kills and the machine's lowest free memory. `bin/mutants-kills` then fails a shard whose build the kernel killed, never counting that mutant unviable, and moves to timeout.txt a caught mutant whose first failing test timed out or was killed with no out-of-memory kill. `xtask/tests/mutants_limits.rs` checks both passes and tests `bin/mutants-kills`. The nightly base is the head of the newest scheduled run of the last 3 days whose mutants jobs and `missed-mutants` job all passed, or, with none, the last commit before 00:00 UTC of the previous day; the `base` job's summary names it and says why. A hand-run may give `mutants-base`, which does not move the nightly base. Fuzzing runs every night. Linux timing and mutants are skipped when `main` has not changed since the previous scheduled run whose conclusion is not cancelled, except that a Monday run that times macOS also times Linux. A run in which a job timed out ends cancelled, as a hand-cancelled run does, so the night after either runs Linux timing and mutants again. Of the scheduled runs, only Monday's runs the scripts and the timing job on macOS, which bills ten times Linux. It skips them when `main` has not changed since the previous Monday run whose `macos` job passed. After a Monday run whose `macos` job failed or was cancelled, macOS therefore waits for the next Monday and then runs again, even on an unchanged `main`. A hand-run always runs the macOS jobs. A failure that only macOS shows can therefore stay on `main` for up to a week before the slow lane reports it, and a release does not check macOS, so the Monday run is what catches it. In a scheduled run, the `report` job opens an issue for each job that failed or ran past its timeout, titled "Slow lane job <job> failed" and labelled `red-lane`, and creates the label when it is missing. A later failure of the same job comments on that job's issue while it is open. When the job passes in a later scheduled run, the `report` job closes its open issue with a comment naming that run. A skipped job leaves its issue as it is, and a cancelled job, which ran past its timeout, comments on its issue or opens one. A re-run of a scheduled run closes no issue, because a later night may have opened it. The `timing` job closes its issue only in a run that also times macOS, because a pass on Linux alone says nothing about the macOS leg. Only scheduled runs report, and a scheduled run cancelled by hand reports nothing. A mutant the second pass misses or times out fails no job. The `missed-mutants` job, in scheduled runs and hand-runs, lists it in one open issue titled "Missed mutants" and labelled `missed-mutants`, grouped by file, and edits that issue's body; it opens the issue only when none with the label is open, and never comments. `bin/missed-mutants` writes the body, and `xtask/tests/missed_mutants.rs` tests it. Each earlier entry is matched to a position that `cargo mutants --list` names at the run's commit for the same file and mutant: the entries of one file and mutant are matched in order to the nearest positions, so an entry follows its code when lines move and identical mutants in one file stay apart. A run updates an entry whose position it missed or timed out again, removes one it caught or found unviable in either pass, removes one as gone when the list has fewer positions of its file and mutant than the body has entries and it is the one left over, removes one in a file outside `examine_globs` as out of scope, and keeps one it did not test, written at the position it matched, so that its moves do not add up over nights; identical mutants that move in one night by more than half the lines between them can still be matched to the wrong copy; the step summary lists each removal and its reason, and the out-of-scope removals on their own line. The job also runs when the first pass caught everything. It reads only the body of an issue that GitHub's Actions bot wrote, passes its text to awk through files so that no shell evaluates it, and holds only `contents: read` and `issues: write`. A concurrency group keeps two runs from editing the body at once, and a run whose commit is an ancestor of the commit the body names edits nothing. GitHub refuses an issue body over 65,536 characters, so a body over 65,000 bytes fails the job, leaves the issue unchanged and uploads the whole list as the run's `missed-mutants` artifact; in a scheduled run the `report` job then opens "Slow lane job missed-mutants failed", and the nightly base stays until the list shrinks. A missed mutant is fixed by the test that catches it. A shard that runs past its timeout never passes, so the base does not move; after 3 days it falls back to the previous day, which bounds a failing streak's range to about 4 days of changes.
    - `release.yml` runs the pull-request lane, then builds `board` with `cargo auditable` for aarch64-apple-darwin, aarch64-unknown-linux-gnu and x86_64-unknown-linux-gnu, runs `bin/install-gitleaks` and then `bin/install-check` on each platform, attests each archive's build provenance, and attaches the archives and `SHA256SUMS` to the release the tag `v<version>` names. A failed release job leaves no release, because the GitHub CLI deletes its draft when an upload fails, and a run again creates it; no run replaces a release that exists. The tag must equal board-cli's version, which `board --version` prints before the `+` and the commit it was built from. A release does not run the slow lane, so it never waits for a macOS runner; the nightly runs cover macOS, fuzzing, timing and mutants. A pull request that changes `release.yml` builds and install-checks every archive and publishes nothing.
    - Every action is pinned by commit SHA and every installed tool by exact version.

## Documentation

22. **Docs are a tree.** `docs/` and every directory below it is a node. When a node is full, detail moves one level deeper: a file such as `docs/architecture.md` links once to a leaf file in `docs/architecture/`, which holds the detail, and keeps a short summary that says what the leaf covers. No rule or value is stated at both levels. `DOCS.md` lists only the files directly in `docs/`.

## Command line

AGENTS.md 9 sets the goal: the CLI serves agents and people equally. These rules
make it concrete. Rule 17 already fixes the report, the exit codes and `--json`.

23. **Output is bounded and says what it left out.** A command that lists entries
    (`check`, `ls`, `refs`, `plugin list`, `plugin find`, `query`) shows at most
    100 by default in JSON and 20 in text. `--limit <n>` (1 to 10,000) or
    `--all` changes both. When text leaves entries out, its count line on stderr
    gives the count shown, the total and the command with `--all` that prints
    every one. JSON carries `total` and
    `truncated`. `query`'s JSON gives no total, because it does not fetch the
    rows it leaves out. `check` lists only degraded
    entries unless `--healthy` adds the healthy ones after them, so a cut
    never hides a problem behind healthy entries. `refs`
    limits each path's answer on its own, so the caller bounds a run by how many
    paths it asks. `get` and `refs` stop answering once their output reaches
    64 MiB and name every later path in the `left_out` of one
    `board::output::over_budget` failure, to ask for in another
    run. `query` stops before the
    row that would take its rows past 64 MiB, even with `--all`, and marks the
    cut with the same code; it refuses a first row or a single value longer than
    that, where `get` and `refs` always answer their first path, because a
    query can ask for fewer or smaller columns and a file has no smaller form.
    An empty listing says so on stderr instead of printing nothing. Gate: a test
    walks the clap command tree and requires every listing command to take these
    flags.
24. **Help is a tree that ends in examples.** `board --help` gives one line per
    command and the commands a newcomer runs first. `board <command> --help`
    describes every argument and option, and ends with at least one example.
    Gate: a test walks the clap command tree and requires help text on every
    command, argument and option, and examples on every command that runs.
    Every example in help must parse as a real command line.
25. **Every error says what failed, for which value, and what to try next.** A
    refused command line is an error like any other: it has the code
    `board::cli::usage`, exit code 2, and a `board/failure/v1` document
    when `--json` is on the command line. clap suggests the nearest command or
    flag for a misspelling. Text errors are `error: <message>`, then clap's
    `usage:` line when clap prints one, then `help:` and `code:` lines. One
    exception: a command group run without a subcommand prints the group's
    help page on stdout and exits 0, as a help run does, with or without
    `--json`. JSON errors carry `recovery` beside `code` and
    `message`. A record
    refused by its schema names the JSON pointer that failed and why. Gate: the
    hint for each code is chosen by an exhaustive `match` on `Code`, so a new
    code does not compile until it has a hint, and a test requires every command
    a hint names to parse. crumbkit-test's recovery check provokes every code
    it can through the command line and runs each command a hint names, up to
    three hops. A command that fails again with a code earlier in its chain
    fails the check, except `check`, which reports what is still degraded. No
    chain runs a command line twice. A chain may come back only to a `check`
    that a hint says to run after a fix ("then run `board check ...`"), and it
    ends there. The check accepts
    the placeholders `<dir>` and `<command>`, which only the reader can fill
    in. Any other placeholder, such as `<path>`, belongs to a generic hint for
    an error that lacks the value, and fails the check. crumbkit-test's twin
    check runs, for each code, a refused line beside a line of the same
    command one word apart, or without one variable, that succeeds. A code
    that no word or variable causes is listed with its reason and the test
    that pairs it. A listing's entries, such as `plugin list`'s, report each
    one's problem as its status and carry no hint. A plugin's own codes carry
    the plugin's message and the plugin's own hint when it gives one, never a
    hint from Board.
26. **Output does not depend on the terminal.** Board prints the same bytes to a
    terminal as to a pipe, with one exception: a plugin capability called
    without `--json` prints its output as text when stdout is a terminal, and
    as canonical JSON when it is not (`crates/board-cli/tests/terminal.rs`).
    Board does not use colour, wrap lines or detect a terminal on stderr.
    `board call` takes a terminal on stdin as no
    input, and does not read stdin for a capability whose schema admits only
    flag properties, or for a target nobody offers, so it does not wait for input nobody will type. The report goes to stdout. Notes, hints and text errors go to
    stderr.
30. **Board keeps a record of its own runs and can read it back.** Each run
    appends one line describing its shape to the usage log, and never a
    value the caller typed. `board self usage`, `board self figures list`,
    `board self runs list` and `board self runs export` read that log.
    Gate: a CLI test runs board against a temporary state directory and
    reads the line back through each command.

## Call order

27. **Types enforce a fixed call order.** When calls must happen in a fixed
    order, each step takes ownership of the value the previous step returned
    and returns the value the next step needs, so a call out of order does not
    compile. A step that needs an earlier value to stay held, such as a lock,
    borrows it instead. In `board-index`, `Index::write` returns a `Writer`,
    `Writer::decide` consumes it with the entries the run decided, commits
    and returns a `Decided` holding them, `Decided::view` consumes that, fills
    the views with them and returns a `View`, and only a `View` reads them;
    dropping a `Writer` rolls back. In
    `board-tree`, `lock` returns a `Lock`, `stage_commit` borrows it and returns
    `Staged`, and `finish_commit` consumes `Staged`.

## Baseline lints

    [workspace.lints.rust]
    unsafe_code = "forbid"
    unreachable_pub = "warn"
    missing_debug_implementations = "warn"

    [workspace.lints.clippy]
    pedantic = { level = "warn", priority = -1 }
    module_name_repetitions = "allow"
    must_use_candidate = "allow"
    missing_errors_doc = "allow"
    dbg_macro = "deny"
    unwrap_used = "deny"
    todo = "deny"
    unimplemented = "deny"
    panic = "deny"
    undocumented_unsafe_blocks = "deny"
    disallowed_methods = "deny"
    disallowed_macros = "deny"
    disallowed_types = "deny"
    allow_attributes = "deny"
    allow_attributes_without_reason = "deny"
    mod_module_files = "deny"
    print_stdout = "deny"
    print_stderr = "deny"
