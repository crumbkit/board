# Plugins

This is the v0 design. docs/architecture.md says what is built, and PLAN.md
says what comes next.

The external plugin protocol is unstable in 0.1.0 and frozen in 0.2.0: its
four types and six of its codes may change, so an external plugin written
against 0.1.0 may need changes
([unstable interfaces](architecture/released/unstable.md)).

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
`version` is `MAJOR.MINOR.PATCH` in digits. The optional `alias` is one
word of lowercase ASCII letters, described under Plugin commands, as are the
optional `former_names` of a renamed plugin. The schemas compile under a mounted
board's rules. Breaking any of these is `board::plugin::bad_manifest`.

## Finding plugins

`board plugin list` prints every installed plugin, its capabilities, and
whether the board enables it. It exits 1 when an install is broken, an
enabled plugin is not installed, or an enabled plugin's schema is missing or
differs. `board plugin find` lists the capabilities of
working installs, filtered by capability name or by a `_meta` value.
[plugins/finding.md](plugins/finding.md) gives their columns, filters and
exit codes.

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
`true`. A list of strings is a flag given once for each item, and a path flag
may be relative ([plugins/calling/commands.md](plugins/calling/commands.md)).
With no flag, Board reads the whole input as JSON on stdin when the schema
admits a property that is not a flag, such as a list of objects. A schema
also admits properties it does not name, which no flag can give, unless it
sets `additionalProperties` to `false` and has no `patternProperties`.
Beside a flag, or for a capability whose schema admits only flag
properties, Board reads stdin only when a poll of up to 100 ms finds data,
so an unclosed pipe cannot hold the call up. When stdin holds a JSON
object, each flag replaces stdin's field of the same name, and stderr gets
one line naming the fields merged, such as
`note: Board merged stdin's field question with the flag --project`. Stdin that is not a JSON object is
left unread, and a `bad_input` refusal says why. Board reads no stdin for a
target nobody offers, which it refuses whatever the input.
`board call --capability <name>` takes no flags and always reads stdin. A string property's `enum` lists the flag's
values in its help. In a board, `board commands list`, `board schemas list`
and `board schemas show` also describe `call <plugin>.<capability>` for each
capability of each enabled plugin, with its flags. Its effects follow MCP's
hints and defaults: read-only with `readOnlyHint: true`, otherwise additive
with `destructiveHint: false` and destructive without it, idempotent with
`idempotentHint: true`, and open-world unless `openWorldHint` is `false`.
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
A built-in capability may reshape a near-miss input before its schema
judges it, such as `plans.ask` reading a question's fields given at the top
level, and the call's warnings name each field it moved or dropped.
Then Board:

1. checks that the board holds each schema the plugin ships, as `plugin list`
   does (`schema_missing`, `schema_differs`), so a record Board admits is one
   the plugin's own schema admits;
2. validates it against `inputSchema` (`board::plugin::bad_input`);
3. starts `run` in the plugin's directory (a program whose name holds `/` is
   found from there, any other through `PATH`), with an environment holding only
   `BOARD_CALL_DEPTH`, `BOARD_PLUGIN` (the plugin's name, or the outer
   plugin's when Board runs inside one) and `BOARD_BIN`, the Board nested
   calls run; `PATH`, `HOME`, `LANG`, `TZ`,
   `XDG_CACHE_HOME`, `XDG_DATA_HOME`, `XDG_CONFIG_HOME`, `BOARD_TIMINGS`,
   `BOARD_CALLER_DIR` and `BOARD_DAY_START` when set; and those its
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
6. validates `output` against `outputSchema` and prints it: as JSON in text
   mode, and with `--json` as `data` `{plugin, capability, output}` of a
   `board/call-report/v2`.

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
[plugins/processes.md](plugins/processes.md) has the detail.

A plugin calls another plugin only through `board call`, and reads Board's
`entries` only through `board query`, run as a child with its working directory
at `board.root`. It never opens Board's index. Board increments `BOARD_CALL_DEPTH` on each nested call (unset is
0) and refuses a call arriving at 8, or at a value that is not a whole number,
with `board::plugin::too_deep`.

## Plugin commands

Each plugin that the board Board runs as enables is also a command:
`board tasks available` runs exactly what
`board call tasks.available` runs. A manifest's `"alias": "gh"` adds a
second word, so board gh pr-create runs `board call github.pr-create`. A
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
capabilities. [plugins/share.md](plugins/share.md) explains `share`, and
[plugins/claude-code.md](plugins/claude-code.md) covers Claude Code mods,
with [the rules mod](plugins/rules-claude-code.md) and
[the plans mod](plugins/plans-claude-code.md).
