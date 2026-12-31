# Plugin processes

This file holds detail for docs/plugins.md. It says how long a call may run,
what environment a plugin's declared programs get, and how Board stops the
processes a plugin starts.

## Capability limits

A capability in `plugin.json` may set two fields of Board's own:

- `timeout`: whole seconds, from 1 to 3600. It sets the call's wall-clock
  ceiling in place of the 30-second default. Past it Board stops the call and
  any running declared program with `board::plugin::run_deadline`, while a
  declared program that passes its own `timeout` returns
  `board::plugin::program_timeout` to the Starlark code
  ([starlark.md](../starlark.md), Programs).
- `env`: names of variables, each made of ASCII letters, digits and `_`, not
  starting with a digit. Board passes each one it inherited to the programs
  the plugin runs, in addition to the variables it passes every plugin. A
  name that Board inherited no value for is left out. A name Board sets
  itself, such as `PATH` or `BOARD_CALL_DEPTH`, is refused.

A bad value is `board::plugin::bad_manifest`. `review.run` uses both, to give
an agent half an hour, and to read the agent command and its API key.

## Stopping a plugin's programs

board-plugin's process module runs each declared external program through
crumbkit-process. On Unix, the program leads a new process group; on Windows,
it runs in a job object, which Board ends whole and at once. Past a limit,
Board sends SIGTERM to the group, waits up to a second for the program to
exit, then sends SIGKILL to the group. When the program exits, Board kills
what is left in its group, including a `board` the program runs. A process
that should outlive the program leaves the group with `setsid`; `timeout`
leaves it too. Such a process that holds a pipe keeps Board reading for at
most a second after the program exits. On SIGINT, SIGTERM or SIGHUP, as on
Ctrl-C, Board sends the signal and then SIGCONT to every group it runs,
SIGKILL once each leader exits or a second later, and then stops. A signal
that was ignored when Board started stays ignored, and its programs inherit
the ignore, so `nohup board call` keeps Board and the programs it runs alive
on hangup.
