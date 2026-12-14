# Typed references

This file holds detail for docs/architecture.md, under Typed references.

A schema marks a string as a reference with `"format": "board-ref"`, and may
name the types it accepts with `"x-board-type"` (a string or a list of exact
`$type` values). A reference is an absolute logical path, read in the referring
record's board. A `#` fragment after the path is kept in the record and
dropped when the reference resolves, as in a Markdown link. Board finds references through `properties`,
`patternProperties`, `additionalProperties`, `items`, `prefixItems`, `allOf`
and local `$ref`. A schema that marks one under any other keyword that
applies subschemas, or behind a `$dynamicRef`, is `schema::invalid`.
[records/shapes.md](shapes.md) gives the shape every
record schema keeps. A record in a mount names a target outside the mount
through a foreign ref ([records/foreign.md](foreign.md)).
A string that is not a logical path is
`ref::malformed`. `check` reports the first failing reference in document
order: `ref::dangling`, or,
when the schema names types, `ref::wrong_type` for anything but a record of one
of them. Without `x-board-type`, a reference may reach any entry, such as a
Markdown file.

A file ending `.md` is Markdown, and each of its links that names a board path
is a reference. CommonMark decides what a link is: inline, reference and image
links count, even in a footnote, and text in code or HTML does not. An
autolink, a link with a URL scheme or starting `//`, and a fragment alone name
no board path. Each segment is percent-decoded, so `%2e%2e` is `..`. A
link is then read against the file's path as RFC 3986 5.2 reads a URL
path: from the root when it starts `/`, else from the file's directory, with
`.` and `..` removed and `..` stopping at the root. The query and fragment are
ignored, and a final `.json` is dropped, so `../tasks/a.json` reaches
`/tasks/a`. A link that is then not a logical path, or has a segment
decoding to `/`, names nothing. `refs` lists each link as written. A link to
nothing degrades the file with `ref::dangling`, as a reference does a record.

A capability's input schema marks a string property as a path with
`"format": "board-path"`. `board call` reads such a flag's value as a path
argument is read, relative to the prefix, before it validates the input; a
value that is not then a logical path is sent as given. JSON on stdin is
sent as given. The format means nothing anywhere else, such as in a record.

A mounted board's schemas are untrusted. Board never fetches a remote `$ref`,
and runs `pattern` on a linear-time regex engine. A schema is `schema::invalid`
when one record location would expand to more than 256 subschemas through
`allOf`, `anyOf`, `oneOf`, `not`, `if`, `then`, `else`, `dependentSchemas`,
`$ref` and `$dynamicRef`, or when a `$ref` or `$dynamicRef` is not `#` or a
JSON pointer into the schema.
