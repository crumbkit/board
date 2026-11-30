---
name: rules
description: 'The plugin formerly called controls, which keeps requirements on files as records in the board. Use it when you start work in a board or a mounted repository, and before you edit a governed file.'
---

# rules

Follow the requirements a board records for its files.

## Which board

Your instructions name the board that holds the rules. If they name none,
use the board you are in. A personal board can hold the rules of the
repositories it mounts, such as `/repos/crumbkit`; then ask it about a file
by its mounted path, as in `/repos/crumbkit/docs/README.md`.

To run a command in a board other than the one you are in, add `-C <path>`.

## Steps

1. When you start work, check the directory you will work in:

       board -C <board> rules check --path /<directory>

   `measured` lists the rules with a budget, with `used`, `max` and every
   file the budget counts under the path. A budget with `per: "file"` limits each file on
   its own: `used` is its `largest` file's, and `over` lists each file over
   `max`. `versions` lists the rules with a version rule, and `behind`
   names each file and line that pins a version older than `at_least`.
   `zeros` lists the rules whose named measures must be 0 in their suite's
   latest run, with the run, its age, each measure's value and `state`.
   `stated` lists the written requirements, with
   their `paths` patterns and how many of their files are under the path;
   `board get <rule>` shows which files a rule names. `passed` is
   false when a budget is exceeded, a pin is behind, a measured rule
   lists a file in `unreadable` or a zero rule's `state` is not `zero`; the call still exits 0. It exits 1 when a
   rule is degraded or a version rule's capture is invalid, and the error
   names each rule.

   A rule that names a file Board could not read through a mount is
   listed in `warnings` with code `board::ref::unreadable`, and `passed`
   is false. That rule is still owed: never delete it. Run the check
   again, and if the warning stays, run `board check` on the mount it
   names and repair the mount as its hint says.

   A mount is read at the commit its pointer pins, which follows the
   repository's main branch. On a branch, commit your edits and run the
   check from your checkout with `--checkout`, so it reads your HEAD:

       board --checkout rules check --path .

   `read` names each mount the files came from and the commit it read.
   When you run the check from a checkout without `--checkout`, and its
   HEAD is not the commit read or it has uncommitted changes to tracked
   files, the output carries `checkout`. It names both commits and gives
   in `run` the command that measures your HEAD. When HEAD differs from
   the commit read, the check did not measure your branch, whatever
   `passed` says. When `uncommitted` is true, HEAD is the commit read, so
   the check measured your last commit but missed your uncommitted edits;
   commit them and run the command in `run`.
2. Before you edit a file, ask which rules apply to it:

       board -C <board> rules for-path --path /<file>

   Follow each requirement it returns, including a rule the mounted
   repository holds itself, such as `/repos/<name>/rules/<rule>`; a
   `shadows` field means the board's copy replaces that repository rule.
   A new file is asked about by the
   path it will have. For several files or a pattern, such as
   `/repos/<name>/crates/store/**`, pass them on stdin:

       echo '{"paths": ["/<pattern>", "/<file>"]}' | board -C <board> rules for-paths
3. Some rules are obligations, with `kind: obligation`: work that a
   landed change left owed, and the output gives each its `close` line.
   Once the work one names is committed, delete it with
   `board rm <path> -m '<message naming the work>'`, so the board's
   history says which work closed it; merging the work does not clear it. When
   your work leaves something owed, write a new rule with
   `kind: obligation` that says what is owed, which change owes it, and the
   file it applies to. Set `owed_by` to the path of the record that owes
   it: a `github/pull/v2`, a `review/report/v1` or a `plans/decision/v1`.

4. To check text before it leaves the checkout, such as a pull request
   body, pass the rules and the named parts on stdin:

       echo '{"rules": ["/<rule>"], "parts": {"pr.body": "<text>"}}' | board -C <board> rules evaluate

   Each result says whether that part passed that rule, with the line
   and text of each finding. Fix each failed part and evaluate it again.

5. To report a repository's compliance, as its CI does, run from its
   checkout:

       board --checkout rules report --path /repos/<name> > rules-report.json

   It prints one `rules/report/v3` document of every rule, group and
   compliance suite that reaches the repository and exits 0 whatever they
   found. Pass `--repository owner/name` when the clone has no origin.

6. To get the skills and context registered for a workflow stage, name
   the repository, the stage and your kind of agent:

       board -C <board> rules for-stage --path /repos/<name> --stage orient --agent builder

   Load each skill in `skills` from its `file` when you need it, and follow
   each `context` text. A registration is a rule under `/rules/imposed/`
   whose `show` is `{"stage": ..., "agent": ...}`; write one there.

The plugin's README.md gives the rule record's fields and rules.
