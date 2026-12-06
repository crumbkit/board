# github

A Board plugin that records GitHub pull requests and issues as typed records,
so other records can reference them, and sends content to GitHub. It checks
no boundary: the boundary plugin's example pre-push hook and gh wrapper do,
when the owner installs them. SKILL.md holds the procedure.

## Records

`github/pull/v2` at `/gh/<owner>/<repo>/pulls/<number>.json` and
`github/issue/v2` at `/gh/<owner>/<repo>/issues/<number>.json`.

```json
{
  "$type": "github/pull/v2",
  "repository": "/repositories/octo/widgets",
  "number": 12,
  "title": "Add a widget"
}
```

- `repository` and `number` are required. `repository` is a reference to
  the repository's `board/repo/v2` record (docs/architecture/paths/repos.md),
  so `board refs` and `board check` follow it.
- `title` is the title when the record was written. The plugin keeps no other
  GitHub state and never updates the title.
- The page, such as `https://github.com/octo/widgets/pull/12`, follows from
  `repository` and `number`. Every reader derives it with
  `board_plugin_github::records::Named`, so the record holds no URL that
  could disagree with them.
- Each command that writes a pull or issue record writes the repository's
  record in the same batch when the board lacks it, through
  `board_ops::repo::ensure_through`. A writer that got there first makes
  the batch `board::put::stale`, and nothing is written; run it again. A
  file at the repository record's path that is not that record is
  `github::repo::occupied`, with `board::repo::invalid` or
  `board::repo::path_mismatch` in `fields.code`; remove it with `board rm`
  and run the command again.
- A record already at the path that names another repository or number is
  `github::record::path_mismatch`, and one whose `repository` is not the
  record of a GitHub repository is `github::record::not_github`. `board
  check` does not give these codes; the github plugin gives them when it
  reads the record.

`github/pull/v1` and `github/issue/v1` held `owner`, `repo` and `url` in
place of `repository`. Their schemas stay, so a board that holds them still
checks them, but the plugins read only v2. `ref` refuses a v1 record at the
path it would write as `github::record::old_version`, whose hint is `board
github migrate --apply`.

## Capabilities

- `ref --ref <owner>/<repo>#<number>` writes the record. When a pull or issue
  record for that number is already there, it reports it and runs nothing
  else. Otherwise it runs `gh api repos/<owner>/<repo>/issues/<number>` once.
  GitHub answers that for pull requests too, and the answer's `pull_request`
  field says which it is. It then writes the record with an expect-none put.
  It returns `path`, `type`, `written`, `url`, the page the record derives,
  and `title`, which is null when the record holds none.
  - A reference that is not `owner/repo#number` is refused by Board with
    `board::plugin::bad_input`.
  - GitHub's 404 is `github::ref::not_found`.
  - gh missing, failing, running past 20 seconds or printing more than 16
    MiB is `github::gh::failed`, with gh's error in the message.
  - A record already there that Board marks degraded, such as one with
    capitals in `owner`, is `github::record::degraded`, with Board's code in
    `fields.code`. A record whose body does not read as a JSON object is the
    same code with `github::record::unreadable` in `fields.code`.
  - A v1 record already there is `github::record::old_version`, and a v2
    one that names another pull request or issue is
    `github::record::path_mismatch`.
- `migrate [--apply true]` rewrites each `github/pull/v1` and
  `github/issue/v1` record in this board's own tree as v2, at the same
  path, and writes the record of each repository they name that the board
  lacks. Without `--apply` it writes nothing.
  - It returns `rewritten`, each record with `from`, `to` and the
    `repository` it names, at most 100 with `total` and `truncated`;
    `repositories`, the repository records it writes; `unread`, each record
    it leaves as it is with a code and why; `refused`, each v1 type it
    leaves unwritten because `unread` names one of its records or the
    record of a repository it names, including a type none of whose
    records reads; `elsewhere`, each mounted board that
    holds v1 records, with the command that migrates it there; and
    `command`, the command that writes the listing, or null.
  - With `--apply`, each type is one commit with the trailer
    `Board-Bulk: migrate github/pull/v1 to github/pull/v2` or the issue's.
    Each line expects the blob the listing read, so a record changed since
    makes that type `board::put::stale` and writes nothing for it; run it
    again. A repository both types name is written with the pull records.
    The pull records commit first, so when the issue batch is stale the
    pulls stay migrated and a second run finds only the issues. Migrate
    reads the mounted boards before it writes, so a failure there writes
    nothing.
  - A degraded v1 record, one that is not at the path its owner, repo and
    number give (`github::record::path_mismatch`), or a file at a
    repository's path that is not its record (`board::repo::invalid` or
    `board::repo::path_mismatch`) is listed in `unread`, and its type is
    not written. Remove or fix it and run migrate again.
  - A second run finds no v1 record and writes nothing. It never writes in
    a mounted board.
- `ci --change <path>` records CI on a change's head as a run of the
  change's suite. It reads the change's `head`, a full 40-hex commit, and
  `suite` in the board the command runs in, and the repository from the
  checkout's origin, which must be the repository the change's mount
  checks out (see `github::repo::differs`). A change on no mount is
  not checked. It runs `gh api` once each on the head's
  `check-runs`, `check-suites` and `status`, each with `?per_page=100`,
  under `repos/<owner>/<repo>/commits/<head>/`. GitHub answers with the
  latest check run of each name. A job that waits on another has no check
  run until it is queued, but its check suite is already there, so a suite
  that has not completed keeps the run from passing. It leaves out a
  suite that has not completed, has no check runs, belongs to an app other
  than GitHub Actions, and has an `updated_at` more than 10 minutes ago.
  An app that does not run on the repository, such as a coverage app,
  leaves its suite queued for good. A re-requested suite has a new
  `updated_at`, so its app gets another 10 minutes. A GitHub Actions suite
  always counts, since a workflow can wait longer than 10 minutes. When
  every check run
  and every check suite completed with success, skipped or neutral, at
  least one check run with success, and every commit status is success, it
  writes a `runs/run/v1` at `<suite>/runs/<stamp>-<name>-<head7>`.
  `<stamp>` is the last completion time, written `YYYYMMDDTHHMMZ`, so the
  same check runs give the same path. The run has one result per check
  run: `case` is the check's name and `outcome` is `pass` for success and
  `skipped`, with a note, for the rest. It is `full` and not `dirty`.
  `versions` maps the repository's name to the head, and `started` and
  `finished` come from the check runs. `by` is the program `board` and
  `written_by` is `github/ci`. Then it calls `changes.attach` with the run
  only, so a newer head attached meanwhile stays. It returns `run`,
  `head`, `change`, `checks` and `ignored`, the app names of the suites it
  left out. It sends nothing to GitHub, and on a refusal it writes
  nothing.
  - `github::ci::change`: the change records no full head or no suite.
    gh does not run.
  - `github::ci::failed`: a check run or check suite completed with another
    conclusion, such as failure, cancelled or timed_out, or a commit status
    is failure or error. It wins over pending.
  - `github::ci::pending`: a check run or check suite is queued or in
    progress, or a commit status is pending. When it names an app's suite
    with no check runs that has been idle for 10 minutes or less, the hint
    says the suite will be ignored once it has been idle for more than 10
    minutes, and to run the command again then.
  - `github::ci::none`: no check run concluded success, such as when there
    are none or all were skipped.
  - Each of the last three names the checks in the message and in
    `fields.checks`, and the hint says what to do next.
  - `github::gh::failed`: gh failed, GitHub answered 404, the answer cannot
    be read, or one of the three reports more than one page of 100.
  - When `changes.attach` refuses, the run is already written; the message
    gives the attach command.

### Sending actions

`push`, `pr-create`, `pr-edit`, `comment`, `issue-create`, `tag`, `release-create` and `merge` send content
from the checkout Board was started in, which Board names in
`BOARD_CALLER_DIR`. Each action works out where the content goes, sends it,
and returns `sent`, what GitHub or git returned.

- `push` resolves the branch checked out to its commit once, and pushes
  that commit to the branch of the same name on origin. It pushes no tags,
  no submodule commits and no push options, whatever git's config says.
  Then it sets the branch's upstream in git's config as
  `git push -u` does, which works in a single-branch clone too. It returns `branch`, `commits`, the commits sent, oldest
  first, and `sent`, git's line for the branch, such as
  `<sha>:refs/heads/x [new branch]`.
- `pr-create --title <t> --body <b> [--base <branch>] [--draft true] [--change <path>]`
  pushes as `push` does, then runs `gh pr create`. A gh failure after the
  push leaves the branch pushed. It writes the `github/pull/v2` record,
  and the repository's record when the board lacks it, and returns `number`
  and `path`; `sent` is the pull request's URL. It then attaches the record to a change in the board the command
  runs in, as `board changes attach --pull` does. With `--change`, it
  attaches to that change whatever its phase or mount. Without it, it
  attaches to the change at `/changes/<branch>` only when that change is on
  the checkout's mount and not done or dropped. A change that already lists
  the pull request is not written. `change` names the change it attached
  to; otherwise `change_note` says why it attached none and gives the
  attach command, which names the board with `-C` and quotes each value.
  The attach step never fails the call, since the pull request is already
  open. `--path <path>`, which every changes command takes, is read as
  `--change <path>`, with `note: github pr-create reads --path as --change`
  on stderr; a line that gives both is refused.
- `pr-edit --number <n> (--change <path> | --repo <owner>/<name>) [--title <t>] [--body <b>]`
  changes the title, the body or both through `gh api`. Board refuses a
  call with neither title nor body as `board::plugin::bad_input`.
- `comment --number <n> (--change <path> | --repo <owner>/<name>) --body <b>`
  comments on a pull request or issue.
- `pr-edit`, `comment` and `merge` name a pull request by number alone and
  send it to the checkout's repository, so each call names the repository
  it means with `--change`, `--repo` or both. A call with neither is
  refused with `github::repo::required`. With `--change`, the route
  reads the change's mount in the board the command runs in, and the
  GitHub repository of that mount's checkout; with `--repo`, it takes that
  repository; given both, they must name the same one. When the repository
  named is not the checkout's, the route refuses with
  `github::repo::differs`. Both refusals come before gh runs. A change with no mount, or on `/`, names no
  repository, so it needs `--repo`. When the mount cannot be read here, or
  its origin is not on GitHub, the call warns with
  `github::repo::unchecked` and goes on, checking `--repo` when it
  is given. `ci` always takes `--change` and refuses with `differs` in the
  same way. Owner and name are compared without regard to case, so a fork
  or a renamed repository is refused even when GitHub would redirect.
- `issue-create --title <t> --body <b>` opens an issue, writes its
  `github/issue/v2` record, and the repository's record when the board
  lacks it, and returns `number` and `path`.
- `tag --name <name> --target <sha> --message <text>` creates a new
  annotated tag through GitHub's git data API. It runs no `git push`, so
  the pre-push hook does not run, and it reads no history.
  - `--name` matches `^[0-9A-Za-z][0-9A-Za-z._+-]{0,99}$`, holds no `..`
    and does not end in `.` or `.lock`. `--target` is a full 40-hex SHA.
  - The tagger is the checkout's `git config user.name` and `user.email`.
  - First it reads `git/ref/tags/<name>`, which must be 404, and
    `compare/<default branch>...<target>`, whose status must be `behind`
    or `identical`.
  - Then it posts the tag object to `git/tags` and the ref to
    `git/refs`. GitHub refuses a ref that exists, so a tag is never moved.
    Its other refusals fail with GitHub's message.
  - It returns `name`, `target` and `object`, the tag object's SHA. `sent`
    is the tag's page. `note` gives `git fetch origin tag <name>`.
- `release-create --tag <tag> [--title <t>] --notes <markdown> [--assets <directory>]`
  publishes a release of a tag GitHub has. `--title` defaults to the tag.
  - `--assets` is relative to the directory Board was started in. Each
    entry directly inside it must be a regular file named by
    `^[0-9A-Za-z][0-9A-Za-z._+-]*$`, at most 2 GiB. It takes at most 100.
  - First it reads `git/ref/tags/<tag>` and
    `gh release view <tag> --json isDraft,assets`.
  - With no release, it runs `gh release create --verify-tag --draft`, so
    gh never creates the tag. With a draft, it resumes it, unless the
    draft holds a file `--assets` lacks.
  - It uploads every file with `gh release upload --clobber`, 600 seconds
    each, run in the `--assets` directory with the file's bare name. A
    resumed draft's file of the same name is replaced, because it may hold
    other bytes than the file in the directory.
  - It publishes with `gh release edit --draft=false` and the given
    title and notes, which replace a resumed draft's.
  - It returns `tag`, `assets` and `resumed`. `sent` is the release's page.
  - A draft left by an abandoned run is visible to the repository's
    writers. A rerun publishes it; `gh release delete <tag>` removes it.
- `merge (--change <path> | --repo <owner>/<name>) [--number <n>] [--subject <s>] [--body <b>] [--head <sha>]`
  squash-merges a pull request with `gh pr merge --squash
  --match-head-commit <sha>`, so GitHub refuses it when the pull request's
  head has moved. A left-out `--subject` is the pull request's title and
  ` (#<n>)`, a left-out `--body` its body, read with `gh api`. A left-out
  `--number` is the one pull request of the checkout's repository among
  the `github/pull/v2` records that `--change` names, read from the
  change's board, through a mount too. With `--change`, it first runs
  `changes.next` in the board the command runs in, which `-C <board>` or
  `--personal` names, and refuses unless the change is in its land phase
  with no blocking check missing, and while a run of the change has a
  stop set. The gate, the change's head and `changes.advance` all come
  from that board, opened again so it reads each mount at its pin and may
  write, even under `--checkout`. A board's own changes are at
  `/changes/<name>`, so a change in another board is merged with
  `-C <that board's directory>`, and a `--change` path under a mount, such
  as `/repos/team/changes/<name>`, is refused. From the checkout of a
  repository that another board mounts, Board runs in that board, so a
  change in the personal board then needs `--personal`. The
  head is the change's head, which must be a full 40-hex commit; a
  `--head` that differs is refused. Without `--change`, `--head` is
  required. After gh exits 0, it asks `gh api repos/<owner>/<repo>/pulls/<n>` whether it
  merged. When it did, it runs `changes.advance`, which reads the pull
  request again and moves the change to `done` because GitHub reports it
  merged, and returns the new phase as `phase`. When a merge queue only queued it, it returns `queued: true`
  and no `phase`; run `board changes advance --path <change>` in the same
  board once the queue merges it. It returns the merged commit as `head`; `sent` is the
  pull request's URL. Then it moves the mount of the merged repository: the
  change's `mount` in the change's board, or without `--change` the
  checkout's mount in the personal board. It resolves the mount with
  `refs`, splits the ref it follows into a remote of the mounted clone and
  a branch, fetches `+refs/heads/<branch>:refs/remotes/<remote>/<branch>`
  there, so the ref moves even when the clone's own refspec leaves the
  branch out, and moves the pin as `board mount update` does. It returns
  `mount` with `path`, `old`, `new` and `wrote`. When it leaves the mount
  at its pin, because the merge was queued, the mount is missing, it
  follows a local branch, or the fetch or the update failed, it returns
  `mount_warning` and also prints it. The merge still succeeds. The
  warning's `code` is `github::merge::mount`. `cause` is the code of the
  step that failed, and is absent when the only reason is a queued merge.
  A queued merge's message always says it was queued, beside any other
  reason. `command` is present only when it can run in a POSIX shell as
  it is, and every value in it that comes from a record or from git is
  single-quoted. It is `git -C <clone> fetch <remote> <refspec>
  && <board> mount update <path>`, or only the `mount update` part when
  the remote is unknown. `<board>` reaches the board that holds the mount
  from any directory: `board -C <that board's directory>` with `--change`,
  and `board --personal` without it. When no mount is known, because the
  change records none or the personal board mounts the checkout at no one
  path, there is no `command`, and the message says to run `mount update`
  with the mount's path.

The destination is `github:<owner>/<repo>` in lower case, from the URL
configured for the checkout's `origin`. It is read before any `insteadOf`
rewrite. The sending actions read every URL by one rule,
`github_repository` in `remote.rs`. The host is matched
without case, with any port, without the brackets git strips and without a
trailing dot. `github.com`, `www.github.com` and `ssh.github.com` count as
GitHub, and so does `github.com-<alias>` over ssh. An ssh host with another
name is resolved through `ssh -G`, so a `Host` alias whose `HostName` is
github.com counts too. Only a plain host name, letters, digits, `.`, `_` and
`-`, is passed to ssh. When git runs another ssh command, through
`core.sshCommand`, `GIT_SSH_COMMAND` or `GIT_SSH`, that command may resolve
hosts differently, so an ssh host that is not plainly GitHub's is
`github::remote::unknown`. A local path, a `file://` URL and
another host are not GitHub, which the sending actions refuse as
`github::remote::not_github`. A URL that could reach GitHub but names no
repository the rule reads, such as a `<transport>::<address>` remote helper,
an ssh host that `ssh -G` cannot resolve or that is not a plain name, or a
GitHub URL with no repository, is `github::remote::unknown`. A `pushurl`
or `pushInsteadOf` that makes origin push somewhere other than it fetches
is refused as `github::remote::split`. No message quotes a URL's user or
password. Run `board --personal call github.<action>` from a checkout no
board mounts.

A push sends the commits that no ref on origin reaches, as `git ls-remote
origin` lists them, so a new branch sends only what the remote lacks.

Refusals:

- Board's refusal of a step, such as a personal board that is not named,
  is `github::board::refused` with Board's code. When
  `merge` finds no change at the path in the board the command runs in,
  `fields.code` is `changes::change::not_found`. The hint names
  `board changes open` and `-C <board>`, and names `--personal` when the
  personal board holds a change at that path.
- `github::checkout::not_found`: Board was not started in a git checkout.
- `github::remote::not_github`: origin is not a GitHub URL.
- `github::remote::split`: origin pushes to a URL other than the one it
  fetches from, or to several.
- `github::checkout::detached`: `push` or `pr-create` on no branch.
- `github::push::failed`: git refused the push, such as a branch that is
  behind, or the checkout's pre-push hook refused it.
- `github::repo::required`: `pr-edit`, `comment` or `merge` was
  given neither `--change` nor `--repo`, or a change on no mount and no
  `--repo`, so Board cannot tell which repository the pull request is in.
  `fields` names the `capability` and the `change`; the hint says to pass
  `--change /changes/<name>` or `--repo <owner>/<name>`. Nothing reaches
  GitHub.
- `github::repo::differs`: `pr-edit`, `comment`, `merge` or `ci`
  was given a change whose mount checks out, or a `--repo` that names,
  another GitHub repository than the checkout Board started in, or a
  change and a `--repo` that name different repositories. `fields` names
  the `change`, the `repo`, the change's `mount`, the `checkout`'s
  repository and the `expected` one; the hint says to run the command
  again from a checkout of the expected repository, and names the mount's
  directory when it is known. Nothing reaches GitHub.
- `github::repo::unchecked`: a warning, never a refusal. The
  change's mount could not be read here, or its origin is not on GitHub,
  so the call went on, checking only `--repo` when it was given. The hint
  names the `board ls` that shows the mount and says `--repo` avoids it.
- `github::merge::change`: `merge` named a `--change` path that is not
  under `/changes/`, such as a change under a mount. The hint names the
  `-C <that board's directory>` form. gh does not run.
- `github::merge::gate`: `merge` named a change that is not in its land
  phase, whose land gate misses a blocking check, or whose run has a stop
  set. `fields.phase` names its phase, `fields.missing` the checks and
  `fields.stop` the stop; the hint gives
  each missing check's remedy. gh does not run.
- `github::merge::number`: `merge` got no `--number`, and either no
  `--change`, or a change that records no readable pull request of the
  repository, or several. `fields.pulls` lists the numbers of this
  repository's pull requests the change records. Owner and repository
  match without regard to case. gh does not run.
- `github::merge::pull`: `merge` left out `--subject` or `--body`, and
  GitHub has no pull request `--number` in the repository, or that pull
  request has no title for a left-out subject. `fields.number` names it.
  The hint says to check `--number` or to pass the text. gh does not run
  the merge.
- `github::merge::head`: `merge` has no head to match, because the change
  records none or one that is not a full 40-hex commit, or neither
  `--change` nor `--head` was given, or `--head` differs from the change's
  head. gh does not run.
- `github::merge::advance`: the pull request merged, but `changes.advance`
  refused. The message says not to merge again and names the command to
  move the change, to run in the board the merge ran in; `fields.sent` is
  the pull request's URL.
- `github::merge::unreadable`: `changes.next` answered in a shape this
  plugin does not read.
- `github::merge::mount`: a warning, never a refusal. The pull request
  merged, and the mount was left at its pin. `cause` names the code of the
  step that failed, such as `github::git::failed` or
  `board::path::not_found`, and `command`, when present, moves the mount
  by hand.
- `github::gh::failed`: gh failed. The message says
  the content may have been sent. `merge` also gives it when its `gh api`
  read of the pull request, for a left-out subject or body, fails; gh has
  sent nothing then, and the hint says to check `--number` or to pass the
  text.
- A refusal after GitHub took the content, such as a record that cannot be
  written, keeps its own code but
  starts its message by saying the content was already sent and must not be
  sent again. `fields.sent` names the pull request's, issue's or comment's
  URL, or git's line for a push. When `pr-create` fails after its push but
  before gh runs, the message says the commits were pushed but the pull
  request was not opened, and that running `pr-create` again opens it.
- `github::remote::unknown`: a URL could reach GitHub, but the plugin cannot
  tell which repository it names.
- `github::tag::exists`: GitHub has the tag, found by the read or by
  `git/refs` answering "Reference already exists".
- `github::tag::target_not_merged`: the target is not on the default
  branch. `fields.status` is GitHub's compare status.
- `github::tag::target_not_found`: GitHub has no such commit.
- `github::tag::no_tagger`: git config lacks `user.name` or `user.email`.
- `github::release::no_tag`: GitHub has no such tag.
- `github::release::exists`: the tag has a published release.
- `github::release::asset_refused`: the `--assets` directory cannot be read,
  holds something other than a regular file with a plain name, a file over
  2 GiB, or more than 100 files.
- `github::release::stray_asset`: the draft being resumed holds a file the
  `--assets` directory lacks, which publishing would release unasked.
  `fields.asset` names it.
- `github::git::failed`: another git command failed.

The sending actions receive gh's variables and `SSH_AUTH_SOCK` for git.
They pass gh's tokens, `GH_TOKEN` and `GITHUB_TOKEN`, only to gh, never to
git, its hooks or ssh, so no hook in the checkout can read them.
`GH_CONFIG_DIR` still reaches git, so `gh auth git-credential` finds gh's
stored sign-in for an HTTPS push. So git needs a stored sign-in from `gh
auth login` and `gh auth setup-git`, or an SSH remote; a token in
`GH_TOKEN` or `GITHUB_TOKEN` alone signs in gh and not git. A git command
that fails to sign in while a token variable is set, such as the `git
ls-remote` before the push or the push itself, is `github::git::failed` or
`github::push::failed` with a hint saying so. Every git and ssh command
runs through the host with a deadline, 300 seconds for git and 10 for `ssh
-G`, and its output is capped at 16 MiB. Git runs the checkout's
`pre-push` hook during the push, as it does for any push, such as the
boundary plugin's example hook.

The sending actions may run for 600 seconds. `release-create` may run for
3,600.

Owner and repository are stored in lower case, in the path and in
`repository`, because GitHub matches them without case. The record keeps
the path it was asked under, which differs from where GitHub answers after
a repository is renamed or an issue transferred; GitHub redirects the
derived page there.

`ref` declares `GH_TOKEN`, `GITHUB_TOKEN` and `GH_CONFIG_DIR` as its `env`,
so gh sees them when Board has them, with the variables any plugin's process
sees.

## Pushes and writes made without Board

The plugin checks nothing it sends. The boundary plugin ships an example
git pre-push hook and gh wrapper that check what a push or a gh write
sends, which the owner installs (plugins/boundary/SKILL.md). GitHub's own
controls, such as branch protection and push rules, stay in place behind
them.

## Layout

The plugin is built into Board as the crate `crates/board-plugin-github`.
Each capability is listed once in `CAPABILITIES` in `lib.rs`. `ref` is in
`reference.rs` and the sending actions in `send.rs`. Every call to GitHub
goes through `gh.rs`, every git command through `git.rs`, and the URL rule
is in `remote.rs`. `objects.rs` holds the record kinds,
their paths and their writing, and `records.rs` the record types.

## Installing

It is built into Board. `board plugin enable github` writes the schemas to
`.board/types/github/` and names the plugin in `.board/board.json`. An
older install at
`${XDG_DATA_HOME:-$HOME/.local/share}/board/plugins/github` makes `call` and
`plugin enable` fail with `board::plugin::duplicate`. Remove it; it is
usually a symlink to a checkout, so remove the link, not the checkout.

## Developing

The shipped schemas are generated from `src/records.rs`, and the files under
the crate's `types/` keep the bytes the Python plugin shipped. A test checks
that they match; `SNAPSHOTS=overwrite` rewrites them. The URL rule and the
parsing of git's output are tested in the crate. The tests of the plugin
through the binary are in `crates/board-cli/src/tests/built_in/github.rs`
and the files beside it. They put a stub gh first on the PATH the plugin's
process sees, so no test reaches GitHub. The sending actions' tests run
against a temporary personal board named in a temporary known boards file.
Their checkout's origin names GitHub, and its git config sends every fetch
and push to a local bare repository instead.
