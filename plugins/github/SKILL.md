---
name: github
description: 'Records GitHub pull requests and issues, and sends pushes, pull requests, comments, issues, tags, releases and merges once their gates pass. Use it in place of git push and gh for sending.'
---

# github

A pull request or issue that a record names should be a reference to its
`github/pull/v2` or `github/issue/v2` record, so `board check` can follow it.
That record names its repository's `board/repo/v2` record, which the plugin
writes beside it. Content you send to GitHub should go through this
plugin's actions, so the boundary checks it first.

Each action's flags are in `board github <action> --help`, and a refusal's
message names its next step. This skill says which action to use and the
calls the messages leave to you.

## Record a pull request or issue

Run `board -C <board> github ref --ref <owner>/<repo>#<number>`, such as
`--ref octo/widgets#12`, and put the `path` it returns, such as
`/gh/octo/widgets/pulls/12`, in the record that names it. You need not know
whether the number is a pull request or an issue, and running it again is
safe.

## Send to GitHub

Run each action from inside the checkout. From a checkout no board mounts,
add `--personal` after `board`.

- Push the branch checked out: `board github push`.
- Push and open a pull request: `board github pr-create`. It attaches the
  pull request to the open change named after the branch, or to the change
  `--change` names. When the output has `change_note`, it attached none;
  run the command the note gives.
- Change a pull request, comment or open an issue: `pr-edit`, `comment`,
  `issue-create`. `pr-edit`, `comment` and `merge` need `--change
  /changes/<name>` or `--repo <owner>/<name>`; without either they refuse
  with `github::repo::required`. From a checkout of another
  repository than the one named, they refuse with
  `github::repo::differs`; run them again from the right checkout.
- Tag a release once it is approved and merged: `board github tag`. It
  never moves or deletes a tag, so a tag that exists means releasing the
  next version under a new name. Then run `git fetch origin tag <name>`.
- Publish a release of a tag: `board github release-create`. Put only the
  files to publish in the `--assets` directory. After a failure, run the
  same command again: it resumes the draft.
- Squash-merge the pull request of a change in its land phase: `board
  github merge --change /changes/<name>`. It moves the change to its next
  phase and the mount to the merged commit, so do not run `board mount
  update` after it. Run it in the board that holds the change, with `-C`
  for another board, and never name the change through a mount. When
  `queued` is true, a merge queue holds the pull request: after it merges,
  run `board changes advance --path <change>` in the same board, then the
  `mount_warning` command, if any.

While the owner's signed-rounds file lists any board, push only a change
branch and merge only with `--change`: `github::push::default_branch` and
`github::merge::no_change` refuse the rest, and `signed-approval` in a
merge's missing checks waits on the owner's signed approval of the plan.

On `github::boundary::refused`, nothing was sent. Change what the message
names and run the action again. A boundary is a record the owner keeps, so
ask before you change one. Pass `--ask_owner true` only when the exact
content must go as it is.

## Record a passing CI run

Once CI has passed on a change's head, run
`board github ci --change /changes/<name>` from the checkout. It writes a
`runs/run/v1` under the change's suite and attaches it, so the suite-run
check passes. It sends nothing to GitHub. While checks are pending, wait
and run it again; after a failure, fix it, push and attach the new head
first.

## Raw git push and gh

Do not send to GitHub with `git push` or `gh` directly. In Claude Code, the
`board-github` mod refuses them when a boundary covers the repository and
names the command to run instead. In a subagent's prompt, name the `board
call github.<action>` in place of a raw push.

To check pushes made outside Board too, `board github install-hook` prints
a `pre-push` hook and the command that installs it. Show the owner the
command and run it only with their approval.

## Refusals that need judgement

- `github::gh::failed`: after a check passed, look on GitHub before you run
  the action again, since the content may have been sent.
- `github::merge::advance`: the pull request merged but the change did not
  move. Do not merge again.
- `github::hook::exists`: ask the owner before you move the checkout's own
  `pre-push` hook aside.
