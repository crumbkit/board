# Dropped fields

`board put`, `put --new` and `put --batch`, run from the command line, drop
each field the record's schema does not name, in memory and before the schema
check. `--strict` turns this off, so the put refuses what the schema refuses.
A built-in plugin's put through its host opens the board again without it, so
a plugin's write is checked as given.

Where the schema closes an object with `additionalProperties: false`, a field
it does not name is removed, at any depth. A field that only a branch of
`anyOf` or `oneOf` refuses is kept, so the check refuses it. A field one edit
from a field the object lacks, such as `alternative` in a decision with no
`alternatives`, is kept too, and the refusal says to rename it. Each drop prints
one warning on stderr, with the field's pointer and a field the type names
one edit away, such as
`warning: /projects/a/decisions/d: dropped /alternative, which its type does not name; the type has /alternatives`.
A record still refused after a drop is refused with its code, and the
message names the fields dropped.

`--json` lists each field in `dropped` of `board/put-report/v2`, with the
record's path and, in a batch, its line.

Nothing on disk changes before every record is checked. A batch checks every
line before it writes any, so it writes all or nothing, and a kill before the
write leaves the board as it was.
