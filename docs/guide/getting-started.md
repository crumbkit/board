# Getting started

This page takes you from `brew install` to a decision Board checks against
your code, and then to the other plugins.

## Install

On macOS and Linux, install Board with Homebrew, then write the skills Board
ships for Claude Code:

```sh
brew install crumbkit/tap/board
board skills install
```

- `board skills install` writes every skill Board ships in
  `~/.claude/skills`. For an agent that reads `~/.agents/skills`, run
  `board skills install --dir ~/.agents/skills` too.
- Run `board skills install` again after each upgrade, so the skills match
  the binary.
- Board needs git 2.39 or later on PATH.
- On Linux without Homebrew, install a release archive as "Installing a
  release" in the README says.
- Do not unpack a release archive by hand on a Mac. A browser quarantines
  the download, and macOS then blocks the unsigned `board` inside it.
  Homebrew does not quarantine it.

## Make your board

Check that git knows your name and email. Each command prints a value:

```sh
git config --global user.name
git config --global user.email
```

- If one prints nothing, set it with
  `git config --global user.name 'Your Name'` or
  `git config --global user.email you@example.com`.
- Board commits every write.
- Board refuses a write with `board::put::no_identity` when git has no name
  or email.

Make the board in `~/board`:

```sh
mkdir -p ~/board
cd ~/board
git init -b main
board init --personal
board --personal check
```

- `board init --personal` enables the tasks, runs, evals, rules, plans and
  workflow plugins, and names the board as your personal board in
  `~/.config/board/config.json`, so `board --personal` finds it from any
  directory.
- It refuses when `config.json` already names another personal board. In
  that case run `board init` instead, and run the commands on this page from
  `~/board` without `--personal`.
- `board --personal check` checks that the board opens.

## Your first decision

A decision can refer to a file in another repository once the board mounts
that repository. Make a small repository with one file:

```sh
mkdir -p ~/board-example
cd ~/board-example
git init -b main
printf '# Retries\n\nA failed upload is tried three times.\n' > retries.md
git add retries.md
git commit -m 'Describe retries'
```

Mount it in the board at `/repos/example`:

```sh
cd ~/board
board mount add /repos/example ~/board-example
```

- `mount add` writes a mount record at `/repos/example` that names the
  repository and the commit it reads.

Record a decision that refers to the file:

```sh
cd ~/board
board plans decide --refs /repos/example/retries.md --decision 'A failed upload is tried three times, then reported.' --why 'Most failures clear within three tries.' --person "$(git config user.email)"
```

- `plans decide` prints the path of the decision it wrote,
  `/decisions/<id>.md`.
- `--refs` names what the decision is about, and `--person` names who
  decided, as a lowercase name or an email.

Ask Board what refers to the file, and find the decision by its words:

```sh
cd ~/board
board refs /repos/example/retries.md
board search 'type:decision upload'
```

- `board refs` prints one row, `to /decisions/<id>.md /refs/0`: the decision
  refers to the file in its first `refs` entry.
- `board search` lists the decision.

Delete the file and move the mount to the new commit:

```sh
cd ~/board-example
git rm retries.md
git commit -m 'Remove the retries page'
cd ~/board
board mount update /repos/example
```

- A mount reads its repository at one commit, so `board mount update` is
  what lets the board see the deletion.

Check the board:

```sh exit=1
cd ~/board
board check
```

- `board check` exits 1 on purpose here, and names the decision:
  `degraded board::ref::dangling /decisions/<id>.md holds a reference at "/refs/0": nothing is at /repos/example/retries.md`.

`~/board` is the board you keep. Remove the example repository with
`rm -rf ~/board-example` when you no longer want it.

## More plugins

Each plugin `board init --personal` enabled keeps one kind of record:
`tasks` keeps tasks, `plans` keeps decisions, questions and answers, `runs`
and `evals` keep tests and their results, `rules` keeps requirements on
files, and `workflow` keeps workflows and the changes that move through
them. The sections below add `projects`, which keeps projects, and use it
with tasks, questions and evals.

### Write a first record

A project is a record at `/projects/<name>.md` that lists its root tasks.
Enable the projects plugin, then add a project, a task that belongs to it,
and list the task in the project:

```sh
cd ~/board
board --personal plugin enable projects
board --personal projects new --name my-first-project --title 'My first project'
board --personal tasks add --title 'My first task' --context /projects/my-first-project.md
board --personal projects edit --path /projects/my-first-project.md --tasks /tasks/my-first-task.md
board --personal projects show --path /projects/my-first-project.md
```

- `board init --personal` does not enable `projects` yet, so the block
  enables it. The enable is a commit, and running it again changes nothing.
- `projects new` writes `/projects/my-first-project.md` and a README in
  each folder under `/projects/my-first-project/`.
- `tasks add` prints the task it wrote, with its path
  `/tasks/my-first-task.md`. `--context` names what the task belongs to.
- `projects show` lists the project with the task under it.
- In Claude Code, the projects skill does the same. Type: "Add a project
  called My first project to my board, with a task called My first task
  under it."

### Plan a project

- The project's plan goes in the body of its record.
- To write it, type in Claude Code: "Write this plan in the body of
  /projects/my-first-project.md: ..."
- A question waiting on a person is a `plans/question/v2` under `/questions/`.
- `--refs` names what it concerns, such as the project.
- `--person` names who asked, as a lowercase name or an email.

Ask a question and answer it:

```sh
cd ~/board
me=$(git config --global user.email)
question=$(board --personal --json plans ask --refs /projects/my-first-project --question 'Who reviews the list each month?' --option 'a=Me' --option 'b=The team' --person "$me" | sed -n 's/.*"path":"\([^"]*\)".*/\1/p')
board --personal plans open --context /projects/my-first-project
board --personal plans answer --path "$question" --option a --words 'Me, on the first Monday.'
board --personal plans open --context /projects/my-first-project
```

- The block reads the question's path from the JSON that `plans ask` prints.
- `plans open` lists the questions still waiting.
- `plans answer` records the option you chose and your words.
- After the answer, `plans open` lists no question.

### Test something

- An eval asks a question about a subject: a repository as `owner/name`, or
  a board path such as `/projects/my-first-project.md`, the project above,
  for work with no repository.
- A `runs/suite/v1` at `/suites/<name>` says how it is tested.
- Each `runs/run/v1` under `/suites/<name>/runs/` records one run.

Record a test of whether `wc -l` counts a last line that has no newline:

```sh
cd ~/board
me=$(git config --global user.email)
now=$(date -u +%Y-%m-%dT%H:%M:%SZ)
echo '{"$type": "runs/suite/v1", "subjects": ["/projects/my-first-project.md"], "method": "Count the lines of two lines whose last has no newline.", "cases": [{"id": "no-final-newline"}], "measures": [{"name": "lines", "unit": "lines"}]}' | board --personal put /suites/wc-last-line
echo '{"$type": "evals/eval/v1", "question": "Does wc -l count a last line that has no newline?", "subjects": ["/projects/my-first-project.md"], "suites": ["/suites/wc-last-line"], "status": "planned"}' | board --personal put /evals/wc-last-line
lines=$(printf 'one\ntwo' | wc -l | tr -d ' ')
run=$(echo '{"$type": "runs/run/v1", "suite": "/suites/wc-last-line", "by": {"person": "'"$me"'"}, "started": "'"$now"'", "scope": "full", "dirty": false, "results": [{"case": "no-final-newline", "outcome": "pass", "measures": {"lines": '"$lines"'}}]}' | board --personal --json put --new --var suite=wc-last-line | sed -n 's/.*"display":"\([^"]*\)".*/\1/p')
[ -n "$run" ]
echo '{"$type": "evals/eval/v1", "question": "Does wc -l count a last line that has no newline?", "subjects": ["/projects/my-first-project.md"], "suites": ["/suites/wc-last-line"], "runs": ["'"$run"'"], "status": "concluded", "verdict": "refuted", "conclusion": "wc -l counted '"$lines"' for two lines, because it counts newlines."}' | board --personal put /evals/wc-last-line
board --personal evals about --subject /projects/my-first-project.md
```

- The suite goes first, so that the eval's `suites` names a record that
  exists and `board check` reports no `board::ref::dangling` for it.
- `put --new --var suite=wc-last-line` names the run by the time and a
  random suffix, and the block reads its path from the JSON it prints.
- `[ -n "$run" ]` stops the block when that `put` printed no path.
- The last `put` rewrites the eval as concluded, with its verdict and run.
- `evals about` lists the eval as concluded.
- In Claude Code, the evals skill does the same. Type: "Use the evals skill
  to record a test of whether `wc -l` counts a last line that has no
  newline."

### Push your board to a remote

- Make an empty repository on your git host.
- In `~/board`, run `git remote add origin <url>` with that repository's URL.
- Run `git push -u origin main` once.
- That push sets the upstream branch that `board sync` follows.
- Until `main` has an upstream, `board sync` refuses with
  `board::sync::no_remote`.
- After that, `board sync` in `~/board` pulls and pushes your board.

## What does not work yet

- The tasks commands do not push your board.
- Once the board has a remote, as "Push your board to a remote" says, run
  `board sync` in `~/board` after you write.
- This page does not cover a shared board yet.
