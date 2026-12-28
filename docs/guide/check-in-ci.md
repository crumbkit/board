# Check decisions on every pull request

`board check` exits 1 when a record refers to something that is not there,
so it works as a CI gate. This page sets it up for a repository that keeps
its decisions in its own tree: a pull request that deletes or moves a file a
decision names fails, and the log names the decision and the file.

The workflow below runs on GitHub Actions. It installs pinned releases of
Board and gitleaks, checks each archive's SHA-256, and runs
`board check /decisions`.

## Set up the board

Run these once from the repository's root, on a machine where Board is
installed. `board init` writes `.board/board.json`, which makes the
repository a board, and `board plugin enable plans` commits it with the
schemas of the plans plugin, which records decisions:

```sh
board init
board plugin enable plans
```

Record a decision whose `--refs` names a file the repository holds, from its
root, and check it. `plans decide` commits the decision under `decisions/`
and prints its path:

```sh
board plans decide --refs /src/pay.rs --decision 'Every payment goes through src/pay.rs.' --why 'One file to audit.' --person "$(git config user.email)"
board check /decisions
```

`board check /decisions` prints `1 entry checked, 0 degraded`. Push these
commits with the workflow below.

## Add the workflow

Copy this to `.github/workflows/board-check.yml`:

```yaml
name: Board check

on:
  pull_request:

permissions:
  contents: read

jobs:
  check:
    runs-on: ubuntu-latest
    env:
      BOARD_VERSION: 0.6.0
      BOARD_SHA256: 2144327a27743e9ec845988a92a8a048af586302c032884ee4bfb35dbce91d41
      GITLEAKS_VERSION: 8.30.1
      GITLEAKS_SHA256: 551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb
    steps:
      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262 # v4.4.0
        with:
          persist-credentials: false
      - name: Install Board
        run: |
          file="board-${BOARD_VERSION}-x86_64-unknown-linux-gnu.tar.gz"
          curl -fsSLO "https://github.com/crumbkit/board/releases/download/v${BOARD_VERSION}/${file}"
          echo "${BOARD_SHA256}  ${file}" | sha256sum -c -
          mkdir -p "$HOME/.local/bin"
          tar -xzf "$file" -C "$HOME/.local/bin" board
          echo "$HOME/.local/bin" >> "$GITHUB_PATH"
      - name: Install gitleaks
        run: |
          file="gitleaks_${GITLEAKS_VERSION}_linux_x64.tar.gz"
          curl -fsSLO "https://github.com/gitleaks/gitleaks/releases/download/v${GITLEAKS_VERSION}/${file}"
          echo "${GITLEAKS_SHA256}  ${file}" | sha256sum -c -
          sudo mkdir -p /home/linuxbrew/.linuxbrew/bin
          sudo tar -xzf "$file" -C /home/linuxbrew/.linuxbrew/bin gitleaks
      - name: Check the decisions
        run: board check /decisions
```

The job reads the repository and nothing else, and needs no secret. It
installs both tools from their release archives, and not with Homebrew, for
two reasons:

- Each archive pins the version, and the sum in the workflow pins its exact
  bytes, so a pull request's result changes only with a commit to the
  workflow. Homebrew installs whatever version the tap holds that day, so a
  new release of either tool could fail a pull request that changed
  nothing.
- Homebrew is not on `PATH` on GitHub's Ubuntu runners, and it updates
  itself before it installs, which slows every run.

Board needs gitleaks because it scans a failed command's output for
credentials before it prints it, and on Linux it runs gitleaks only from
`/home/linuxbrew/.linuxbrew/bin/gitleaks`, never from `PATH`. The runner has
no gitleaks there, so without the `Install gitleaks` step a failing check
prints only the `board::run::unshown` refusal, which says the credential
scan could not finish, and not the decision or the file. The step
uses `sudo` because that directory is outside the runner's home.

## When a pull request breaks a reference

A pull request that deletes `src/pay.rs` fails the step `Check the
decisions`, and its log says which decision names the file:

```text
1 entry checked, 1 degraded
degraded board::ref::dangling /decisions/20261223T2243Z-4fca.md holds a reference at "/refs/0": nothing is at /src/pay.rs
note: 1 of the entries reports a problem, so the command exits with 1.
hint: /decisions/20261223T2243Z-4fca.md: create what the reference at `/refs/0` names, or change the reference; `board refs /decisions/20261223T2243Z-4fca.md` lists its references
```

These are the lines in the order a local run prints them. GitHub reads
Board's standard output and standard error through separate pipes, so the
log may show the `note` and `hint` lines first.

The pull request passes again once the decision's reference resolves: keep
the file, or edit the decision's file in `decisions/` so its `refs` names
where the code went.

## Widen the check

`board check /decisions` checks only the records under `decisions/`. Plain
`board check` also judges every other file of the repository, such as a
Markdown link in README.md to a file that is gone. A repository with
problems of that kind would fail its first pull request on the wider check,
so start with `/decisions`. Run `board check` on your machine, fix what it
reports, and change the step's `run` to `board check` once it prints
`0 degraded`.

## Update the pinned release

The workflow keeps the releases it names until you change them. To move
Board to a newer release, set `BOARD_VERSION` to its version, and set
`BOARD_SHA256` to the sum on the
`board-<version>-x86_64-unknown-linux-gnu.tar.gz` line of that release's
`SHA256SUMS`. To move gitleaks, set `GITLEAKS_VERSION` to its version, and
set `GITLEAKS_SHA256` to the sum on the
`gitleaks_<version>_linux_x64.tar.gz` line of that release's
`gitleaks_<version>_checksums.txt`.

## Make the check required

The job runs on every pull request but blocks nothing on its own. To stop a
pull request merging while the check fails, add `check` as a required status
check in the branch's protection rule or ruleset.
