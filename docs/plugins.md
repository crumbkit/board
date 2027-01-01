# Plugins

This is the v0 design. docs/architecture.md says what is built.

Starlark is the only plugin path for Board. A plugin teaches Board a
higher-level construct, such as tasks, a reading list or a changelog. Each
built-in plugin is a Starlark folder under `plugins/<name>/` embedded into
Board at build time ([plugins/built-in.md](plugins/built-in.md),
[plugins/starlark.md](plugins/starlark.md)). A board can also hold its own
Starlark plugin code under `/plugins/<name>/`, run with `board plugin run`.
Board does not discover or spawn external subprocess plugins from a plugins
directory.

## Enabling

A board enables plugins by name in `.board/board.json`; a name that
is not a plugin name, or one listed twice, makes it `board::config::invalid`.
Board resolves plugins in four layers, highest precedence first:

1. **Board-local** (`/plugins/<name>/` inside the board repository), implicitly
   enabled for that board.
2. **User-global** (`$BOARD_PLUGINS_DIR`, `$XDG_CONFIG_HOME/board/plugins`, or
   `$HOME/.config/board/plugins`).
3. **Mounted plugin packs** — directories listed in `.board/board.json`'s
   optional `plugin_paths` array (for example,
   `["/repos/team-plugins/plugins"]`), evaluated in listed order. Each entry
   must be a distinct logical path other than `/` and outside `/.board`. When a
   pack path resolves inside a pinned git mount, Board reads plugin folders
   directly from the pinned commit's tree (never the mounted repo's working
   tree), guaranteeing pin immutability. Like board-local plugins, mounted pack
   plugins may not declare `programs`, `former_names`, or foreign-namespace
   `types`, and any symlink inside a pack plugin folder is refused. Mounted
   pack plugins require explicit opt-in via `board plugin enable <name>` (or
   listing `<name>` in `plugins`).
4. **Built-in** plugins shipped in the `board` binary.

Board never implicitly runs a plugin from a mounted board's tree.

`board plugin enable <name>` makes one put, which `commit_on_put` commits:

- Each shipped schema goes to `.board/types/`. A different one there is
  replaced and listed in `replaced`; `board check` lists records it degrades.
- Each other schema under `.board/types/<name>/` is removed and listed in
  `removed`. While a record in the board's own tree has its type, it is kept
  and listed in `kept` instead.
- `.board/board.json` names the plugin.

An equal schema is left, so enabling again writes nothing.
[plugins/lifecycle/updating.md](plugins/lifecycle/updating.md) says how a
plugin update proceeds and how a plugin migrates its records.

## The manifest

`plugin.json` is `board/plugin-manifest/v1`:

```json
{
  "$type": "board/plugin-manifest/v1",
  "name": "review",
  "version": "0.1.0",
  "description": "Review a brief and record the report.",
  "metadata": { "area": "review" },
  "types": ["review/report/v1"],
  "capabilities": [
    {
      "name": "run",
      "title": "Review a brief",
      "description": "Review a brief and write its report.",
      "inputSchema": { "type": "object" },
      "outputSchema": { "type": "object" },
      "annotations": { "readOnlyHint": false },
      "_meta": {}
    }
  ]
}
```

A plugin that ships a `SKILL.md` gives its frontmatter `description` the same
text as the manifest's `description`, the first thing an agent reads about the
plugin. That text says what the plugin does, when to use it, the first command
to run with its input, and where to learn more.

Plugin and capability names are lowercase ASCII letters, digits and hyphens.
The plugin's `metadata` is any JSON object, which `board plugin find` can
match. Each capability is an MCP Tool object (MCP 2025-11-25): `description`,
`inputSchema` and `outputSchema` are required, and `title`, `annotations`,
`_meta`, `timeout` and `env` are optional. Each schema's root is
`"type": "object"`. `annotations` holds only MCP's five hint keys. Board acts
only on `readOnlyHint` (architecture/performance/budgets.md), and
`board commands list` reports four of them as the capability's effects. `_meta`
is any JSON object. `icons` and `execution` are refused. `types` lists the
types whose schemas the plugin ships, at
`types/<namespace>/<kind>/v<n>.schema.json` in `plugins/<name>/`. Each type's
namespace is the plugin's name (or a former name), never `board`.
`board schemas show` prints each built-in plugin's type schemas in any
directory. The manifest refuses unknown fields. `version` is
`MAJOR.MINOR.PATCH` in digits. The optional `alias` is one word of lowercase
ASCII letters, described under Plugin commands, as are the optional
`former_names` of a renamed plugin and its `removed` capabilities. The
optional `programs` declares external programs a shipped plugin's Starlark
code may call through `board.run` ([plugins/starlark.md](plugins/starlark.md)).
The optional `check` names the capability `board check` calls, described under
Checks. The schemas compile under a mounted board's rules. Breaking any of
these is `board::plugin::bad_manifest`.

## Checks

A plugin reports findings that a schema cannot state, such as a loop whose
path names another cadence, through `board check`. Its manifest's `check`
names one capability whose `readOnlyHint` is true, lists each code it reports
with what it means, and lists the record types it reads:

```json
"check": {
  "capability": "findings",
  "codes": {
    "loops::loop::cadence_mismatch": "The cadence in a loop's path differs from its frontmatter cadence."
  },
  "types": ["loops/loop/v1", "loops/run/v1"]
}
```

Each code is `<plugin>::<area>::<reason>`. A capability the manifest lacks,
one whose `readOnlyHint` is not true, or a code outside the plugin is
`board::plugin::bad_manifest`. A plugin has one check and no severities.

`board check` calls the check of each built-in plugin that the root board
enables, with `{}`, after deciding its own entries. A mounted board's plugins
are never called. The capability returns `{"findings": [{"path", "code",
"says", "hint"}]}`, with `hint` optional. A finding makes `check` exit 1;
with a path, `check` keeps only findings at or beneath it. A call that is
refused or returns more than 16 MiB (`board::plugin::too_large`), a finding
whose code the manifest does not list, or one without a board path, gives one
failed item for the plugin (`board::plugin::bad_output` for a finding Board
refuses), and the other checks still run. Board keeps the first 1,000
findings of a check and notes how many it dropped. With a path, the limit
counts only the findings at or beneath that path.

`board check` reports one failed item coded `board::plugin::ambiguous` when a
plugin with a check has its name listed as a former name of another plugin.
`board check` says nothing about an enabled plugin that is not built into
Board; `board plugin list` lists it as `board::plugin::not_installed`.

`board check` runs the code built into Board for a built-in plugin, as every
call does, and never the board's copy at `/plugins/<name>/`
([plugins/starlark.md](plugins/starlark.md)). When the board holds a copy and
the check runs the plugin's code, or uses the findings it kept from it, it
warns with `board::plugin::customised`, which does not change the exit code.
It does not warn when a stale copy of one of the plugin's schemas stops the
plugin's code from running.

`board check` and built-in checks write nothing to the board. A call to a
built-in plugin replaces the board's stale copies of the plugin's schemas
with a commit, so `check` reports each stale or absent copy of a schema of an
enabled built-in plugin as one finding instead, coded
`board::plugin::schema_differs` or `board::plugin::schema_missing`, and does
not call that plugin's check. The finding's hint names a call that replaces
the copies: a capability of the plugin that only reads and takes no input,
such as `board call tasks.available`, or, for a plugin with no such
capability, any `board call` of the plugin with valid input. A check scoped
to a path reports only the copies at or beneath it, apart from the failed
check of a plugin whose check it did not call. A copy's own path is the one
`board ls` lists, such as `/.board/types/tasks/task/v3.schema`. A call made
during a check never replaces a copy; Board tells such a call apart by
`BOARD_CHECK=1`, read only when `BOARD_CALL_DEPTH` is set.

The index keeps each check's findings under the plugin's name and version,
its shipped Starlark code and Board build, the commit `HEAD` names, and a
digest of the path and blob of every entry of its `types`; an unchanged key
means no call. `HEAD` is in the key because a check may read history, as the
loops check reads `board log`, and a rewritten commit changes that history
while every entry stays the same. Any new commit therefore calls each check
once more. A check with no `types`, a scoped check, and a check that failed
are called every time. A check of one path does not update the findings that
the index keeps.

## Finding plugins

`board plugin list` prints every built-in plugin, its capabilities, and
whether the board enables it, and `board plugin find` lists the capabilities
of built-in plugins. [plugins/calling/finding.md](plugins/calling/finding.md)
gives their columns, filters and exit codes. A plugin's capabilities are
Starlark code Board runs itself: shipped by a built-in plugin, copied into a
board to customise, or the board's own
([plugins/starlark.md](plugins/starlark.md)).

Only enabled plugins can be called: naming one that is built in but not
enabled is `board::plugin::not_enabled`. `board call --capability <name>`
calls the one enabled plugin that offers a capability, so a plugin can use
another by ability. When more than one offers it, the call is
`board::plugin::ambiguous`, naming each. A plugin that is not built in is
`board::plugin::not_installed`. A capability that the named plugin lacks, or
that no built-in plugin offers, is `board::plugin::no_capability`; the
message lists what the named plugin offers, or the nearest offered name, and
so do its `fields` ([architecture/errors.md](architecture/errors.md)).

## Calling a capability

`board call <plugin>.<capability>` takes each top-level string, integer,
number or boolean property of the capability's `inputSchema` as a flag of the
same name, such as `--path /docs`, `--open false` or `--offset -1`, and
`board call <plugin>.<capability> -h` lists them. A bare boolean flag means
`true`. A text value may start with `-`, as `--proves '- a line'` does. A
list of strings is a flag given once for each item, and a path flag may be
relative ([plugins/calling/commands.md](plugins/calling/commands.md)). With
no flag, Board reads the input as JSON on stdin. A schema admits properties
it does not name, which no flag can give, unless it sets
`additionalProperties` to `false` and has no `patternProperties`. A call
given a flag reads stdin only with `--stdin` or `-`, and then sets the flags
over the JSON object on stdin
([plugins/calling/commands.md](plugins/calling/commands.md), Flags and
stdin). Board reads no stdin for a target nobody offers.
`board call --capability <name>` takes no flags and always reads stdin. A
string property's `enum` lists the flag's values in its help. In a board,
`board commands list`, `board schemas list` and `board schemas show` also
describe `call <plugin>.<capability>` for each capability of each enabled
plugin, with its flags. Its effects follow MCP's hints and defaults:
read-only with `readOnlyHint: true`, otherwise additive with
`destructiveHint: false` and destructive without it, idempotent with
`idempotentHint: true`, and open-world unless `openWorldHint` is `false`.
Only these commands read the manifests for it. They skip a plugin that is not
built in, and a board that does not open, with a note on stderr naming the
code. No flags and no stdin, a terminal on stdin, or stdin left unread, is
the input `{}`. An input property named like one of `board call`'s own flags
(`--json`, `--fields`, `--long`, `--full`, `--capability`, `--no-input` or
`--help`), or not made of lowercase letters, digits, `-` and `_`, is not a
flag and goes on stdin. Whitespace alone on stdin is no input. Bad input with
unread stdin holding data says why Board ignored it. Then Board:

1. refreshes the board's absent or stale copies of the plugin's shipped
   schemas unless a record needs the older copy
   ([plugins/lifecycle/updating.md](plugins/lifecycle/updating.md)), and checks
   that the board holds each schema (`schema_missing`, `schema_differs`,
   `schema_newer`);
2. validates the input against `inputSchema` (`board::plugin::bad_input`);
3. runs the capability's Starlark function in-process through the plugin's
   host, passing Board's environment variables (`BOARD_CALL_DEPTH`,
   `BOARD_PLUGIN`, `BOARD_BIN`, `BOARD_CHECK`, usage-log switches, and those
   the capability's `env` names) to nested calls and declared `programs`;
4. validates `output` against `outputSchema` (`board::plugin::bad_output`)
   and prints it: as text when stdout is a terminal, as canonical JSON when
   it is not, and with `--json`, terminal or not, as `data`
   `{plugin, capability, output, warnings}` of a `board/call-report/v2`.
   `warnings` lists each warning the call also prints on stderr, such as one
   for a write its `board.put` made.

The text form needs nothing from the plugin. An output with a string `line`
prints that line alone. Otherwise each field prints in name order, indented
two spaces a level: a value as `key: value`, a null not at all, an empty list
or object as `key: none`, a list as `key (n):` and one line per item, and an
object as `key:` and its own fields. A list item that is an object prints its
`path`, two spaces and the first of its `title`, `question`, `name` or
`line`; an item without a `path` or any of those prints as JSON on one line.
Hidden and control characters print escaped, such as `\n`.

A plugin's own refusal carries a code `<plugin>::<area>::<reason>` starting
with its own name, typed `fields`, and an optional `hint` (an empty hint
counts as none). Board reports that code with the plugin's fields plus
`plugin` and `stderr`, and uses the plugin's `hint` as the recovery. A
malformed code or an output that fails `outputSchema` is
`board::plugin::bad_output`. Board increments `BOARD_CALL_DEPTH` on each
nested call (unset is 0) and refuses a call arriving at 8, or at a value that
is not a whole number, with `board::plugin::too_deep`.

## Plugin commands

Each plugin that the board Board runs as enables is also a command:
`board tasks available` runs exactly what `board call tasks.available` runs,
and prints the same way. A manifest's `"alias": "t"` adds a second word, so
board t available runs `board call tasks.available`. A mounted board's
plugins provide none. A built-in plugin's name runs as `board call` even when
not enabled, so its refusal shows. `board -h` names up to six plugins;
`board tasks -h` lists capabilities.

[plugins/calling/commands.md](plugins/calling/commands.md) says how a word
resolves and what is refused.

## Skills

Board embeds each enabled plugin's skills in its binary, and
`board skills install` writes them into `~/.claude/skills`.
[plugins/lifecycle/skills.md](plugins/lifecycle/skills.md) says where a skill
lives, how the build embeds it, and how install and list treat each folder.

## Codes

`board::plugin::` `not_installed`, `no_capability`, `not_enabled`,
`bad_manifest`, `schema_missing`, `schema_differs`, `schema_newer`,
`ambiguous`, `alias_conflict`, `bad_input`, `bad_output`, `too_large`,
`too_deep`, the Starlark runtime codes
([plugins/starlark.md](plugins/starlark.md)), and the warning `former_name`.

## Writing a plugin

Every built-in plugin is a Starlark folder under `plugins/<name>/` with
`plugin.json`, `main.star`, and type schemas under `types/`
([plugins/starlark.md](plugins/starlark.md),
[plugins/built-in/writing.md](plugins/built-in/writing.md)). Each
`plugins/<name>/` README describes its records and capabilities.
[plugins/claude-code.md](plugins/claude-code.md) covers Claude Code mods,
with [the plans mod](plugins/plans-claude-code.md).
