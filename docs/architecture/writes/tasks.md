# The task a warned write files

Each warned write files one `tasks/task/v3` at
`/tasks/board-<area>-<reason>-<type>.md` in the board it writes, in the same
commit, when that board holds the `tasks/task/v3` schema, unless its code is
`board::put::var_unused`, `board::put::bulk_reason`, `board::put::invalid`
or `board::put::unchecked`, which file none. `<type>` is the record's type
with `-` for `/`, or `untyped`. A later warned write of the
same code and type adds one line for its path, with no limit on how many
paths a task lists, and opens the task again. The task's path passes every
check a caller's path does. The task is left out, and the warning names none, when
its file is not a task, differs only in case from a file HEAD holds or the
write touches, or lies through a link outside the board or under `.board/`.
A record whose new task path would hold a credential from its `$type` is
refused with its warning's code and message, as `--strict` and Board 0.2.0
refuse it, and no task is written. Only the records that task is for are
refused: Board matches them by the task's path from their code and type,
never by the path a warning shows, which is `*` for every task when the
scan that masks warnings cannot finish. Where HEAD already
holds such a task, the warning and the put's report show its path with the
credential as `*`. Each entry's message and the "To fix each" line write
every control or format character as its escape, such as `\n` for a line
feed, as a warning does, so each entry stays on one line. Each entry names
its path as a Markdown code span fenced by one more backtick than the
path's longest run of them, so a path holding a backtick reads back whole
and is listed once.

A task is append only. Board writes its "Board wrote these records" line
and its "To fix each" line once, when it creates the task, and never
changes a line that is already there. A later warned write adds one entry
line for each path that no entry lists in the exact form Board writes,
outside any code fence; a path already listed adds nothing, so an entry
keeps the message it was first written with even when its record later
fails in another way. A line inside an HTML comment or another HTML block
that has an entry's exact form still counts as listing its path. The new
line goes at the end of the task, or directly above the opening line of a
code fence the task leaves open at its end, after adding a line ending to
a last line that has none. A task with no text below its frontmatter gets
the line after its closing `---` line, which keeps a line of its own. The
new line ends as the task's lines do: CRLF in a task written with CRLF,
judged by its frontmatter when it has no body. Board never looks for the
list or its last entry, so every line a person wrote stays word for word
and in its order, a note on an entry, a reworded "To fix each" line or a
list quoted in a fence included, and a new line never lands inside a
fence or a note a person wrote under an entry.

Board reads code fences but not HTML or list items, so in these known
cases a new line lands inside a block a person wrote, and the entry is
hidden or out of place when the task renders:

- An HTML comment, or an HTML block such as `<details>` with no blank line
  after it, left open at the end of the task takes the new line in.
- An HTML element such as `<details>` or `<pre>` whose closing tag is
  missing at the end of the task takes the new line in even after a blank
  line; GitHub renders the entry inside it.
- A line of three backticks inside a closed HTML comment reads to Board as
  a fence left open, so the new line goes above it, inside the comment. A
  real entry below the comment then counts as fenced, and its path gets a
  second entry once.
- A fence indented two spaces under a list item and left open at the end
  of the task gets the new line between the item's text and its fence.

Every byte of the frontmatter but its `status` line stays as the person
wrote it: a task that is not open has its one `status` line replaced, or a
`status` line added, and a task whose status cannot be set open that way,
such as one written as a block, is left alone and the warning names no
task. A put through a mount files the task whenever a direct put would,
the same put made again included. Mark the task done once `board check`
shows each path clean.

On a board that commits its puts, a task whose file holds edits no commit
holds, in the working tree or in git's index, is left as the person left
it. An uncommitted deletion of the task, or a task file not yet committed,
counts as such an edit. Board judges the working file as git would store
it, through the line-ending conversion that `core.autocrlf` or an `eol`
attribute names, so a task `git status` shows clean is not an edit; such a
task is extended from the bytes `HEAD` holds, so the commit keeps `HEAD`'s
line endings, adds only the new entry line, and leaves nothing for `git
status` to show. Board
runs no filter driver, so a task under a clean filter such as LFS counts as
edited. The put reads the task's file once, and judges and builds the new
task from that one read. After the credential scan, which can take seconds,
and just before it stages anything, the put compares the task's file, and
on a board that commits its puts its index entry against `HEAD`, again. It
compares them a third time directly before the rename that writes the
task, after every record of the put is written, and when the task moved
then, it writes no task and stages its commit again without it. A task a
person saved meanwhile is left alone in the same way, and only the
warnings filed in that task, matched as above by the task's path from their
code and type, lose it. A save in the
moment between that last comparison and the rename that writes the task is
not caught. The put writes its record and files no entry, the
warning names no task, and its message ends with `; the task <path> was
not updated because it has uncommitted edits; commit or discard them, then
run the put again`. The person's edits stay in their working tree and never
go into the put's commit, so a credential in them does not refuse the put.
Commit or discard the edits, then put the record again to list it. A board
whose `commit_on_put` is false reads and writes the task in the working
tree, because its puts commit nothing.
