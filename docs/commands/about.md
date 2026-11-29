# board about

`board about <subject>` prints what is open on one subject, in one read of
the index. An agent that knows a subject but no path runs it at the start of
its work, in place of `board ls` and `board get` down the tree.

```text
$ board about board
board: the mount /repos/board and the project /projects/board, with the topics /topics/board; board is also a word, read here as the mount
Open changes: 27
  /changes/a-work-view-plugin-writes-the-status-board-page-from-board-r  review  A work-view plugin writes the status board page from board records
    next: board changes next --path /changes/a-work-view-plugin-writes-the-status-board-page-from-board-r
  ...
  22 more: board about board --all
Waiting questions: 17
...
```

## Subjects

| Subject | Resolves to |
| --- | --- |
| A path, such as `/projects/board` | That path, when the board holds it or anything beneath it. |
| A mount name, such as `board` | The mount `/repos/<name>`, the project `/projects/<name>`, and each topic whose `repos` names a repository called `<name>`. |
| A pull request, such as `crumbkit/board#12` | Each change whose `pulls` names `/gh/crumbkit/board/pulls/12`. |
| A topic's title or alias, such as `Flare` | That topic, in any ASCII case. Its title and aliases are the words the sections match. |
| Any other text | Words. A record matches when its title holds every word, in any ASCII case, as a substring, so `board` also matches `dashboard`. |

The first line says what the subject resolved to. A mount name is also a
word, and `about` reads it as the mount; the first line says so. A path or a
pull request that the board does not hold prints the three nearest paths
beneath the deepest folder that holds anything, and no sections. It exits 0.

## Sections

Each section prints at most five rows, then how many more there are and the
command that prints them all, which is the same `about` with `--all`.
`--limit <n>` prints `n` rows in each section.

| Section | Rows |
| --- | --- |
| Open changes | Changes whose phase is not `done` or `dropped`, beneath the subject's folders or naming its mount in `mount`, each with its phase and `board changes next --path <change>`. |
| Waiting questions | Questions whose status is `open` and that no `plans/answer/v1` names, newest first. A question with an answer record is not waiting, though its file still says `open`. |
| Newest decisions | Decisions beneath the subject's folders, or whose `decides` is beneath them, newest first by `decided`. |
| Open tasks | Open tasks whose title holds the subject's words, or that sit beneath, or whose `parent` or `brief` is beneath, the subject's folders. |
| Handoffs | Markdown files beneath the subject's folders whose path holds `handoff`. |
| Research | Markdown files beneath the `research/` folder of the subject's project. |

Handoffs and research come newest first by the date their file name holds,
as `20261125` or `2026-11-25`, then by path. A file with no date in its name
comes after the dated ones. A file kept outside those folders is not listed.

For words and a topic, every section matches the words: a change's,
question's, decision's or task's title, and a Markdown file's path.

## How it reads

`about` reads only the index, through one snapshot, as `board search` does.
It never runs a plugin, so it prints the command for a change's next step
and does not compute the step. Each section is one statement with the
index's one-second limit; a statement that passes it fails its section, the
other sections still print, and a warning on stderr names the failed one.
The failed section's hint says to run the command again, since `about` takes
no filter and the agent wrote no SQL.

## JSON

`board about --json <subject>` prints `board/about-report/v1`, which is not
frozen yet. Its `data` holds `subject`, `resolved` (its `kind` is `path`,
`mount`, `pull`, `topic`, `words` or `nothing`, with the paths it resolved
to), `also_words`, and `sections`. Each section has `name`, `total`, `rows`
(each with `path`, `title` and `detail`, and `next` for a change) and `more`,
the command for the rest, or `error` with the code and message of a failed
query.

## Examples

```sh
board about board
board about /projects/board
board about crumbkit/board#12
board about friction --all
```
