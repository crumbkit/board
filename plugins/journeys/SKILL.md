---
name: journeys
description: 'User journeys an agent runs and checks. Use it to write, run or record journeys, see the journeys of an app as a tree, or find those a change affects; start with `board journeys tree --app <app>`.'
---

# journeys

A **journey** is one flow a person or an agent goes through in an app,
written so an agent can run it and a program can check most of it. Each
journey is a `journeys/journey/v1` Markdown record at
`/journeys/<app>/<name>.md`. Folders stay flat; the tree comes from each
journey's `entry` and its first steps.

Run every command below in the board that holds the journeys. A board path
such as `/journeys/app/x.md` is read in that board.

## Find journeys

- `board journeys tree --app <app>` draws an app's journeys with each
  one's last result. Add `--entries <command or route>` once for each of
  the app's entry points to list those no journey covers; for a crumbkit
  tool, pass every path its `commands list --json` prints.
- `board journeys affected --paths <changed path>` (once per path, each a
  board path through the repository's mount) lists the journeys a change
  could affect, and the changed paths no journey covers.
- `board refs <file>` lists the journeys whose `covers.files` name it.

## Write a journey

Frontmatter (`board schemas show journeys/journey/v1` gives every field):

| Field | Holds |
| --- | --- |
| `title` | What the person gets at the end, one sentence. |
| `job` | When <situation>, I want to <motivation>, so I can <outcome>. |
| `surface` | `cli`, `web` or `api`. |
| `entry` | The command (`tool search`) or route (`/sign-in`) where the user starts; `/` for an app with no routes. |
| `changes` | `reads`, `writes` (the After section removes what it made) or `destroys`. |
| `covers` | `files` (board paths through a mount), `paths` (`/repos/<name>/<folder>/**`), `commands`, `endpoints`. |

Body: a short story, then `## Before`, `## Steps` with one `###`
heading per step, and `## After`. A step's id is its heading without the
number, as a slug. A step holds:

| Line | Decided by | Meaning |
| --- | --- | --- |
| ````console` block | program | trycmd syntax: `$ cmd`, `> ` continues it, `? 0` / `? 1` / `? failed` is the exit status, other lines are expected stdout and stderr, with `[..]` for part of a line and `...` for any lines. The commands of one step share one bash, until a command uses a `keep:` value taken earlier in the step. |
| `- json: <pointer> <op> <value>` | program | A check on the JSON stdout of the command it follows. `op` is `=`, `!=`, `in` or `is` (a JSON type). A pointer with `*` starts with `some` or `every`. |
| `- keep: <name> = <pointer>` or `= stdout` | program | Binds `{name}` for the step's later commands and later steps. A command that uses it starts a new bash. |
| `- see: <role> "<name>"` or `text "<text>"` | program | Web: a partial match against the page's accessibility snapshot. |
| `- shot: <name>` | program | Web: a screenshot named `<name>` exists. |
| `- expect: <prose>` | you | What a person would check that no rule captures. |

Values in braces are filled at run time: `{run}` (a short unique id),
`{board}` (the board's root), `keep:` values and each `--var`.
Each value reaches bash as one word of data wherever its `{name}` stands,
so write each word of a command in the command, never several in one value.
These forms read a value as code: a script for another shell (`bash -c`,
`eval`, `ssh`, `trap`), so pass the value to it as an argument
(`bash -c '… "$1"' _ {x}`), and bash arithmetic (`$(( ))`, `let`, an array
index, `-eq`) or a variable name (`read {x}`), so use only a value made of
digits there, or of letters, digits and `_` as a name. Give jq a value with
`jq --arg x {x} '… $x'`, and put `--` before a value a program could take
as an option. A command that opens a heredoc
with a `{name}` in it is blocked; pipe the value from `printf '%s\n' {x}`.

`run` saves each `--var` value and each `keep:` value in steps.json, and
`record` puts them into the board. Give a token or password with
`--secret name=value`: it fills `{name}` the same way, and the run saves
`{name}` in place of the value. A token a step keeps for itself, such as
one a sign-in prints, is saved as kept, so pass it with `--secret` when you
can. Encoded forms of the value, such as base64 or URL encoding, are saved
as printed. A very short value also replaces matching text in the saved
output, so use distinctive values. A run given `--secret` lists under
`review` the pictures and page copies it saved as the page looked; look at
each before you record or pin.

Write `json:` lines from real output or from the tool's published schema.
Pass `--all` or check `/truncated = false` on a paged list. Read only the
journey's own data, so evidence names nothing outside it.

**Shared steps.** Steps several journeys repeat, such as signing in, go in
a `journeys/steps/v1` record at `/journeys/<app>/steps/<name>.md`: a
`title`, a `surface`, `params` (each with a `description` and an
optional `default`) and a `## Steps` section. A journey includes it with
a line `use: /journeys/<app>/steps/<name>.md key=value` in its Steps.
Values hold no spaces. The tree shows each steps record as a named branch.

Check a journey after each edit until `problems` is empty:

```console
$ board journeys check --path /journeys/<app>/<name>.md
```

## Run journeys

Run `reads` journeys first, then `writes`. Run a `destroys` journey only
when the person you work for says yes. `run` executes the journey's shell
commands on this machine, so run only journeys you have read.

1. Bring up the environment the journeys name in `needs`. A need you
   cannot meet makes the journey **blocked**: record it, with the command
   that would meet it.
2. Run each journey into its own folder:

   ```console
   $ board journeys run --path /journeys/<app>/<name>.md --out <dir>/<name> --var workspace=<w>
   ```

   It prints each step's verdict and writes `<dir>/<name>/steps.json`.
   After a failed step a `reads` journey goes on, and a `writes` one
   skips the rest and runs After; `--continue` and `--stop` override.
3. A **web** journey runs in parts. Run `--parts before`. Then, for each
   step, do what its prose says in one browser session, save the page's
   accessibility snapshot as `<dir>/<name>/<step id>.yml` and each
   `shot:` as `<dir>/<name>/<shot>.png`. With Playwright's CLI:
   `playwright-cli -s=<name> snapshot --filename <dir>/<name>/<step>.yml`
   and `playwright-cli -s=<name> screenshot --filename <dir>/<name>/<shot>.png`.
   Name elements by role and accessible name, since element references go
   stale after a reload. Then run `--parts steps --parts after`.
4. Judge each step the summary lists under `judge`, citing the evidence
   (an output in steps.json, or a screenshot you looked at):

   ```console
   $ board journeys judge --out <dir>/<name> --step <id> --verdict pass --why '<evidence>'
   ```

5. For each failed step, decide its **cause** and record it with
   `--cause`: `product` (the app is wrong), `journey` (the journey's
   words or checks are wrong) or `environment` (the setup is wrong). Most
   failures are not the product's; read the output before you blame it.
   Fix a journey whose cause is `journey`, and run it again.
6. Undo anything a run left behind that After did not.

## Record the run

One run record per app, in its suite `/suites/journeys-<app>`:

```console
$ board journeys record --outs <dir>/<a> --outs <dir>/<b> --suite /suites/journeys-<app> --session <id> --version <tool>=<version> | jq -c '.lines[]' | board put --batch
```

Before the pipe reaches `board put`, check the text with every check the
board's owner requires for text entering the board. `record` names in
`shots` each screenshot of a failed step; put each with
`board put <path> < <file>`. Other screenshots stay on this machine.
Each journey's result is `pass`, `fail` (its note names the cause and
the first failed line) or `skipped` with a note that starts `blocked:`.

File each `product` failure as a bug where the app's owner tracks them,
naming the run record and the failed step.
