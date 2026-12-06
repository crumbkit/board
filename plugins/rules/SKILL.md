---
name: rules
description: 'Requirements on files kept as records in the board, and a lookup of the rules that apply to a path. Use it before you edit a file a rule may govern, and when you write a rule.'
---

# rules

A rule is a `rules/rule/v2` record, usually under `/rules/<area>/<name>`,
that states a requirement on some files and why it exists.

## Before you edit a file

Run `board rules for-path --path <file>` in the board that holds or mounts
the file, with the file's board path, such as `/repos/app/src/main.rs`.
Follow each rule it lists. When one is an obligation your work settles, do
what its `close` says. A rule named in `warnings` has a malformed
pattern; tell the person who owns it.

## Write a rule

Put a `rules/rule/v2` with `requirement`, `purpose` and either `paths`
(SQLite GLOB patterns from the board's root, where `*` also matches `/`) or
`applies_to` (references to files):

```sh
board put /rules/docs/describe-what-is-built <<'EOF'
{"$type": "rules/rule/v2", "requirement": "Each doc says what is built.",
 "purpose": "A doc that describes plans misleads.", "paths": ["docs/*.md"]}
EOF
```

Then check it reaches the files you meant: `board rules for-path --path
/docs/a.md`.
