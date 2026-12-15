# The task a warned write files

Each warned write files one `tasks/task/v3` at
`/tasks/board-<area>-<reason>-<type>.md` in the board it writes, in the same
commit, when that board holds the `tasks/task/v3` schema. `<type>` is the
record's type with `-` for `/`, or `untyped`. A later warned write of the
same code and type adds its path, up to 50 with their messages, then "and N
more", and opens the task again. The task's path passes every check a
caller's path does. The task is left out, and the warning names none, when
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

A warned write rewrites a task's list only when the list is intact: its
"Board wrote these records" line, then only blank lines, entries and an
"and N more" line, then its "To fix each" line, each starting a line. When
the task holds no intact list, such as after a person deletes or rewords
the "To fix each" line or writes a note inside the list, the write appends
one fresh list after the task's text, which later warned writes find and
rewrite. Every other line, and every byte of the frontmatter but its
`status` line, stays as the person wrote it: a task that is not open has
its one `status` line replaced, or a `status` line added, and a task whose
status cannot be set open that way, such as one written as a block, is left
alone and the warning names no task. A put through a mount files the task
whenever a direct put would, the same put made again included. Mark the
task done once `board check` shows each path clean.
