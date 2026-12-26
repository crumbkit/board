# Record shapes

This file holds detail for docs/architecture/records/typed-references.md. It
lists the shape every record schema keeps, and what a writer of references
needs to know.

## Rules

1. Every record has a required `"$type": {"type": "string", "const": "<ns>/<kind>/v<n>"}`.
2. A field the writer may leave out is absent, never null, in records and
   capability inputs. In capability outputs every key is present and null
   means none.
3. A reference is `{"type": "string", "format": "board-ref"}`, plus
   `x-board-type`: a string for one type, a list for several, or nothing for
   any entry, Markdown files and mounts included.
4. A list of references puts the reference schema in `items`.
5. A reference sits only under `properties`, `patternProperties`,
   `additionalProperties`, `items`, `prefixItems`, `allOf` and local `$ref`.
   Board searches nothing else, and refuses a schema that marks a reference
   under any other keyword that applies subschemas, or behind a
   `$dynamicRef`, with `schema::invalid`.
6. References and URLs never share a field. URLs go in a field named `urls`,
   whose items have the shared shape `Url`: `format: uri` with a pattern
   that needs a lower-case `http` or `https` scheme and a host. Board's
   validator is the only check; no Rust code parses a URL. A field that
   holds one URL is named for what it is, such as `pull_request`.
7. A field that names a repository is a reference to that repository's mount
   record at `/repos/<name>`, named for what it is, such as `mount` or
   `mounts`. A pinned version is a sibling field, such as `commit`. A field
   whose values are matched against GitHub remotes (`owner/name` or
   `owner/*`) is not a mount reference; it is named `remote`, or for what it
   matches, such as notes `covers`.
8. An enum is inline, `{"type": "string", "enum": [...]}`, in lowercase or
   kebab case. A union of scalars, such as a date or one of a few words, is
   allowed when it holds no reference.
9. Nested structs go in `$defs`.
10. Every record and nested object has `additionalProperties: false`, except a
    map whose values share one schema. A type another tool co-writes, such
    as `tasks/task/v2`, names that tool's fields too. An object of several kinds names its kind in a field,
    such as a checker's `check`, and gathers each kind's `$defs` entry
    through `allOf`, where references are searched (rule 5). Each entry
    requires its fields when the kind field names it and refuses them
    otherwise, and the object has `unevaluatedProperties: false`.
11. Every property has a `description`. No property has a `title`.
12. No `$schema` key. Draft 2020-12, committed in canonical form.
13. A type whose records live in one folder may say so at the schema's top
    level in `x-board-folder`, a logical path that ends in `/` and may hold
    `{name}` placeholders, such as `/suites/{suite}/runs/`.
    `board put --new` with no folder writes there
    (architecture/paths/writes.md). It changes no record's validity.

14. Every string property is an inline enum or const, a reference, a `Prose`
    string, or a shared shape from `crates/board-plugin/shapes.json`. A
    `Prose` string carries `x-board-prose: true` and may add `minLength` and
    `maxLength`; any other string must equal a shared shape once its
    `description`, `title`, `default` and `examples` are removed. A property schema with no `type`
    that admits strings counts as a string. A meaning no shape holds gets a
    new shape in `board_plugin::shape`, never a local `pattern` or a lone
    `format`. A field named `urls` holds `Url` items, `mount` and `mounts`
    are references to `board/mount/v1`, and `remote` is a `Remote`. The
    rule also applies to each capability's `inputSchema` in a plugin's
    `plugin.json`, where a path is a `BoardPath` or a `MarkdownPath` in
    place of a reference, and an input named `agent` is an `AgentName`.

15. A reference field that names the record this one is part of carries
    `"x-board-part-of": true` beside `format: board-ref`, on `items` for a
    list, such as `tasks/task/v2`'s `parent`. A type whose records go with
    a whole they name carries `"x-board-goes-with-whole": true` at its top
    level, such as `plans/decision/v1` and `plans/question/v1`. Neither
    keyword changes any record's validity.

16. A reference field that must name a file in the record's own board
    carries `"x-board-local": true` beside `format: board-ref`, on `items`
    for a list, as on `tasks/task/v3`'s `refs`. The record stays
    valid, and `board check` and `board put` mark it degraded with
    `board::ref::through_mount` when such a reference resolves through a
    mount, naming the field and the mount. That code is one of the
    reference codes in the `TREE_CODES` list every plugin sees, so a
    plugin still reads the record, as it reads one with a dangling
    reference. A crossing between boards is an exchange message
    (docs/guide/exchange.md), and the record names its own copy.

`xtask/tests/shapes.rs` checks rules 1, 2, 5, 10, 11, 12 and 14 on every
committed record schema. It lists the schemas that break rules 1 to 12
today, until their plugins are ported. For rule 14 it lists each field by
record type and its pointer in a record (`-` for list items, `{key}` for map
values), as "until adopted", which the pull request that adopts the named
shape deletes, or as "local", with why the meaning belongs to one plugin.
The test fails on a subschema under a keyword it does not read, and on a
`$ref` to anything but an entry of `$defs`. The same test checks rule 14 on
each capability's `inputSchema` in every `plugins/*/plugin.json`, and lists
the fields that break it by `<plugin>.<capability>` and pointer in
`INPUTS` in `xtask/tests/shapes/exempt.rs`, as "until adopted" or "local".
`xtask/tests/shapes/inputs.json` records what each input schema admits,
without its annotations, so moving a field to a shared shape cannot change
what a capability accepts. A deliberate change to an input rewrites that
file with `SNAPSHOTS=overwrite`.

## Writing references

- Find the records that refer to a path with `board refs`, never by
  comparing path text in SQL. A link or a mount alias reaches the same entry
  under another path.
- A record that fails its schema, for any reason, contributes no references.
- A reference into a mount is read at the commit the mount pins, so it
  dangles until `board mount update`.
- A record in a mounted board can refer only to its own board, never to the
  board that mounts it.
- A JSON record is named without `.json`; `/a.json` dangles where `/a`
  resolves. A trailing `/` is `ref::malformed`.
- `put` refuses only `ref::malformed`. It writes a dangling or wrong-type
  reference and reports it.
- In frontmatter, an empty YAML key is null. Leave the key out instead.
- A capability input marks a path with `format: board-path`, not
  `board-ref`, so `board call` reads it relative to the prefix.

## Changing a folder

A schema put that differs from the held one is `board::schema::differs`,
since a changed type is a new version. `board plugin enable` replaces a
plugin's changed schema.

## Generating schemas in Rust

Built-in plugins generate schemas from structs with schemars, through
`board_plugin::shape`:

- `Tag<Self>` is the `$type` field; `Ref<T>` is a reference to a record type
  `T`, to a marker that lists several types, or to any entry when `T` is left
  out. Both are always inlined.
- `Prose`, `Date`, `Timestamp`, `Url`, `Digest`, `Glob`, `LogicalGlob`, `Summary`,
  `SessionId`, `Slug`, `Person`, `ObjectId`, `CommitName`, `CodeName`, `DottedVersion`, `Remote`, `BoardUri`, `Repository`, `Subject`, `TypeName`,
  `PathKey`, `PathTemplate`, `Pattern`, `ProgramName`, `CapabilityTarget` and `HostPath` are shared string
  shapes, and `Actor` and `Pinned` are shared object shapes. A `String` field takes one with
  `#[schemars(with = "Prose")]`, and a `urls` field with `#[schemars(with = "Vec<Url>")]`. `Digest` is `sha256:` and 64
  lowercase hex digits, such as an effect's id in a record. `Glob` is an SQLite GLOB pattern, which a
  plugin matches with GLOB in a query. `LogicalGlob` is a `Glob` that
  starts with `/`, such as a change's planned path. `Summary` is one line
  of at most `SUMMARY_WORDS`, 25, words. `Timestamp` is an RFC 3339
  date-time in UTC, ending in `Z`, such as a run's start. `SessionId` is `local_` and a
  lowercase uuid, `Slug` is lowercase words joined by `-`, `Person` is a
  slug or an email address, and `ObjectId` is a git object id of 40 or 64
  lowercase hex digits. `CommitName` is a commit named by 7 to 40 of
  its leading hex digits, such as a change's head. `CodeName` is a code Board or a
  plugin gives, an owner, an area and a reason joined by `::`, such as
  `board::ref::dangling`. `DottedVersion` is numbers separated by dots, such as
  a version rule's `at_least` or `1.99.1`. `Subject` is what a test or study concerns: an
  `owner/name` repository or a board path that starts with `/`. `TypeName` is a record type
  as `$type` names it, such as `changes/flow/v1`. `PathKey` is a logical path with no
  placeholder, where a reference cannot go, such as the key of an object. `PathTemplate` is a logical path that
  may hold `{name}` placeholders, which its reader fills in. `Pattern` is a regular
  expression in Rust's regex syntax, which only its reader compiles.
  `ProgramName` is a program a plugin declares: a file name `PATH` finds,
  such as `git`, other than `.` and `..`, or an absolute path other than
  `/`; a manifest parses its `program` through the same type. `CapabilityTarget`
  is a capability as `board call` names it, `<plugin>.<capability>`, such as
  `lint.handoffs`. `Remote` is a
  repository's identity form, as a `board/repo/v2` record holds it, such as
  `crumbkit/board` or `gitlab.com/example-org/app`. `BoardUri` is a
  `board://` URI that names a board by `~<id>` or by its origin's stored
  form, then a path in it, such as a foreign ref's `target`
  (architecture/records/foreign.md).
- `Actor` is who wrote or acted: `{session, program, person, agent}`, each part
  optional and at least one present. `agent` is the name the agent was
  given, as free text. Every field that names who acted is an `Actor`. `Pinned` is `{record, blob}`, a reference and the `ObjectId`
  it was read at. A `$defs` entry named like an object shape must equal it,
  and `xtask/tests/shapes.rs` checks that.
- Every hash Board defines is a `Digest`. The prefix names the
  algorithm, so a later Board can admit another by widening the pattern
  without a new type version. Git's own ids, such as commit ids, stay as
  git prints them. `shape::registry()` lists every
  shared shape by name, and `crates/board-plugin/shapes.json` is its golden.
- `BoardPath` is a logical path that a plugin's input takes, such as a
  change's `path`: a string that starts with `/`, with the `board-path`
  format that tells `board call` to read a flag without a leading `/` from
  the current directory. `MarkdownPath` is a `BoardPath` that ends in
  `.md`. Both are input shapes: the registry holds them, and the shapes
  lint admits them in a capability's input and refuses them in a record,
  where a path is a reference.
- `AgentName` is the name an agent was given, as a capability's `agent`
  input takes it: 1 to 4,096 characters that do not start or end with white
  space, refusing control characters, format characters, line and paragraph
  separators, and every character that Unicode lists as default-ignorable,
  such as Hangul fillers, the zero-width joiner U+200D and non-joiner
  U+200C, and variation selectors. It is an input shape too. A record
  keeps the name as `Prose` in its `Actor`.
- A reader wraps a stored enum field in `Open<E>`: `Known(E)` for a value
  `E` reads, or `Other` holding a value this Board does not know, such as
  one an edited copy of the schema admits, as written. It writes back what
  it read and has `E`'s schema.
- `Tag<R>` writes `R::TYPE` and reads only that string, so a record struct
  can derive `Serialize` and `Deserialize`.
- `schema_of` removes null from every optional field and drops an integer's
  `format`.
- `#[schemars(extend("x-board-folder" = "..."))]` on a record struct
  declares its folder.
- The committed schema files are goldens. A test fails when the generated
  schema differs by a byte; `SNAPSHOTS=overwrite` rewrites them.
