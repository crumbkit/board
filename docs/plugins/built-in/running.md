# Running programs

This file holds detail for docs/plugins/built-in.md. It says how a built-in
plugin's `Host` starts programs and names the board's repository path.

- `run(process)` starts a program, such as git, gh or an agent, through
  board-plugin's process module, with `environment` and nothing else, so
  the program is identified as the built-in plugin through `BOARD_PLUGIN`
  and runs one call deeper through `BOARD_CALL_DEPTH`. It runs in the
  directory given, or in a new empty temporary directory, and reads the
  input given on stdin, with the variables in its `added` set over those
  of the same names. It leads its own process group. Every process
  still in that group is killed when the program exits, even while one of
  them holds its output open, past its deadline, past 16 MiB of stdout,
  or when Board gets SIGINT, SIGTERM or SIGHUP. On such a signal the group
  gets the signal and then SIGCONT, its leader up to a second to exit, and
  then SIGKILL, as a plugin's group does (docs/plugins/calling/processes.md). A process that leaves the group with `setsid` is not killed; if it
  holds the output open, Board drains it for up to a second after the
  program exits, even past the deadline. The temporary directory is left behind if a signal ends
  Board. It returns the exit code, stdout and the
  end of stderr, or why it did not start or was stopped.
- `run_hiding(process, hidden)` is `run` without the variables `hidden`
  names, such as model credentials that git and gh must not see; the
  other variables are kept. `run` is `run_hiding` hiding nothing, so a
  `Host` that starts processes its own way, such as a test's recording
  host, overrides `run_hiding` alone and serves both.
- `run_each_hiding(runs, hidden)` runs each process in `runs` as
  `run_hiding` does and returns their results in order; Board's own host
  runs up to 8 at a time on scoped threads, each under its own deadline.
- `board_root()` gives the repository path of the board the host acts on,
  the path `board refs /` gives as `location.board.repository`, without
  taking a snapshot. Only Board's own host names one; any other gives none.
