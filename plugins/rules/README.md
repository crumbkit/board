# rules

A Board plugin, shipped as the Starlark folder `plugins/rules/`, that keeps
requirements on files as `rules/rule/v1` and `rules/rule/v2` records and
looks up the rules that apply to one path. It checks nothing itself: a rule
is a requirement a person or an agent reads before editing a file.

Run `board plugin enable rules` in a board. This writes the schemas the
plugin ships to `.board/types/`: every `rules/*` and `controls/*` schema the
earlier rules plugin shipped, unchanged, so existing rules still validate.
The plugin was once called `controls`, which it declares as a former name.

## A rule

```json
{
  "$type": "rules/rule/v2",
  "requirement": "Each doc says what is built.",
  "purpose": "A doc that describes plans misleads.",
  "summary": "Docs describe what is built.",
  "paths": ["docs/*.md"],
  "applies_to": ["/AGENTS.md"]
}
```

- `paths` are SQLite GLOB patterns from the root of the board that holds the
  rule. `*` matches any run of characters, `/` among them, `?` matches one,
  and `[...]` matches one character of a set.
- `applies_to` names files by reference.
- `kind` is `standing`, the default, or `obligation`.

## rules.for-path

`board rules for-path --path /docs/README.md` lists every rule whose
`applies_to` names the path or one of whose `paths` matches it, sorted by
the rule's path, with its requirement, purpose, summary and kind. An
obligation also has `owed_by`, the record of what left it owed, and `close`,
how to close it. Ask about a file that does not exist yet by the path it
will have.

- A path is matched as the file it leads to through any link or mount, or
  as the file that would be written there. A JSON file is matched both with
  its `.json` and without it, whichever was asked.
- An `applies_to` that names a file through a link lists the rule only when
  the file is asked through the same link, so name a file by its own path.
- A path in a mount that Board cannot read is refused with
  `rules::path::not_resolved`, whose `code` field says why.
- A rule Board cannot read as its type, such as one with a field its schema
  does not allow, applies to nothing. A rule degraded only by a reference
  that does not resolve still applies.
- A rule with a pattern whose `[` no `]` closes is left out and named in
  `warnings`, since SQLite would match nothing with it.
- A mounted board's rule names paths from that board's root, so it applies
  only to paths below that board's mount. Its `owed_by` is given by the path
  here.
