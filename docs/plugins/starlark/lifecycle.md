# Lifecycle of a run and of the review before a plugin is written

This file holds detail for docs/plugins/starlark.md. It gives the states of
one run of a plugin's starlark code and of the review before a plugin's code
is written to a board, who owns each state, the crash points, and the test
that shows each recovery. Board has one kind of plugin: every plugin runs the
same way, whether it ships in the binary, is a board's copy or is a board's
own plugin, and no state depends on who wrote or approved the code.

## A run

One run is one capability call that a plugin's starlark code serves.

| State | Meaning | Owner | Enters on | Leaves on |
| --- | --- | --- | --- | --- |
| chosen | Board picked the shipped source for a call, or the board's plugin or copy at `/plugins/<name>/plugin` for `board plugin run` | board-ops `starlark` | a call of the capability | load |
| loaded | The source (at most 256 KiB) is parsed on the caller's thread and the globals frozen; the thread's heap budget and deadline clock are reset, and the call's 30 s ceiling is set, or the caller's ceiling when it is earlier | board-plugin-runtime | parse succeeds | evaluation starts, or `board::plugin::code_invalid` |
| evaluating | The function runs; builtins read through the call's snapshot and queue writes after the reach check (protected paths, declared writes); the 2 s deadline clock pauses while the host answers, and the 30 s ceiling counts the whole call; `budget::measure` counts a value's levels as Board converts it | board-plugin-runtime | evaluation starts | return, error, memory refusal, deadline, ceiling or a value deeper than 128 levels |
| refused | A Starlark error, a cap (the ceiling as `run_deadline`, a deep value as `run_depth`), a reach refusal or the code's own `refuse` | board-plugin-runtime | any failure while evaluating | the queued writes and the heap are dropped and the call reports the code |
| returned | The function returned; its JSON is within the 16 MiB output limit | board-plugin-runtime | return | the output schema check |
| committing | The queued writes go to `Host::put_traced` as one batch whose commit ends `Board-Plugin: <name>@<blob>`, the code blob over `main.star` and every module it loads | board-ops put | the output schema admits the output and a write is queued | commit or put refusal |
| committed | One commit holds every queued write | board-tree | the commit succeeds | final |
| nothing written | The output schema or put refused, such as for a stale expect | board-ops | a refusal | final; the call reports the code |

Events: the capability call, each builtin call, each host answer (where the ceiling is checked), return, each deadline check, each memory charge, and each level `budget::measure` descends.

The caps a run meets are the 64 MiB heap (cap.diff), the 2 s evaluation deadline (raised by a capability's `timeout` to at most 30 s), 256 KiB of source, 200 call frames, 32 MiB of host data, 1,000 queued writes, 16 MiB of output, a nested-call depth of 8, a 30 s ceiling on the whole call shared by its nested starlark calls, and 128 levels of nesting in a value Board converts to JSON. They stop honest mistakes such as a loop over a huge range or a list that grows without end. They are not a security boundary: code written to break them can still crash the one board command that runs it.

A writing capability the code calls with `board.call` is outside this machine. It commits at once, during evaluating, with the calling plugin's trailer, and its commit stays when the run then ends in refused or nothing written.

## A review before a plugin is written

Review keeps harmful plugins out of a board. Board does not check for a review when a plugin runs, so this machine changes no state a run reads. It is listed here because it is the step that guards every write of a plugin's starlark source.

| State | Meaning | Owner | Enters on | Leaves on |
| --- | --- | --- | --- | --- |
| drafted | An agent has the new or changed record and source, not yet in the board | the writing agent | `board plugin copy` then an edit, or a new plugin | a brief is written |
| briefed | `/reviews/plugin-<name>-<blob8>/brief`, named after the first 8 characters of the code blob to be written, pins `main.star` at its blob in `subject` and names each module it loads with its blob in `focus` | the writing agent | `board put` of the brief | `board review run` |
| reported | A reviewer with no other context wrote `/reviews/plugin-<name>-<blob8>/report` | review plugin | `board review run` finishes | approve: written; changes: drafted again |
| written | The agent wrote the record and source, naming the report in its commit message | the writing agent | an approving report | an edit, which starts a new draft |

Board's own plugins skip this machine: their source is reviewed in their pull request.

## Crash points

1. A crash, kill or refusal while loaded or evaluating writes nothing the run queued, because writes are only queued. The thread's budget is reset at the next load, so a run that unwound past a cap cannot leave the next run with a spent budget. The ceiling a nested run set is restored to its caller's when the nested run ends, however it ends. A nested call that commits and then passes the ceiling keeps its commit, and the run is refused. A writing capability the run already called keeps its commit. Fault tests: `a_run_after_a_memory_refusal_on_the_same_thread_has_the_whole_heap_again` in `crates/board-plugin-runtime/src/run/tests.rs`, `a_run_after_a_memory_refusal_through_serve_passes` in `crates/board-plugin-runtime/src/serve/tests.rs`, and `a_called_capabilitys_commit_stays_when_the_run_is_refused_after_the_call` in `crates/board-cli/src/tests/plugin_starlark.rs`.
2. A panic inside starlark on the worker thread other than the memory unwind is caught when the thread is joined and reported as `board::plugin::run_failed`; nothing is written. A panic during parsing or `board plugin check`, on the caller's thread, ends that one board command with nothing written. Fault test: `a_panic_inside_a_builtin_is_refused_as_failed_and_writes_nothing` in `crates/board-plugin-runtime/src/serve/tests.rs`.
3. A crash during the commit leaves one commit or none, as for every put. An output the schema refuses is refused before the commit. Fault tests: `a_batch_with_one_invalid_record_writes_nothing_and_its_twin_writes_all` in `crates/board-ops/src/put/tests/batch.rs`, and `run_refuses_output_its_schema_refuses_before_it_commits_and_commits_output_it_admits` and `refuse_ends_the_run_with_the_plugins_own_code_and_nothing_it_queued_is_written` in `crates/board-cli/src/tests/plugin_starlark.rs`.
4. `board plugin copy` writes the record and the source in one batch with expect none, so a crash leaves both or neither, and a second copy over an existing one is refused. Fault test: `copy_writes_the_shipped_code_once_and_refuses_unknown_code_or_a_second_copy` in `crates/board-cli/src/tests/plugin_starlark.rs`.
5. A crash between the review report and the agent's write leaves the report and no plugin change; the agent writes again from the same code blob, which the report still covers. An edit to any module the code loads changes the code blob and so needs a new brief and report. A crash after the write and before anything else leaves the plugin written and reviewed. No fault test: Board runs no code in this step.

## Invariants

- No path with a `.board` segment, under `/effects/` or `/orders/`, or under a mount's own `effects/` or `orders/` is read or written by any plugin's code.
- A plugin's code writes only its plugin's own types, the types its record lists in `writes`, and `/plugins/<name>/data/`.
- Each commit a plugin's code causes carries one `Board-Plugin:` trailer naming the code blob that ran, over `main.star` and every module it loads: the commit of its queued writes, and each commit of a built-in capability it calls, unless the called plugin's own starlark code traces that commit. A process plugin that the code calls and that writes with its own `board put` commits without the trailer.
- No run writes an effect or asks the owner anything.
