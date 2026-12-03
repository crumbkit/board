# The rules mod's remembered answers

This file holds detail for [../rules-claude-code.md](../rules-claude-code.md).
It says what the rules mod keeps across sessions, and why.

The engine waits for the start hook before the first request, and a check on
a large board can take seconds, so the mod keeps each repository root's last
good answer in its `$.store`, which Claude Code keeps on this machine. An entry holds the time of the check, each rule's
path, kind, requirement, usage, path patterns, close line and record flag,
and the Board badge's name. An older mod's entry has no path patterns, so its
rules without usage print in full until the fresh check replaces it.
The mod keeps the 16 roots checked most recently. It stores no failed answer,
and it removes a root that no board holds.

- A root with an entry starts with those rules in the block, with the time of
  their check, and waits on no Board command. The check then runs in the
  background, for up to 120 seconds. When its answer tells other rules, the
  mod appends one hidden row that gives them. When it fails, the session
  keeps the remembered rules, the debug log says why, and the session is
  told, with Board's code, that the rules may be out of date: in the block
  if the first message has not gone, otherwise in one hidden row.
- A root with no entry waits up to 5 seconds for the check; after that the
  block says it is still running, and its answer follows as one hidden row.

The entry is keyed by root rather than commit, since a busy board commits
about once a minute, and every session's own check replaces it.

The block and a later hidden row also print each warning `rules.check`
gives, one line each with its code, such as `board::ref::unreadable`. An
entry keeps no warnings, so a start from an entry gives them only when the
fresh check answers.

## Which rules the block gives in full

A measured, version, zero, pattern, tree or contains rule prints only its
usage, since `rules.check` gives it no path patterns; an edit of a file it
covers, or `board get`, gives its requirement. A rule prints its requirement
and close line in full when it has neither patterns nor usage, such as one on
commit messages, or when the board mounts repositories and every pattern or
file of the rule lies outside `repos/` and names JSON or Markdown. Agents
write those record files with `board put` in Bash, which no edit hook sees.
A repository that is its own board keeps docs at its root, so there such a
rule prints one line. The main conversation counts these rules as told, and
a compaction or `/clear` resets the list to them.
