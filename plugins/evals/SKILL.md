---
name: evals
description: 'Records every test of a library, tool, model or agent as an eval with its runs. Use it before you start a test, to see what was already tested, and when you conclude a test.'
---

# evals

Record every test of a library, tool, model or agent as an eval.

## Which board

Use the board your instructions name. If they name none, run
`board --personal ls /`: it lists the personal board when the known boards
file names one, and refuses with `board::config::not_found` when it names
none. When it lists the board, use `board --personal` where this skill says
`-C <path>`. When it refuses, ask the person you work for the board's path.
An eval goes in the personal board unless one of these applies:

- The owner names another board to share it in, such as a team's board.
  Write it there.
- The eval tests the code of the repository you are in, and its cases should
  change with that code, as an agent's regression suite does. Write it in
  the repository's board if that board enables the evals and runs plugins.
  It does when `board plugin list`, run in the repository, shows both as
  `enabled`. Otherwise write it in the personal board.

A decision, such as whether to adopt a library, never goes in a repository's
board.

To run a command in a board other than the one you are in, add `-C <path>`,
as in `board -C ~/Code/personal-board put ...`.

## When the board mounts repositories

Run `board -C <board> ls /`, or `board --personal ls /` for the personal
board. A board whose top level lists no `repos` directory mounts no
repositories. In such a board, skip this section: name each repository the
eval concerns in `subjects` as `owner/name`, and leave `mounts` out. Add a
mount only in a board that already mounts repositories.

A board that mounts repositories mounts each one at `/repos/<name>`: a
`board/mount/v1` record whose `repo` is the repository's path. Find the
mount of the repository you are in before you test.

1. Take the repository's path from
   `dirname "$(git rev-parse --path-format=absolute --git-common-dir)"`. It
   gives the main checkout even from a worktree.
2. Only after `board -C <personal board> ls /` lists a `repos` directory,
   run `board -C <personal board> ls /repos`, which lists the mounts. Each is a file
   `repos/<name>.json` in the personal board's directory; read them. The one
   whose `repo` is that path (after expanding a leading `~/`) is the mount.
3. If none matches, add one named after the repository's directory, with
   `commit` set to the output of `git -C <path> rev-parse origin/main`:

       echo '{"$type": "board/mount/v1", "repo": "<path>", "follow": "origin/main", "commit": "<commit>"}' \
         | board -C <personal board> put /repos/<name>

   `board mount update /repos/<name>` later moves `commit` to the current
   `origin/main`. It cannot create a mount.

## An eval in a board with no mounts

This planned eval names its repository as `owner/name` and has no `mounts`.
Write it with `board put /evals/<name>`; steps 3 to 5 add its suite, runs and
verdict.

```json
{
  "$type": "evals/eval/v1",
  "question": "Does clap parse a flag given twice as the last value?",
  "subjects": ["clap-rs/clap"],
  "status": "planned"
}
```

## Steps

1. Before testing anything, look for earlier evals. Run
   `board evals about --subject <name>` with each thing you will test.
   When the board mounts the repository you are in, also run
   `board evals about --mount /repos/<name>` with its mount. The `mount`
   lookup finds the evals that name it in `mounts` and the evals stored in
   the repository's own board. It reads that board through the mount at the
   mount's `commit`, so it misses evals the repository added after that
   commit. To see them, run
   `git -C <path> fetch`, then `board mount update /repos/<name>`, which
   moves `commit` to the fetched `origin/main`. Evals not yet on
   `origin/main`, such as ones on your branch, are not seen this way.

   Ask the personal board and any board the owner named for sharing.
   `board evals open` lists the evals not concluded or
   abandoned.

   When a concluded eval with a `supported` or `refuted` verdict covers
   your question for the same subjects and versions, do not test again.
   Cite the eval's path and verdict where you rely on it, such as a plan, a
   review finding, a decision or the reply to the owner, and record nothing
   new. When the subject's version or the conditions differ, write a new
   eval that names the earlier one in its `question`, and say in its
   `conclusion` whether the verdict changed.

   `decision` takes the path of a `plans/decision/v1` and nothing else. Say
   the choice an eval informs in `informs`, and set `decision` when the
   decision is recorded.

   When the earlier verdict is `inconclusive`, read its `conclusion` first.
   If the conclusion names a follow-up eval, use that eval. Otherwise write
   a new, narrower eval that names the earlier one in its `question`. Never
   edit the earlier eval.
2. Run the remaining steps in the board you chose. Before gathering
   evidence, write `evals/eval/v1` with `board put /evals/<name> < eval.json`.
   Give the question, the subjects and `status: planned`. Each subject is a
   repository as `owner/name`, such as `clap-rs/clap`, or a board path, such
   as `/repos/<name>`. The schema
   refuses a bare name such as `clap` with `board::record::invalid`, but
   `board evals about --subject clap` still finds `clap-rs/clap`. In a board
   that mounts repositories, put `mounts: ["/repos/<name>"]` with the mount
   of each repository the eval concerns, so an agent working there finds it.
   A `mounts` path is read in the board that holds the eval, and
   `board check` reports `board::ref::dangling` when that board has no such
   mount. In the repository's own board, a shared board without the mount,
   or a board with no mounts, leave `mounts` out.
3. Say how it is tested in a `runs/suite/v1` at `/suites/<suite>`: the
   subjects, the method, the cases and the measures, each with its unit.
   `board ls /suites` lists the suites; reuse one that already tests this.
   List the suite in the eval's `suites`. `runs.md` beside this file
   gives a whole suite record and a whole run record, with each field.
   When a case's trials start agent sessions or cost money, pilot the suite
   first: before an arm starts, run one trial of each of its cases, scored as
   usual. Pilot an arm that is built later just before it starts.
   Then give a reader with no other context, such as a fresh subagent, each
   case's text and its fixture files, and ask whether the fixture shows what
   the case claims. Start the full arm only when no pilot trial stopped at a
   permission prompt or a fault of the harness, and the reader confirmed
   every fixture. A pilot trial that ran to its end and failed its checks is
   no reason to change the case. Fix a failed case and pilot it again; after
   two failed pilots of one case, stop and tell the owner. Save pilot
   evidence under `evals/<name>/evidence/pilot/`, write no run record for
   it, never count it, and name that folder in the first run's `setup`.

   When you plan a harness, the code that runs a suite's trials, state its
   non-test line count in the plan. It is at most 600 lines as `wc -l`
   counts them, leaving out tests, recorded command texts and shared
   helpers. A larger harness needs a reason in its plan, accepted by the
   lead or owner who approves the plan. When the board's repository has
   shared stand-ins in `evals/_stand_ins/`, such as `evals/_stand_ins/board`
   for Board, the harness copies those and writes no stand-in of its own.
4. Write one `runs/run/v1` per run at `/suites/<suite>/runs/<id>`, where the
   id is a UTC timestamp and a short random suffix, such as
   `20261018T101500Z-a3f9`. Give `by`, `started`, `scope` (`full` when every
   case ran), `dirty` when you know whether the tree under test had
   uncommitted changes, the versions used and any `setup`. List each case's
   outcome or measures, numbering repeated trials of a case with `trial`
   from 1. A case that did not pass needs a `note` saying why. Save raw
   files, such as logs, under `evals/<name>/evidence/` in that board's git
   repository, commit them, and reference them from the results. Add the
   run to the eval's `runs`, and set `status: running` at the first run.
5. Conclude with `verdict` and `conclusion`, and set `status: concluded`.
   The eval's `runs` lists the runs the verdict rests on.
   `README.md` beside this file gives a concluded eval. If you stop
   before concluding, set `status: abandoned` and say why in `conclusion`.
6. After an `inconclusive` verdict, the `conclusion` says what would make
   the question conclusive, such as more trials, fixing a cause of error,
   blind scoring or a threshold set in advance. Keep `status: concluded`
   and choose one:
   - Write a narrower eval that tests one of those changes now, with
     `status: planned` (step 2), and give its path in this eval's
     `conclusion`. Give it a new suite whose `method` states the thresholds
     for `supported` and `refuted`, so the earlier runs keep their method.
   - Say in the `conclusion` why the question is not worth pursuing.

   Tell the owner which you chose, because the owner may choose the other.

A personal board that mounts a repository at `/repos/<name>` lists that
repository's evals in `about` and `open`. The plugin's README says how to
write through such a mount.
