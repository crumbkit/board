# Plugins

This is the v0 design. docs/architecture.md says what is built.

The external plugin protocol is unstable: its types and codes may change
in any release, so an external plugin written against one release may need
changes for the next.

A plugin teaches Board a higher-level construct, such as tasks, a reading list
or a changelog. It is compiled into Board
([plugins/built-in.md](plugins/built-in.md)), or installed as a separate
program that Board starts, talking JSON over stdin and stdout and reading
the board through `board query`. This file gives the contract both meet.

## Installing and enabling

A plugin is a directory on this machine, at
`$XDG_DATA_HOME/board/plugins/<name>/` (by default
`~/.local/share/board/plugins/<name>/`), holding `plugin.json` and its code. The
directory may be a symlink, so a plugin can be installed from a checkout. A
release ships no plugin archive; `bin/install-check` installs a released `board` and runs init, enable, put and
call. A
board enables plugins by name in `.board/board.json`; a name that is not a
plugin name, or one listed twice, makes it `board::config::invalid`. Board never
runs a plugin from a board's tree.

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
  "run": ["bin/review"],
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
`_meta`, `timeout` and `env` are optional. Each schema's root is `"type": "object"`. `annotations`
holds only MCP's five hint keys. Board acts only on `readOnlyHint`
(architecture/performance/budgets.md), and
`board commands list` reports four of them as the capability's effects. `_meta`
is any JSON object. `icons` and `execution` are refused. `types` lists the
types whose schemas the plugin ships, at `types/<namespace>/<kind>/v<n>.schema.json`
in its directory. Each type's namespace is the plugin's name (or, for a
built-in plugin, a former name), never `board`. `board schemas show`
prints each built-in plugin's type schemas in any directory. The manifest refuses
unknown fields. An installed plugin's `name` equals its directory's name, and
ships each type's schema; `check` and `put` check only the content.
They accept a manifest with no `run` only when its `name` is one of the
plugins built into that Board; every other manifest must name its program
in `run`, and installing a plugin refuses one without it.
`version` is `MAJOR.MINOR.PATCH` in digits. The optional `alias` is one
word of lowercase ASCII letters, described under Plugin commands, as are the
optional `former_names` of a renamed plugin and its `removed` capabilities.
The optional `check` names
the capability `board check` calls, described under Checks. The schemas
compile under a mounted board's rules. Breaking any of these is
`board::plugin::bad_manifest`.

## Checks

A plugin reports findings that a schema cannot state, such as a loop
whose path names another cadence, through `board check`. Its manifest's
`check` names one capability whose `readOnlyHint` is true, lists each code
it reports with what it means, and lists the record types it reads:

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

`board check` calls the check of each plugin built into Board that the
root board enables, with `{}`, after deciding its own entries. An
installed plugin's check is a program, so `board check` never starts it.
It lists the findings the index keeps for that check when their key, below,
is current, and otherwise warns with `board::check::plugin_not_run`, which
names the plugin and does not change the exit code.
`board plugin findings [PATH]` calls the check of each installed plugin the root board enables,
lists and keeps its findings as `board check` does a built-in plugin's,
lists no entry, and exits 1 on a finding or a failed check. A mounted
board's plugins are never called. The capability returns `{"findings": [{"path", "code", "says",
"hint"}]}`, with `hint` optional. A finding makes `check` exit 1; with a
path, `check` keeps only findings at or beneath it. A call that is refused,
times out or returns more than 16 MiB, a finding whose code the manifest
does not list, or one without a board path, gives one failed item for the
plugin, coded as the call failed (`board::plugin::bad_output` for a
finding Board refuses), and the other checks still run. Board keeps the
first 1,000 findings of a check and notes how many it dropped. With a path,
the limit counts only the findings at or beneath that path.

`board check` reports one failed item for an enabled plugin that it cannot
run:

- `board::plugin::bad_manifest`: the plugin is not built into Board, and
  Board refuses its manifest, so it cannot tell whether the plugin has a
  check.
- `board::plugin::duplicate`: the plugin is built into Board and also
  installed, and at least one of the two copies has a check, or Board refuses
  the installed copy's manifest.
- `board::plugin::ambiguous`: the plugin has a check, and another plugin
  lists its name as a former name.

`board check` says nothing about an enabled plugin that is not installed.
`board plugin list` lists it as `board::plugin::not_installed`.

`board check` runs the code built into Board for a built-in plugin, as
every call does, and never the board's copy at `/plugins/<name>/`
(docs/plugins/starlark.md). When the board holds a copy and the check runs
the plugin's code, or uses the findings it kept from it, it warns with
`board::plugin::customised`, which does not change the exit code. It does
not warn when a stale copy of one of the plugin's schemas stops the plugin's
code from running, or when the call is refused because another installed
plugin has the plugin's name or lists it as a former name.

`board check` and the checks built into Board write nothing to the board.
An installed plugin's check is a program, and Board does not stop it from
writing. A call to a built-in plugin
replaces the board's stale copies of the plugin's schemas with a commit, so
`check` reports each stale or absent copy of a schema of an enabled
built-in plugin as one finding instead, coded
`board::plugin::schema_differs` or `board::plugin::schema_missing`, and
does not call that plugin's check. The finding's hint names a call that
replaces the copies: a capability of the plugin that only reads and takes
no input, such as `board call tasks.available`, or, for a plugin with no
such capability, any `board call` of the plugin with valid input. A
check scoped to a path reports only the copies at or beneath it, apart
from the failed check of a plugin whose check it did not call. A copy's
own path is the one `board ls` lists, such as
`/.board/types/tasks/task/v3.schema`. A call
to a built-in plugin made during a check, such as a
`board call tasks.available` that an installed plugin's check runs, never
replaces a copy. While the board holds a stale or absent copy of one of
that plugin's schemas, the call is refused with the same code and hint.
Board tells such a call apart by `BOARD_CHECK=1`, which each plugin that
a check calls gets. Board reads that variable only in a Board that a
plugin call started, as `BOARD_CALL_DEPTH` shows, and only the value
`1`. Set in a person's own shell, it changes nothing.

If the board lacks an installed plugin's schema, or its copy differs
from the plugin's schema, `board plugin findings` still runs that plugin's
check, and `board check` still lists its kept findings.
It prints a warning to standard error that names the schema and the
command to write the plugin's schema into the board. The warning does
not change the exit code. If the board's `refuse` list includes the
warning's code, `board plugin findings` reports the plugin as failed and
does not run its check. `board check` gives no warning for a schema that a newer
Board wrote, or for a plugin that has no check.

The index keeps each check's findings under the plugin's name and version,
its code, the commit `HEAD` names, and a digest of the path and blob of
every entry of its `types`; an unchanged key means no call. `HEAD` is in the key
because a check may read history, as the loops check reads `board log`,
and a rewritten commit changes that history while every entry stays the
same. Any new commit therefore calls each check once more. A check with no
`types`, a scoped check, and a check that failed are called every time. A
check of one path does not update the findings that the index keeps. In the
key, a built-in plugin's code is the code it ships and the Board build, and
an installed plugin's is its directory and its manifest. An installed plugin
whose program changes while both stay the same keeps its findings.

## Finding plugins

`board plugin list` prints every installed plugin, its capabilities, and
whether the board enables it, and `board plugin find` lists the capabilities
of working installs. [plugins/calling/finding.md](plugins/calling/finding.md)
gives their columns, filters and exit codes. A plugin's capabilities can be
starlark code Board runs itself: shipped by a built-in plugin, copied into a
board to customise, or the board's own
([plugins/starlark.md](plugins/starlark.md)).

Only enabled plugins can be called: naming one that is installed but not
enabled is `board::plugin::not_enabled`. `board call --capability <name>` calls
the one enabled plugin that offers a capability, so a plugin can use another by
ability. When more than one offers it, the call is
`board::plugin::ambiguous`, naming each. A broken install offers nothing. A
plugin that is not installed is `board::plugin::not_installed`. A capability
that the named plugin lacks, or that no installed plugin offers, is
`board::plugin::no_capability`; the message lists what the named plugin
offers, or the nearest offered name, and so do its `fields`
([architecture/errors.md](architecture/errors.md)).

## Calling a capability

`board call <plugin>.<capability>` takes each top-level string, integer,
number or boolean property of the capability's `inputSchema` as a flag of the
same name, such as `--path /docs`, `--open false` or `--offset -1`, and
`board call <plugin>.<capability> -h` lists them. A bare boolean flag means
`true`. A text value may start with `-`, as `--proves '- a line'` does.
A list of strings is a flag given once for each item, and a path flag
may be relative ([plugins/calling/commands.md](plugins/calling/commands.md)).
With no flag, Board reads the input as JSON on stdin. A schema admits
properties it does not name, which no flag can give, unless it sets
`additionalProperties` to `false` and has no `patternProperties`. A call
given a flag reads stdin only with `--stdin` or `-`, and then sets the flags
over the JSON object on stdin
([plugins/calling/commands.md](plugins/calling/commands.md), Flags and
stdin). Board reads no stdin for a target nobody offers.
`board call --capability <name>` takes no flags and always reads stdin. A
string property's `enum` lists the flag's values in its help. In a board, `board commands list`, `board schemas list`
and `board schemas show` also describe `call <plugin>.<capability>` for each
capability of each enabled plugin, with its flags. Its effects follow MCP's
hints and defaults: read-only with `readOnlyHint: true`, otherwise additive
with `destructiveHint: false` and destructive without it, idempotent with
`idempotentHint: true`, and open-world unless `openWorldHint` is `false`.
A capability of an installed plugin, which is not built into Board, also
runs a program, whatever its hints say: it is never read-only, so with
`readOnlyHint: true` it is additive, and it is open-world. A built-in
plugin shadows an installed plugin of its name.
Only these commands read the manifests for it. They skip a plugin they
cannot read, and a board that does not open, with a note on stderr naming
the code.
No flags and no stdin, a terminal on stdin, or stdin left unread, is
the input `{}`. An
input property named like one of `board call`'s own flags (`--json`, `--fields`,
`--long`, `--full`, `--capability`, `--no-input` or `--help`), or not made of
lowercase letters, digits, `-` and `_`, is not a flag and goes on stdin.
Whitespace alone on stdin is no input.
Bad input with unread stdin holding data says why Board ignored it.
Then Board:

1. checks that the board holds each schema the plugin ships, as `plugin list`
   does (`schema_missing`, `schema_differs`), so a record Board admits is one
   the plugin's own schema admits; for a built-in plugin it first refreshes
   the board's absent or stale copies unless a record needs the older copy
   ([plugins/lifecycle/updating.md](plugins/lifecycle/updating.md));
2. validates it against `inputSchema` (`board::plugin::bad_input`);
3. starts `run` in the plugin's directory (a program whose name holds `/` is
   found from there, any other through `PATH`), with an environment holding only
   `BOARD_CALL_DEPTH`, `BOARD_PLUGIN` (the plugin's name, or the outer
   plugin's when Board runs inside one) and `BOARD_BIN`, the Board nested
   calls run; `PATH`, `HOME`, `LANG`, `TZ`,
   `XDG_CACHE_HOME`, `XDG_DATA_HOME`, `XDG_CONFIG_HOME`, `BOARD_TIMINGS`,
   `BOARD_CALLER_DIR`, `BOARD_DAY_START`, `XDG_STATE_HOME`, `TRACEPARENT`,
   `TRACESTATE` and `BOARD_USAGE_LOG` when set, the last four so that a
   Board the plugin runs writes to the same usage log, or to none when it
   is off; every variable whose name is ASCII capital letters, digits
   and underscores ending in `_USAGE_LOG`, such as `TREW_USAGE_LOG`, so a
   plugin that is a tool of its own reads its own usage-log switch
   without its capability's `env` naming it
   ([architecture/usage-log.md](architecture/usage-log.md)); `BOARD_CHECK`, set
   to `1`, in a call that `board check` makes (Checks, above); and those its
   capability's `env` names;
4. writes one request to the plugin's stdin:

   ```json
   {
     "$type": "board/call/v1",
     "capability": "available",
     "input": { "repo": "/" },
     "board": { "root": "/Users/me/board" }
   }
   ```

5. reads exactly one document from the plugin's stdout: `board/call-result/v1`
   holding `output`, or `board/error/v1` holding `code`, `message`, typed
   `fields` and an optional `hint`;
6. validates `output` against `outputSchema` and prints it: as text when
   stdout is a terminal, as canonical JSON when it is not, and with
   `--json`, terminal or not, as `data`
   `{plugin, capability, output, warnings}` of a `board/call-report/v2`.
   `warnings` lists each warning the call also prints on stderr, such as one
   for a write its `board.put` made.

The text form needs nothing from the plugin. An output with a string `line`
prints that line alone. Otherwise each field prints in name order, indented
two spaces a level: a value as `key: value`, a null not at all, an empty
list or object as `key: none`, a list as `key (n):` and one line per item,
and an object as `key:` and its own fields. A list item that is an object
prints its `path`, two spaces and the first of its `title`, `question`,
`name` or `line`; an item without a `path` or any of those prints as JSON
on one line. Hidden and control characters print escaped, such as `\n`.

A plugin exits 0 with a result, or 1 with an error whose code is
`<plugin>::<area>::<reason>`, starting with its own name. Board reports that
code as its own, with the plugin's fields plus `plugin` and `stderr`, the end
of the plugin's stderr; Board adds no other key. The plugin's `hint`, a
sentence saying what to try next, becomes the failure's `hint` recovery; an
empty hint counts as none. A built-in's `PluginError` takes it as `hint`. Any
other answer on stdout is `board::plugin::bad_output`; a non-zero exit without
an error document, or a signal, is `board::plugin::failed`. A `run` program
that cannot be started is `board::plugin::not_started`. Stderr is for logs;
Board shows its last 64 KiB when the call fails. A call has 30 seconds, or its
capability's `timeout`, and 16 MiB of stdout; past either, Board stops the
plugin with `board::plugin::timeout` or `board::plugin::too_large`. A `run`
command must `exec` its final program or forward SIGTERM.
[plugins/calling/processes.md](plugins/calling/processes.md) has the detail.

A plugin calls another plugin only through `board call`, and reads Board's
`entries` only through `board query`, run as a child with its working directory
at `board.root`. It never opens Board's index. Board increments `BOARD_CALL_DEPTH` on each nested call (unset is
0) and refuses a call arriving at 8, or at a value that is not a whole number,
with `board::plugin::too_deep`.

## Plugin commands

Each plugin that the board Board runs as enables is also a command:
`board tasks available` runs exactly what
`board call tasks.available` runs, and prints the same way. A manifest's `"alias": "t"` adds a
second word, so board t available runs `board call tasks.available`. A
mounted board's plugins provide none. A built-in plugin's name runs as
`board call` even when not enabled, so its refusal shows. `board -h`
names up to six plugins; `board tasks -h` lists capabilities.

[plugins/calling/commands.md](plugins/calling/commands.md) says how a word
resolves and what is refused.

## Skills

Board embeds each enabled plugin's skills in its binary, and
`board skills install` writes them into `~/.claude/skills`.
[plugins/lifecycle/skills.md](plugins/lifecycle/skills.md) says where a
skill lives, how the build embeds it, and how install and list treat each
folder.

## Codes

`board::plugin::` `not_installed`, `no_capability`, `not_enabled`, `bad_manifest`,
`schema_missing`, `schema_differs`, `ambiguous`, `duplicate`, `alias_conflict`,
`bad_input`, `bad_output`, `failed`, `not_started`, `timeout`,
`too_large`, `too_deep`, and the warning `former_name`.

## Writing a plugin

A new plugin is a built-in crate, never a Python program
([plugins/built-in/writing.md](plugins/built-in/writing.md)). Each `plugins/<name>/` README describes its records and
capabilities.
[plugins/claude-code.md](plugins/claude-code.md) covers Claude Code mods,
with [the plans mod](plugins/plans-claude-code.md).
