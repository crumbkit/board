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
feed, as a warning does, so each entry stays on one line. A task an earlier
build wrote with a raw line feed in its "To fix each" line loses the stray
copies of that line's end on its next warned write; text a person added
after a blank line stays. Mark the task done once `board check` shows each
path clean.
