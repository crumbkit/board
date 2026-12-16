# Canonical form

This file holds detail for docs/architecture.md, under Canonical form.

Every file Board writes is canonical: keys sorted by code point, two-space
indentation, one key or array element per line, empty `{}` and `[]` on one
line, `\n` endings, one trailing newline and no byte-order mark. Strings are
escaped as RFC 8785 (JCS) escapes them: only `"`, `\` and control characters.
JCS sorts keys by UTF-16 unit instead of code point. Numbers print as
`serde_json` prints them: an integer as an integer, and any other number as the
shortest decimal that reads back to the same double, so `1e2` becomes `100.0`.
When a double lies exactly halfway between two equally short decimals, either
is read and `serde_json`'s choice is written.
Board reads any valid JSON; only `put` rewrites a file into canonical form. One
key per line lets git's line merge combine most concurrent edits.

Mergiraf is the recommended merge driver for the rest. Board ships no
configuration for it. A user adds `*.json merge=mergiraf` to `.gitattributes`
and sets git's `merge.mergiraf.driver` to
`mergiraf merge --git %O %A %B -s %S -x %X -y %Y -p %P -l %L`. A merged file
may not be canonical until the next `put`.
