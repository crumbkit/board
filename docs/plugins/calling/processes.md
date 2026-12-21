# Plugin processes

This file holds detail for docs/plugins.md. It says how long a call may run,
what environment it gets, and how Board stops a plugin and the processes it
starts.

## Capability limits

A capability in `plugin.json` may set two fields of Board's own:

- `timeout`: whole seconds, from 1 to 3600. It replaces the 30-second limit for
  that capability, longer or shorter. Past it Board stops the plugin with
  `board::plugin::timeout`.
- `env`: names of variables, each made of ASCII letters, digits and `_`, not
  starting with a digit. Board passes each one it inherited, in addition to
  the variables it passes every plugin. A name that Board inherited no value
  for is left out. A name Board sets itself, such as `PATH` or
  `BOARD_CALL_DEPTH`, is refused.

A bad value is `board::plugin::bad_manifest`. `review.run` uses both, to give
an agent half an hour, and to read the agent command and its API key.

## Stopping a plugin

board-plugin's process module runs a plugin through crumbkit-process. On
Unix, the plugin leads a new process group; on Windows, it runs in a job
object, which Board ends whole and at once. Past a limit, Board sends SIGTERM
to the group, waits up to a second for the plugin to exit, then sends SIGKILL
to the group. When the plugin exits, Board kills what is left in its group,
including a `board` the plugin runs. A process that should outlive the plugin
leaves the group with `setsid`; `timeout` leaves it too. Such a process that
holds a pipe keeps Board reading for at most a second after the plugin exits.
On SIGINT, SIGTERM or SIGHUP, as on Ctrl-C, Board sends the signal and then
SIGCONT to every group it runs, SIGKILL once each leader exits or a second
later, and then stops. A signal that was ignored when Board started stays
ignored, and its plugins inherit the ignore, so `nohup board call` keeps
Board and its plugin running on hangup.

A nested Board leaves its plugin in the outermost plugin's group, which the
outermost Board signals. Past its own limit, a nested Board signals only its
plugin, so a `run` command must `exec` its final program or forward SIGTERM,
as `uv run` does.
