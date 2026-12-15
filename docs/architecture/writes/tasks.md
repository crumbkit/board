# The task a warned write files

Each warned write files one `tasks/task/v3` at
`/tasks/board-<area>-<reason>-<type>.md` in the board it writes, in the same
commit, when that board holds the `tasks/task/v3` schema. `<type>` is the
record's type with `-` for `/`, or `untyped`. A later warned write of the
same code and type adds one line for its path, with no limit on how many
paths a task lists, and opens the task again. The task's path passes every
check a caller's path does. The task is left out, and the warning names none, when
its file is not a task, differs only in case from a file HEAD holds or the
write touches, or lies through a link outside the board or under `.board/`.
A record whose new task path would hold a credential from its `$type` is
refused with its warning's code and message, as `--strict` and Board 0.2.0
refuse it, and no task is written. Where HEAD already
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
a last line that has none. Board never looks for the list or its last
entry, so a new line never lands inside a fence, a note or an HTML block
a person wrote under an entry, and every line a person wrote stays word
for word and in its order, a note on an entry, a reworded "To fix each"
line or a list quoted in a fence included. An HTML comment, or an HTML
block such as `<details>` with no blank line after it, left open at the
end of the task takes the new line in.
Every byte of the frontmatter but its `status` line stays as the person
wrote it: a task that is not open has its one `status` line replaced, or a
`status` line added, and a task whose status cannot be set open that way,
such as one written as a block, is left alone and the warning names no
task. A put through a mount files the task whenever a direct put would,
the same put made again included. Mark the task done once `board check`
shows each path clean.
