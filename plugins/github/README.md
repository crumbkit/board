# github

A Board plugin that records GitHub pull requests and issues as typed records,
so other records can reference them, and sends content to GitHub only after
the boundary plugin passes it. SKILL.md holds the procedure.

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
  so `board refs`, `board check` and `share.to` follow it.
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
`BOARD_CALLER_DIR`. Each action works out where the content goes, collects
it as named parts, and calls `boundary.check` in the personal board on them
as the action `github.<name>`. It sends only when the check passes. Then it
records what GitHub returned with `boundary.record`, and returns `digest`, `crossing`, `note` and `sent`, the
result it recorded.

- `push` resolves the branch checked out to its commit once, before the
  check, and pushes that commit to the branch of the same name on origin, so
  a commit made during the check is not sent. It pushes no tags, no submodule
  commits and no push options, whatever git's config says. It records git's
  line on the crossing, then sets the branch's upstream in git's config as
  `git push -u` does, which works in a single-branch clone too. It returns `branch`, `commits`, the commits sent, oldest
  first, and `sent`, git's line for the branch, such as
  `<sha>:refs/heads/x [new branch]`.
- `pr-create --title <t> --body <b> [--base <branch>] [--draft true] [--change <path>]`
  pushes as `push` does, then runs `gh pr create`. One check covers the
  commits, title and body. It records git's line on the crossing as soon as
  the push lands, so a gh failure after it still leaves the push recorded.
  It writes the `github/pull/v2` record, and the repository's record when
  the board lacks it, and returns `number` and `path`;
  `sent` is the pull request's URL, which replaces git's line on the
  crossing. It then attaches the record to a change in the board the command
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
  `github::repo::differs`. Both refusals come before the boundary
  check and before gh runs. A change with no mount, or on `/`, names no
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
  - Before the check, it reads `git/ref/tags/<name>`, which must be 404,
    and `compare/<default branch>...<target>`, whose status must be
    `behind` or `identical`.
  - After the check, it posts the tag object to `git/tags` and the ref to
    `git/refs`. GitHub refuses a ref that exists, so a tag is never moved.
    Its other refusals fail with GitHub's message.
  - It returns `name`, `target` and `object`, the tag object's SHA. `sent`
    is the tag's page. `note` gives `git fetch origin tag <name>`.
- `release-create --tag <tag> [--title <t>] --notes <markdown> [--assets <directory>]`
  publishes a release of a tag GitHub has. `--title` defaults to the tag.
  - `--assets` is relative to the directory Board was started in. Each
    entry directly inside it must be a regular file named by
    `^[0-9A-Za-z][0-9A-Za-z._+-]*$`, at most 2 GiB. It takes at most 100.
  - Before the check, it reads `git/ref/tags/<tag>` and
    `gh release view <tag> --json isDraft,assets`.
  - With no release, it runs `gh release create --verify-tag --draft`, so
    gh never creates the tag. With a draft, it resumes it, unless the
    draft holds a file `--assets` lacks.
  - It uploads every file with `gh release upload --clobber`, 600 seconds
    each, run in the `--assets` directory with the file's bare name. A
    resumed draft's file of the same name is replaced, because it may hold
    other bytes than the file in the directory.
  - It publishes with `gh release edit --draft=false` and the checked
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
  write, even under `--checkout`; the boundary check and the crossing
  stay in the personal board. A board's own changes are at
  `/changes/<name>`, so a change in another board is merged with
  `-C <that board's directory>`, and a `--change` path under a mount, such
  as `/repos/team/changes/<name>`, is refused. From the checkout of a
  repository that another board mounts, Board runs in that board, so a
  change in the personal board then needs `--personal`. The
  head is the change's head, which must be a full 40-hex commit; a
  `--head` that differs is refused. Without `--change`, `--head` is
  required. After gh exits 0, it records the pull request's URL on the
  crossing and asks `gh api repos/<owner>/<repo>/pulls/<n>` whether it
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
rewrite. The sending actions, the pre-push hook and `covers` read every URL
by one rule, `github_repository` in `remote.rs`. The host is matched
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
GitHub URL with no repository, is `github::remote::unknown`. `insteadOf` moves fetch and push alike, so
the commits checked are still those the push sends. A `pushurl` or
`pushInsteadOf` that makes origin push somewhere other than it fetches is
refused as `github::remote::split`. No message quotes a URL's user or
password. The check names `from`, the checkout's mount
in the personal board: the one place where a mount of the personal board
holds the checkout's repository. A checkout the personal board does not
mount, or mounts more than once, is checked without `from`, so every
boundary on the destination applies. Run
`board --personal call github.<action>` from a checkout no board mounts.

The parts, which a boundary's `checks` name by glob:

| Part | Actions | Text |
| --- | --- | --- |
| `push.branch` | `push`, `pr-create` | The branch's name. |
| `commit.<sha>.message` | `push`, `pr-create` | The commit's message. |
| `commit.<sha>.author_name` | `push`, `pr-create` | The author's name. |
| `commit.<sha>.author_email` | `push`, `pr-create` | The author's email. |
| `commit.<sha>.committer_name` | `push`, `pr-create` | The committer's name. |
| `commit.<sha>.committer_email` | `push`, `pr-create` | The committer's email. |
| `commit.<sha>.headers` | `push`, `pr-create` | The commit object's header lines other than `tree`, `parent`, `author` and `committer`, such as `encoding` or a merged signed tag's `mergetag`; empty when there are none. |
| `commit.<sha>.diff` | `push`, `pr-create` | The commit's patch against its first parent, as text: no textconv, external diff or `-diff` attribute hides a file's bytes, and file names are not quoted. A text file's bytes, a carriage return included, are those sent. A file git counts as binary is left out, unread, only when its extension, compared without regard to ASCII case, is one of `woff2`, `woff`, `ttf`, `otf`, `png`, `jpg`, `gif`, `ico` or `webp`, since a font's or an image's compressed bytes match text rules by chance. Every other binary file, such as a database, a PDF or an archive, is read whole and stays in, each byte that is not UTF-8 replaced by U+FFFD. A text file named like a font or an image stays in unless a gitattributes line, such as `*.png binary` in `.gitattributes` or `.git/info/attributes`, marks it binary, because git's numstat decides what counts as binary and honours those attributes. A patch longer than 16 MiB, the most the plugin reads from git, is `github::push::too_large`. A rename counts as a deletion and an addition, each judged alone. |
| `commit.<sha>.binary` | `push`, `pr-create` | The paths git counts as binary, one per line, so a boundary can refuse them by name; empty when there are none. |
| `commit.<sha>.skipped` | `push`, `pr-create` | The binary font and image files left out of the diff, one per line; empty when there are none. These files are not scanned: no rule checks their bytes, so text inside one goes unchecked. A rule can refuse one by path here. |
| `pr.title`, `pr.body` | `pr-create`, `pr-edit` | The pull request's title and body. `pr-edit` sends only those given. |
| `comment.body` | `comment` | The comment. |
| `issue.title`, `issue.body` | `issue-create` | The issue's title and body. |
| `pr.merge.subject`, `pr.merge.body` | `merge` | The squash commit's subject and body. |
| `tag.name`, `tag.message` | `tag` | The tag's name and message. |
| `tag.tagger_name`, `tag.tagger_email` | `tag` | The tagger, from the checkout's git config. |
| `tag.target` | `tag` | The SHA of the commit tagged. |
| `release.tag`, `release.title`, `release.notes` | `release-create` | The tag, the title and the notes. |
| `release.assets` | `release-create` | The asset file names, one per line, sorted. The boundary checks names only, not bytes. |

`<sha>` is the commit's first 12 hex digits, so `commit.*.message` names
every commit's message. A push sends the commits that no ref on origin
reaches, as `git ls-remote origin` lists them, so a new branch sends only
what the remote lacks.

Refusals:

- The boundary's refusal is `github::boundary::refused`. Board requires a
  plugin's codes to start with its own name, so `fields.code` holds the
  boundary's code, such as `boundary::check::failed`. The message is the
  boundary's, followed by its `Next:` step, which is also the hint. The
  other fields are the boundary's own, unchanged: `failures`, `digest`,
  `crossing` and, when the call passed `--ask_owner true`, `effect`; without
  it no request is filed. `push`, `pr-create`, `pr-edit`, `comment`,
  `issue-create`, `tag` and `release-create` take `ask_owner`; `merge` and the hook never ask. A code the
  boundary's refusal carried, such as `rules::rule::not_found` inside
  `boundary::board::refused`, is in `cause`. Nothing is sent.
- Any other refusal of the check, such as boundary not being enabled in the
  personal board, is `github::board::refused` with Board's code. When
  `merge` finds no change at the path in the board the command runs in,
  `fields.code` is `changes::change::not_found`. The hint names
  `board changes open` and `-C <board>`, and names `--personal` when the
  personal board holds a change at that path.
- `github::checkout::not_found`: Board was not started in a git checkout.
- `github::remote::not_github`: origin is not a GitHub URL.
- `github::remote::split`: origin pushes to a URL other than the one it
  fetches from, or to several.
- `github::checkout::detached`: `push` or `pr-create` on no branch.
- `github::push::lfs`: a commit changes a file whose `filter` attribute is
  `lfs`. Git LFS's `pre-push` hook uploads such a file's bytes, which the
  boundary cannot see, so nothing is pushed. The fields name the commit and
  paths.
- `github::push::too_large`: a commit's diff is larger than 16 MiB, the
  most of it the plugin reads from git, so the boundary cannot check it
  whole and nothing is pushed. The fields name the commit and the limit in
  bytes. Split the commit, remembering that an edited binary file's diff
  holds its old and new bytes, or keep the large file out of the
  repository.
- `github::push::failed`: git refused the push, such as a branch that is
  behind. The crossing passed and keeps no result.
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
- `github::boundary::unreadable`: the boundary answered in a shape this
  plugin does not read, which happens only when the two come from
  different Board builds.
- `github::gh::failed`: gh failed after the check passed. The message says
  the content may have been sent. `merge` also gives it when its `gh api`
  read of the pull request, for a left-out subject or body, fails; gh has
  sent nothing then, and the hint says to check `--number` or to pass the
  text.
- A refusal after GitHub took the content, such as a record that cannot be
  written or a crossing that cannot take its result, keeps its own code but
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
  `--assets` directory lacks, which the boundary never checked.
  `fields.asset` names it.
- `github::push::not_commit`: the pre-push hook found a ref whose object is a
  tree or a blob, which it cannot check as commits.
- `github::git::not_utf8`: a commit changes a file git counts as text whose
  bytes are not UTF-8, or a commit message, name or tag git prints for a
  part is not UTF-8. The boundary checks text, so it could not check the
  bytes sent, and nothing is pushed. The fields name the commit, or the git
  command.
- `github::git::failed`: another git command failed.
- `github::hook::exists`: `install-hook` found a different `pre-push` hook,
  which its command would replace.
- `github::hook::shared`: `core.hooksPath` comes from the global or system
  git config, so the hook would serve every repository.

The sending actions receive gh's variables, `SSH_AUTH_SOCK` for git and the
variables the boundary's judged rules read. They pass the model credentials,
`ANTHROPIC_API_KEY` and `CLAUDE_CODE_OAUTH_TOKEN`, only to the boundary's
check, never to git, its hooks, ssh or gh. They pass gh's tokens, `GH_TOKEN`
and `GITHUB_TOKEN`, only to gh, never to git, its hooks or ssh, so no hook
in the checkout can read them. `GH_CONFIG_DIR` still reaches git, so
`gh auth git-credential` finds gh's stored sign-in for an HTTPS push. So
git needs a stored sign-in from `gh auth login` and `gh auth setup-git`, or
an SSH remote; a token in `GH_TOKEN` or `GITHUB_TOKEN` alone signs in gh
and not git. A git command that fails to sign in while a token variable is
set, such as the `git ls-remote` before the check or the push itself, is
`github::git::failed` or `github::push::failed` with a hint saying so. The
pre-push capability is not given the tokens, so in the hook any git
command that fails to sign in carries the hint. Every git and ssh command
runs through the host with a deadline, 300 seconds for git and 10 for `ssh -G`,
and its output is capped at 16 MiB, so a commit whose diff is larger fails
with `github::push::too_large` and any other larger output with
`github::git::failed`.
Git runs the checkout's `pre-push` hook during the push, as it does for any
push. The plugin does not check what a hook sends. When the hook is this
plugin's own, it reuses the check the action passed, as below.

The sending actions may run for 2,400 seconds, since the check alone may take 1,800. `release-create` may run for 3,600.

Owner and repository are stored in lower case, in the path and in
`repository`, because GitHub matches them without case. The record keeps
the path it was asked under, which differs from where GitHub answers after
a repository is renamed or an issue transferred; GitHub redirects the
derived page there.

`ref` declares `GH_TOKEN`, `GITHUB_TOKEN` and `GH_CONFIG_DIR` as its `env`,
so gh sees them when Board has them, with the variables any plugin's process
sees.

## Pushes and writes made without Board

The sending actions check only what goes through them. Two layers catch a
push or write made another way. GitHub's own controls, such as branch
protection and push rules, stay in place behind both, as the last layer.

### The git pre-push hook

`install-hook` writes nothing, since Board has no path that writes a file
outside a board's tree. It returns `path`, where the hook goes in the
checkout Board was started in, in the directory `git rev-parse --git-path
hooks` names, so it honours a `core.hooksPath` the repository sets and serves
every worktree of the repository; `current`, true when the same hook is
already there; and `command`, the shell command that makes that directory,
writes the hook there, its text in a here-document, and makes it
executable. A hook whose marker line says this plugin installed it is
replaced by the command. Any other hook at that path is
`github::hook::exists`. A `core.hooksPath` from the global or system git
config would serve every repository on the machine, so it is
`github::hook::shared`.

Before each push, git runs the hook. The hook first runs
`board --json --personal refs /`. When the `code` field of Board's failure
document is `board::config::not_found`, no config names a personal board,
so there is no boundary at all, and the push goes. That output holds nothing
of the push, so no text in a commit can match it. Otherwise the hook runs
`board --personal github pre-push` with the remote and the refs git
gives it, and the URL git pushes to in `BOARD_GITHUB_PUSH_URL`, so the URL
and any password in it stay off the command line.

For each ref, `pre-push` builds the parts `push` builds. `push.branch` is the
remote ref without `refs/heads/`, so a tag is `refs/tags/<name>`. The commits
are those no ref at the URL git pushes to reaches, so a push URL unlike the
fetch URL is compared with what the push URL holds. The hook lists that
URL's refs once per push, however many refs it pushes. An annotated tag adds
`tag.<sha>.message`, `tag.<sha>.tagger_name`, `tag.<sha>.tagger_email` and
`tag.<sha>.headers` for each tag down to the commit, with `<sha>` the tag
object's first 12 hex digits. `headers` holds the tag's header lines other
than `object`, `type` and `tagger`, so it holds the tag's own name, which can
differ from the ref it is pushed to, and the name of a tag nested in another.
A ref whose object is a tree or a blob is `github::push::not_commit`.
A ref git deletes sends nothing and is not checked. It runs `boundary.check`
on the parts as the action `github.push`. A push made by `push` or
`pr-create` has already passed the boundary, so the action hands the hook
that check in `BOARD_GITHUB_PASSED`: the crossing's digest, its action, and
the parts it checked beyond the ref's, the pull request's title and body.
The hook reuses that check only when all of these hold:

- the action is `github.push` or `github.pr-create`;
- the handed parts are only those the action adds, `pr.title` and
  `pr.body` for `pr-create` and none for `push`, and none replaces a part
  the hook built from the ref;
- `boundary.verify` finds a passing crossing of that digest for the ref's
  parts with the handed ones;
- every boundary that `boundary.covers` names for `github.push` to that
  destination, from the hook's own checkout, is among the boundaries that
  crossing was checked against.

Otherwise the hook runs `boundary.check` on the ref's parts. A handed value
stands for a check that applied every boundary this push meets to exactly
the content it sends, under the rules in force when that check ran. The
hook then asks no agent again, even when `BOARD_RULES_AGENT` names no
`--model` and the hook, like every git hook, runs without the model
credentials. A raw `git push` hands nothing and is checked. It returns
`checked`, each ref's `ref`, `to`, `digest` and `note`.

The destinations are every GitHub repository among the URL git pushes to
and the remote's configured push URLs, else its URLs, so a push rewritten to
a local path, as in the tests, is still checked against the repository the
person wrote. A URL that is `github::remote::unknown` refuses the push. A push
to no GitHub repository is not checked.

The hook refuses the push whenever the check fails or cannot run, with
Board's message, which ends with the boundary's `Next:` step when it gives
one. It refuses
when board is not on PATH, and when the boundary plugin is not enabled,
because it cannot then tell whether a boundary covers the push. A push no
boundary covers passes the check with a `note` and goes.

The hook guards against mistakes, not against an agent that sets out to
get round it. `github.push` and `pr-create` check again on every run, so
only a raw `git push` meets these ways round the hook, which is why
GitHub's controls stay:

- `git push --no-verify`, `git -c core.hooksPath=<elsewhere> push` and an
  alias that sets it.
- Submodule commits that `push.recurseSubmodules` pushes through the
  submodule's own hooks directory, where no hook is installed.
- A hand-set `BOARD_GITHUB_PASSED` that replays an earlier passing check
  of the same content. `boundary.verify` compares only the boundaries'
  paths, so the replay passes after a rule's checker, a pattern file or a
  boundary's checks has been tightened, at any time after that check ran.
- Pointing Board's config at an empty board, or at none: the hook lets the
  push go on `board::config::not_found`.

### The Claude Code mod

The mod in `claude-code/`, `board-github`, adds a hook on Bash calls. It
refuses `git push`, `gh pr create`, `gh release create`, `gh pr edit`, `gh pr comment`,
`gh issue create`, `gh issue comment` and `gh api` calls that write to a
repository, when a boundary in the personal board covers the destination.
It also refuses these commands when they carry text by flag, with no
matching action: `gh pr review`, `gh pr merge`, `gh pr close`,
`gh pr reopen`, `gh issue close`, `gh issue reopen`, `gh issue edit`,
`gh release edit` and `gh repo edit`. The check of the checkout does not
read other gh commands, such as `gh repo create --push`, `gh gist create`
or `gh workflow run`; in a checkout a boundary covers, they are refused as
below.
The refusal names the github action that sends the same content, with the
title, body, base and number the command gave, such as
`Next: run \`board github pr-create --title "Add a gear" --body "..."\``.
The mod checks a gh write in two steps.

- Everywhere, it checks each write as it did before this change: against
  the repository `-R`, `--repo` or a `gh api repos/<owner>/<name>/...` path
  names, else against the checkout. In a checkout no boundary covers, and
  when board is missing or fails, this is the only check.
- In a checkout a boundary covers, a gh write must also name its
  repository in one place, in a form on this allow-list, and the mod
  checks it against that repository:
  - `-R <owner>/<name>` or `--repo <owner>/<name>`, including
    `--repo=<owner>/<name>`;
  - a `https://github.com/<owner>/<name>/pull/<n>` or `/issues/<n>` URL,
    with no userinfo, port, `www.` or other host, and nothing after the
    number. A command that takes several issues or pull requests, such as
    `gh issue edit 5 6`, names its repository only when every one is a
    number, or every one is such a URL of one repository and no `-R` or
    `GH_REPO=` is given, since gh uses the repository of a URL among them
    in place of `-R`;
  - `GH_REPO=<owner>/<name>` as an assignment before `gh`;
  - for `gh api`, a literal `repos/<owner>/<name>/...` path, or a quoted
    `'repos/{owner}/{repo}/...'` with `GH_REPO=` before it, and no
    `--hostname`. Either path holds no `.` or `..` segment and no `%`;
  - for `gh repo edit`, which takes no `-R`, `<owner>/<name>` as its
    argument.

  In a covered checkout, a Bash command that holds a gh word is read only
  when gh appears in it only as the first word of plain gh commands and in
  their arguments. A gh word is `gh` with no letter, digit, `_` or `-` on
  either side, found after quotes, backslashes, braces and line
  continuations are removed from each word, so `'g'h`, `g""h`, `\gh`,
  `g\h`, `{gh,}`, `!gh` and a gh inside any quoted string count, and
  `gh-pages` and `ghost` do not. The first word of a plain gh command is
  typed as `gh` or as a plain path ending in `/gh`, such as
  `/opt/homebrew/bin/gh`; a line continuation inside it, as in `g\`
  followed by a new line and `h`, counts as plain. The whole command must
  be one simple command, or simple commands joined by `&&`, `;`, `|` or
  line ends, with every word plain, single-quoted or double-quoted. A pipe
  does not change the words gh gets, so `gh pr view 5 | head` is read like
  `gh pr view 5`, and `&&` or `|` may end a line. A gh command may hold no
  `$`, in double quotes or outside them, no brace, no glob character (`*`,
  `?` or `[`), no leading `~` or `=`, and no redirection, except that a
  gh read may end with `2>/dev/null`, `2>&1` or both, and an assignment
  before it may not mention gh. A gh write may have no redirection. No command in the text may use
  `||`, `&`, `|&`, `&>`, a subshell, `$(...)`, a backtick, `$'...'` or
  `$"..."` quoting, a here-document, process substitution, arithmetic, or
  a shell keyword such as `if`, `then` or `{`. A command that is not gh
  may hold `$NAME`, `${NAME}`, a glob, a leading `~` and a redirection to
  a file, but no gh word, quoted or not: `git commit -m "use gh"`,
  `echo 'gh ...' | sh`, `trap 'gh ...' EXIT` and
  `git -c alias.p='!gh ...' p` are all refused. After a `cd` whose target
  the mod cannot confirm, a gh write is refused in place of being checked
  against the wrong checkout; a read still runs. That covers a `cd` whose
  directory the mod cannot read, such as `cd ~/x` or `cd "$D"`, `cd -`,
  `cd` with no directory, a `cd` with an option such as `cd -P`, and a
  `cd` to a directory the covers check cannot enter, such as
  `cd /nope; gh ...`, after which the shell stays where it was. A `cd` in
  a pipeline moves nothing after it.

  Every other command with a gh word is refused with
  `github::repo::required`, and the refusal suggests a plain
  `gh ... -R <owner>/<name>` command or the `board call github.` action.
  So `gh issue comment 5 -R <owner>/<name> -b "$X"`, `echo gh` and a
  `gh pr create` whose body comes from `$(cat <<'EOF' ...)` are refused in
  a covered checkout, and the refusal says to put the text in a file and
  pass it with `--body-file <file>`. A `git commit` whose message mentions
  gh is refused too, and the refusal says to write the message to a file
  and run `git commit -F <file>`.

  The mod reads a repository only when every word of the command is one it
  understands: each flag is one gh 2.103.0 lists for that command, no `--`
  ends the options, no
  `GH_HOST=` stands before `gh`, and `<owner>/<name>` is a plain owner and
  name, whose name is not `.` or `..`. Any other gh write is refused there with `github::repo::required`
  (decision /projects/board/decisions/20261204T1706Z-ce5d). That includes a
  write that names no repository, such as `gh pr edit 12`, a `gh api` write
  to any other path, such as `https://api.github.com/...` or
  `repositories/<id>/...`, and a `gh api graphql` call whose query says
  `mutation`, is read from a file with `@` or `--input`, or is expanded by
  the shell, since a mutation names its repository by node id. A graphql
  query with no mutation is a read.

  The mod reads gh's aliases `new` for `create`, `-R` or `--repo` placed
  before the verb, as in `gh pr -R <owner>/<name> comment 5`, and bundled
  short flags, as in `-cb x`. A gh command it does not know is refused
  there too: a first word outside gh's built-in commands, which is a user
  alias or an extension that gh expands into a command the mod cannot see,
  an unknown verb or built-in alias, an expanded group or verb, or another
  flag before the verb. It knows the commands it reads above,
  reads such as `gh pr view`, `gh pr checks` and `gh run list`, and
  `gh run rerun`, `gh run cancel` and `gh pr ready`, which send no
  content. A help call is not a read: `gh` alone, a built-in group with
  no verb such as `gh pr`, and any command with `--help` or `-h`, such as
  `gh workflow run --help`, are refused there like any other command the
  allow-list does not read, since gh takes a help word after a flag that
  wants a value as that value and then runs the command. Read help from a
  checkout no boundary covers. A known read, such as `gh pr view --help`,
  stays a read. `gh --version` is a read only alone: gh strips the root
  flag `--version` before it finds the command, so `gh --version <alias>`
  runs the alias, and is refused like it.

  A command that writes only some content, such as `gh pr merge`,
  `gh release edit` or `gh repo edit`, counts as a write when any flag on
  it is outside its list of flags that carry no free text: switches,
  enums, and names of things that must exist, such as a label. The
  relationship flags that take an issue number or URL count as writes:
  issue edit's, such as `--parent` and `--add-sub-issue`, issue create's
  `--parent`, `--blocked-by` and `--blocking`, and issue close's
  `--duplicate-of`. A flag naming an issue by URL names that issue's
  repository too, which is checked as a second write; a URL off the
  allow-list, a value the shell expands, or a value with a comma, which gh
  splits into several issues, is refused as required. So
  `gh repo edit --add-topic`, `gh release edit --tag` and
  `gh pr merge -A <email>` must name their repository, and a flag gh adds
  later counts as a write.

  The refusal suggests `-R <owner>/<name>`, or for `gh api` a literal
  `repos/<owner>/<name>/...` path, since the check of the checkout refuses
  the other forms in a covered checkout, and names the board command. For
  a gh command the mod does not know, it says to run it from a checkout no
  boundary covers or to ask the owner.

GH_REPO and GH_HOST are read only as assignments before `gh`. The words
inside a quoted title or body mean nothing, and an `export GH_REPO=...`
earlier in the command is not read, so such a write names no repository.
A push of a tag, by `--tags`, `--follow-tags`, `tag <name>` or a
`refs/tags/` refspec, names `tag`. A push that deletes, by `--delete`, `-d`
or a refspec starting with `:`, is refused as a push, and the refusal says
Board never deletes tags or branches. A `gh api` POST to
`repos/<o>/<r>/releases` names `release-create`.
The command name is the constant `BOARD_COMMAND` in `claude-code/hooks/command.ts`.

Apart from a gh write it cannot read in a checkout a boundary covers, the
mod refuses only when it is sure. It must
be sure the command writes to GitHub, and sure a boundary covers that
destination for that action. Whenever it cannot tell, the call runs and
the mod says nothing. It cannot
tell when board is missing or fails, when the personal board cannot be read,
when the command does not parse, such as an unclosed quote, or when a
directory or remote the command names is expanded by the shell, such as
`cd "$DIR"`, or another git directory such as `--git-dir` or `GIT_DIR`. A
wrong refusal costs the agent a working command and teaches it to route
around the mod, so the mod leans towards letting a call run. A missed push
still meets the pre-push hook where it is installed, and GitHub's controls.
Missed pull request, issue or comment text has no later check.

How it reads a command:

- It reads only the text. A command that names neither `git` nor `gh` runs
  with nothing read. A read, such as `gh pr view` or a `gh api` call with no
  method and no fields, runs with nothing read either.
- It splits the text at `;`, `&&`, `||`, `|`, `&`, parentheses and line ends,
  skips here-document bodies, and drops redirections, leading variable
  assignments and `env`, `command`, `exec`, `time` and `nohup`. `cd` and
  `git -C` move the commands after them, up to the end of a subshell they
  are in, and the refusal names the same directory. A here-document inside
  `$(...)` is literal text, so a quote in it opens nothing. A command inside
  `$(...)` is not read.
- gh flags are read as each command takes them: `gh api` takes a field after
  `-f`, and a short flag's value may be joined to it, as in `-XPOST`.
- For each write, it runs `board --json --personal call github.covers` in
  the directory, with the action and the repository `--repo` or a `gh api`
  path names, or the remote a `git push` names. `covers` finds the
  destinations by the URL rule above, else from the branch's push remote,
  else origin. A push goes to the remote's push URLs, else its URLs, and a gh
  write to the remote's URLs, since gh reads the fetch URL. It asks
  `boundary.covers` with the checkout's mount, as the sending actions do. A
  `--repo` on a host other than github.com is not read by this check. gh
  may pick another repository, such as a fork's parent, and the mod does
  not follow it. For a gh write it also asks `covers` about the checkout,
  and in a covered checkout checks the write by the allow-list above.
- `covers` reads the git config and board mount of the directory the
  command names before the person approves the command. No git hook runs.
- The run stops after 5 seconds, and the call then runs.

In a checkout no boundary covers, and when board fails, the mod reads a
command as it did before the allow-list, so a gh write in these runs
unchecked or is checked against the wrong repository. In a covered
checkout, each of them is refused as required by the shell rule above.

- gh behind a shell keyword such as `if`, `then`, `while`, `!` or `{`,
  behind a wrapper other than `env`, `command`, `exec`, `time` and `nohup`
  (such as `xargs` or `sudo`), or called by an absolute path such as
  `/usr/local/bin/gh`.
- A gh alias, which gh expands after the mod has read the text.
- A word in ANSI-C quoting (`$'...'`), or a quote in a comment inside
  `$(...)`, which leave the command unparsed.
- A here-document tag with a backslash or a quote inside it, such as
  `<<\EOF` or `<<E"OF"`, and a `<<` inside `((...))`, which the reader
  takes as a here-document that runs to the end of the text and hides
  the lines after it.
- Brace expansion, such as `-b {x,-Re/f}`, `"$@"` and `"${a[@]}"`, which
  become several words, and `&>` and process substitution such as
  `x<(true)`, after which the reader drops the words that follow. Each
  can add a second `-R` that gh obeys.

The mod catches an agent that names the wrong repository by mistake. It
does not stop an agent that hides gh on purpose.
In any checkout, gh spelled through a construct no agent writes by
accident is a limit: quoting or escaping inside the name, such as
`g$'h'` or `$'\x67h'`, a glob, such as `g(h)` or `g[h]`, braces, a
name built from variables, such as `G=g; H=h; $G$H`, a command in
`bash -c` or `eval` whose gh word is built from parts, a script, a shell
function or a shell alias that calls gh, and a link to gh under another
name. Some of these, such as `'g'h`, `{gh,}` or `/opt/homebrew/bin/g[h]`
as the first word, happen to be refused, but the mod does not promise to
catch any of them. Also not read in any checkout:

- A default host set in gh's own config, or GH_HOST or GH_REPO set by
  `export` or in the environment: the mod reads only assignments before
  `gh`, so a write it reads as going to a repository on github.com may go
  to another host, and a write that names no repository may go to the
  repository GH_REPO names.

The mod also reads each Agent call's prompt, so a lead learns before a
builder starts that a command in its brief would be refused. It reads each
fenced block and inline code span of the prompt as a command, by the rules
above, and asks `covers` about each write. Prose outside code is not read.
For each covered write it adds `github::brief::covered:` and the refusal
the Bash hook would give, and the `github::repo::required` refusal for
each gh write in a covered checkout that the allow-list does not read. It never refuses the Agent call: it appends the
advice to the builder's prompt and adds it to the lead's tool result. When
`covers` fails, the call runs untouched.

`covers --action <action> [--remote <remote>] [--repo <owner>/<repo>]`
returns `covered`, each destination a boundary covers, with `to` and
`boundaries`. The action is `push`, `pr-create`, `pr-edit`, `comment`,
`issue-create`, `tag`, `release-create`, or `api` for a gh write Board has no action for, which a
boundary matches as `github.api`; any other is refused as bad input. It
checks nothing and writes nothing.

Install it with `claude plugin install board-github@board`, after
`claude plugin marketplace add crumbkit/board`. `claude plugin test
plugins/github/claude-code` runs its tests, which stand in for board and git.

## Layout

The plugin is built into Board as the crate `crates/board-plugin-github`.
Each capability is listed once in `CAPABILITIES` in `lib.rs`. `ref` is in
`reference.rs`, the sending actions in `send.rs`, and `install-hook`,
`pre-push` and `covers` in `hook.rs`. Every call to GitHub goes through
`gh.rs`, every git command through `git.rs`, the parts a push sends are
built in `parts.rs`, the URL rule is in `remote.rs`, and every call to the
boundary goes through `crossing.rs`. `objects.rs` holds the record kinds,
their paths and their writing, and `records.rs` the record types.

## Installing

It is built into Board. `board plugin enable github` writes the schemas to
`.board/types/github/` and names the plugin in `.board/board.json`. The
sending actions need the boundary and rules plugins enabled in the
personal board. An older install at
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
against a temporary personal board named in a temporary known boards file,
with boundary and rules enabled. Their checkout's origin names GitHub,
and its git config sends every fetch and push to a local bare repository
instead. The hook tests install the hook with the command `install-hook`
prints and push with git, which runs the `board` cargo built.

`github.push` and `github.pr-create` report the files left out of the diffs as
`binary_skipped`, a list of `{commit, path}`. A refusal carries the same list
in its fields, and the pre-push hook prints one warning line per file on
stderr.
