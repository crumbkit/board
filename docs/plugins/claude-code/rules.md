# The rules mod's remembered answers

This file holds detail for [../rules-claude-code.md](../rules-claude-code.md).
It says what the rules mod keeps across sessions, and why.

The engine waits for the start hook before the first request, and a check on
a large board can take several seconds. So the mod keeps the last good answer
for each repository root in its `$.store`, which Claude Code keeps on this
machine across sessions. An entry holds the time of the check, each rule's
path, kind, requirement, usage, path patterns, close line and whether it
lies in record folders, and the Board badge's name. An entry an older mod wrote has no path patterns, so its rules
without usage print in full until the fresh check replaces it.
The mod keeps the 16 roots checked most recently. It stores no failed answer,
and it removes a root that no board holds.

- A root with an entry starts with those rules in the block, with the time of
  their check, and waits on no Board command. The check then runs in the
  background, for up to 120 seconds. When its answer tells other rules, the
  mod appends one hidden row that gives them. When it fails, the session
  keeps the remembered rules, the debug log says why, and the session is
  told, with Board's code, that the rules may be out of date: in the block
  if the first message has not gone, otherwise in one hidden row.
- A root with no entry waits up to 5 seconds for the check. If the check has
  not answered by then, the block says it is still running, and its answer
  follows as one hidden row.

The entry is keyed by root, not by the board's commit, because a busy board
commits about once a minute. No answer depends on it: every session's own
check replaces it.

The block and a later hidden row also print each warning `rules.check`
gives, one line each with its code, such as `board::ref::unreadable` for a
rule that names a file Board could not read through a mount. An entry does
not keep the warnings, since they come from a failed read, so a start with a
remembered entry gives them only when the fresh check answers.

## Which rules the block gives in full

A measured, version, zero, pattern, tree or contains rule prints only its
usage, since `rules.check` gives it no path patterns. Its requirement reaches
a session through an edit of a file it covers, or `board get`. Two kinds of
rule print their requirement and close line in full:

- A rule with neither patterns nor usage, such as one on commit messages,
  which no edit may ever match.
- In a board that mounts repositories, a rule whose paths all lie in the
  board's own record folders: every pattern of a stated rule, or every file
  of a measured or version rule, lies outside `repos/` and names a JSON or
  Markdown file. Agents write those files with `board put` in a Bash
  command, and the edit hook sees only `Edit`, `Write` and `NotebookEdit`.
  The mod reads only the paths, and counts the board as mounting
  repositories when some rule in the answer names a path under `repos/`. A
  repository that is its own board keeps its docs at its root, where a path
  alone cannot tell them from records, so there every rule with patterns
  prints one line.

The main conversation counts these rules as told, so an edit does not
repeat them, and a compaction or `/clear` resets the list to these rules.
A file written through any other Bash command gets no edit row, which is a
known gap.
