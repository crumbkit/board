# Unstable interfaces

released.json's `unstable` list names type ids and codes that a release ships
without freezing them, with a note saying until when. The test skips a
schema file, a report or a code that the list names, and the file does not
list them elsewhere. Each type the list names must be one of the external
plugin protocol's, and each code must be one of the protocol's codes, which
`PROTOCOL_CODES` in crates/board-cli/src/tests/released.rs lists.

In 0.1.0 the list holds the external plugin protocol, "unstable until
0.2.0": `board/plugin-manifest/v1`, `board/call/v1`,
`board/call-result/v1` and `board/error/v1`, and the codes about an
external plugin's process or its manifest: `board::plugin::bad_manifest`,
`bad_output`, `failed`, `not_started`, `timeout` and `too_large`. Three
external plugins test the protocol first, and 0.2.0 freezes it by emptying
the list. An external plugin written against 0.1.0 may need changes in
0.2.0. The other `board::plugin::` codes, such as `not_installed` and
`bad_input`, are frozen from 0.1.0, because Board returns them for built-in
plugins and to CLI users too. Built-in plugins' types, capabilities and
codes are frozen from 0.1.0.

Until a later release, the `changes/*` types change in place while the
changes plugin is ported, and Board's own `board/*` types, which the
released test skips, are not listed. The index may change freely.

After 0.1.1, `runs/suite/v1` gained an optional `kind` in place, because
the release had few users. `runs.migrate` adds it to existing suites.

After 0.1.5, `plans/decision/v1` gained an optional `decides` in place,
because the release had few users. A decision without it decides no
single entry, so an approval written before it lapses and is asked again.
A board whose `.board/types/` holds the 0.1.5 copy refuses a decision that
carries `decides` until `board plugin enable` replaces it.

After 0.1.9, `covers` in `priorities/list/v1` gained `foreign/ref/v1` in
place, beside the task and change types, because the release had few
users and an entry needs to cover work kept in another board. A board
whose `.board/types/` holds the 0.1.9 copy reports a covered foreign
reference as `board::ref::wrong_type` until `board plugin enable
priorities` replaces it.

After 0.1.9, `tasks/task/v3` gained an optional `stands_for` in place, a
local reference to a `foreign/ref/v1` that names a task in another board,
because the release had few users and a board needs to track that task
without moving it (the owner's decision to change the type in place).
released.json's entry for the type and its pinned pre-id blob in
crates/board-cli/src/tests/released/schema-blobs.txt are rewritten. Every
stored task stays valid. A board whose `.board/types/` holds the 0.1.9
copy refuses a task that carries `stands_for` until it holds the new one.

After 0.1.9, the projects plugin ships `projects/project/v1` unfrozen:
crates/board-cli/src/tests/released.rs names
`crates/board-plugin-projects/types/` in `UNFROZEN`, so the type changes
in place until Flightdeck's project view reads a real build (the owner's
decision to leave it unfrozen until then). `projects/proposal/v1`, which
`projects migrate` writes, sits in the same folder and is unfrozen by the
same entry. released.json lists the plugin's capabilities and codes, which
are frozen. The change that freezes the types removes the entry and lists
their schemas in released.json.

After 0.1.8, `runs/suite/v1` gained an optional `runner` and `standard`,
and each result of `runs/run/v1` an optional `task`, in place, because the
release had few users. The suite-loop skill's weekly run reads them. A
suite without `runner` is run by hand, and a result without `task` names
no task, so every stored record still validates. A board whose
`.board/types/` holds the 0.1.8 copies refuses a suite or a run that
carries them until `board plugin enable runs` replaces them.

After 0.1.1, the `blocks` of `plans/question/v1` and the `subject` of
`artifacts/artifact/v1` gained `tasks/task/v3` in place, beside
`tasks/task/v2`, because `tasks add` writes v3 tasks and the release had few
users. A board whose `.board/types/` holds the 0.1.1 copies reports a
reference to a v3 task as `board::ref::wrong_type` until
`board plugin enable` replaces them.

The map plugin's `map/layout/v1` changes in place until map increment 4
lands, because increments 3 and 4 add optional fields to it. The unstable
list cannot hold it, because the list accepts only the external plugin
protocol's types, so the released test skips
`crates/board-plugin-map/types/` through `UNFROZEN` in
crates/board-cli/src/tests/released.rs, as it skips the changes plugin's
types. The change that lands increment 4 removes that entry and lists the
type. `map.check` and the `map::` codes are listed as released, because the
increments only add capabilities and codes beside them.

After 0.1.5, `rules/rule/v1` gained an optional `judged_by` in place,
because the release had few users, and released.json's entry for it is
rewritten for the new shape. The `rules.report` capability prints
`rules/report/v2` in place of `rules/report/v1`, so its released entry is
rewritten too. Before any release carried it, `rules/report/v2` also
gained `suites[].groups`, `groups[].suites` and the group state `stale`,
and its entry was rewritten again. Board still ships the
`rules/report/v1` schema, unchanged, for readers that hold a report an
earlier Board printed, and released.json
keeps listing it. A board whose `.board/types/` holds the older copies
refuses rules calls with `board::plugin::schema_differs` until `board
plugin enable rules` replaces them. A Board older than this change refuses
a rule that names `judged_by`, because `rules/rule/v1` admits no field it
does not list, so no rule should name `judged_by` until every machine that
reads the board runs a Board with this change.

After 0.1.6, `rules/rule/v1` gained a second form of `show`, an object
`{"stage": ..., "agent": ...}` that registers the rule against a workflow
stage, and an optional `provides`, in place, for the same reason, and
released.json's entry for it is rewritten again. `provides` is required
only when `show` is an object, and `show` keeps every value it had, so every
existing rule stays valid. A program that reads the schema finds those
values at `/properties/show/anyOf/0/enum`, no longer at
`/properties/show/enum`. Board refuses a rules call with
`board::plugin::schema_differs` when its shipped schema differs from the
board's copy, so once one machine runs `board plugin enable rules` with this
change, an older Board on every other machine that reads the board refuses
every rules call, whether or not any rule registers against a stage. Every
machine should upgrade before any machine re-enables the rules plugin.

After 0.1.7, the `owed_by` of `rules/rule/v1` and of `controls/control/v1`
gained `github/pull/v2` in place, beside `github/pull/v1`, when github's
pull and issue records gained v2 types that name their repository record.
docs/architecture/released.md lets a reference's `x-board-type` list gain a
type in place, but the released test freezes that list in each schema's
shape, so released.json's entries for both are rewritten. Every existing
rule stays valid. A board whose `.board/types/` holds the older copies
reports an `owed_by` that names a v2 pull record as `board::ref::wrong_type`
until `board plugin enable rules` replaces them. `github.ref` still lists
the v1 types in its output's `type` enum, which it no longer reports.

After 0.1.9, the rule rows of `rules.for-path`, `rules.for-paths` and
`rules.check` gained an optional `shadows`, the path of the repository's
rule that a board rule hides, when those capabilities began reading the
rules a mounted repository holds itself. released.json lists the added
field, and the optional `warnings` list that `rules.for-path` and
`rules.for-paths` gained for a mount Board cannot read. A rule row's `rule`
can now name a path under a mount, such as
`/repos/board/rules/one-resolver`, which a reader that looked rules up only
under `/rules/` does not find there.

After 0.1.9, the rules plugin gained `rules/rule/v2`, which is
`rules/rule/v1` with the tree and exists checkers, as a new version,
because released.json freezes v1's shape. Board still ships v1's schema
unchanged and reads both. The `rules.report` capability prints
`rules/report/v3` in place of `rules/report/v2`, so its released entry's
`$type` is rewritten, as it was when v2 replaced v1; Board still ships the
v2 schema unchanged. The rule references of `boundary/boundary/v1` and
`boundary/crossing/v1` gained `rules/rule/v2` in place, which
docs/architecture/released.md allows, and their entries are rewritten
because the released test freezes that list in each schema's shape. A
board whose `.board/types/` holds the older copies refuses rules calls
with `board::plugin::schema_differs` until its copies are replaced. A
Board older than this change does not read a v2 rule, so its `board check`
marks the rule degraded.

Before any release shipped them, `rules/rule/v2` gained the contains
checker, a pattern checker's `except`, a budget's `lines` unit and its
`per` of `directory`, and `rules/report/v3` gained the `lacking` result,
each row's `lacking` list and the matching counts, in place. Their
released.json entries are rewritten, since no release listed the earlier
shapes.

The `--json` report of `board timing check`, `board/timing-check-report/v2`,
changes in place while the command timing budgets run silently in their first
week, because what that week shows may change the report's fields. The
released test leaves it out through the same `UNFROZEN` list, whose entries
match a report's `schema` as well as a schema file's path, and released.json
does not list its fields. The change that ends the silent week removes that
entry and lists the report.

After 0.1.10, Board no longer ships the map, service-map, places,
schedules and foreign plugins. released.json drops their types,
capabilities and codes, and the `UNFROZEN` entries for the map and
schedules types. `tasks/task/v3` loses `stands_for` and
`priorities/list/v1` loses `foreign/ref/v1` from `covers`, both in place,
because no record on any board the owner checked uses either; their
released.json entries and pinned pre-id blobs are rewritten. `tasks.add`
loses its `stands_for` input, `tasks.available` and `tasks.tree` lose
`through`, `priorities.list` loses `resolved`, and `projects.show` loses
`workspaces` and its task rows' `through`. The codes `tasks::stands_for::*`,
`tasks::foreign::bad_output` and `projects::stand_in::*` go. A board whose
`.board/types/` holds the 0.1.10 copies still admits a `stands_for` or a
covered foreign reference until `board plugin enable` replaces them, and
`board check` marks a record of a removed type degraded until it is
removed with `board rm`.
