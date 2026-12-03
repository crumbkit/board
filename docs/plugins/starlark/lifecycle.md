# Lifecycle of a run and a review

This file holds detail for docs/plugins/starlark.md. It gives the states of
one run of a plugin's starlark code and of a plugin's review, who owns each
state, the crash points, and the test that shows each recovery.

## A run

One run is one capability call that a plugin's starlark code serves.

| State | Meaning | Owner | Enters on | Leaves on |
| --- | --- | --- | --- | --- |
| chosen | Board picked the board's copy at `/plugins/<name>/plugin` or the shipped source, and its tier | board-ops `starlark` | a call of the capability | load |
| loaded | The source (at most 256 KiB) is parsed and the globals frozen; the thread's heap budget and deadline clock are reset | board-plugin-code | parse succeeds | evaluation starts, or `board::plugin::code_invalid`, or `board::plugin::code_deep` before compiling, or `board::plugin::parser_unavailable` when the parse thread cannot start |
| evaluating | The function runs; builtins read through the call's snapshot and queue writes after the tier check; the deadline clock stops while the host answers, and a 30 s ceiling counts the whole call | board-plugin-code | evaluation starts | return, error, memory refusal or deadline |
| refused | A Starlark error, a limit, a tier refusal or the code's own `refuse` | board-plugin-code | any failure while evaluating, or while Board writes a value's JSON | the queued writes and the heap are dropped and the call reports the code |
| returned | The function returned; its JSON is written within the 16 MiB output limit | board-plugin-code | return | the output schema check |
| committing | The queued writes go to `Host::put_traced` as one batch whose commit ends `Board-Plugin: <name>@<blob>` | board-ops put | the output schema admits the output and a write is queued | commit or put refusal |
| committed | One commit holds every queued write | board-tree | the commit succeeds | final |
| nothing written | The output schema or put refused, such as for a stale expect | board-ops | a refusal | final; the call reports the code |

Events: the capability call, each builtin call, return, each deadline check,
and each memory charge.

A writing capability the code calls with `board.call` is outside this
machine. It commits at once, during evaluating, with the calling plugin's
trailer, and its commit stays when the run then ends in refused or nothing
written. Only the owner tier can make such a call.

## A review

| State | Meaning | Owner | Enters on | Leaves on |
| --- | --- | --- | --- | --- |
| unreviewed | A board's plugin whose content differs from the shipped source and has no matching approval; lower tier | board-ops `starlark` | `board plugin copy` then an edit, or a new plugin | `board plugin review` |
| asked | A pending `plugin.review` effect showing the record and source is in the personal board | board-ops effects | `board plugin review` with no answer | the owner approves or refuses |
| reviewed | An approval whose digest matches the current record and source; owner tier | board-ops effects | approval | an edit of the record or source |
| remixed | The content changed after approval, so the approval no longer matches | nobody | an edit | treated as unreviewed at the next call |
| shipped | The board's copy equals the shipped source, or the board holds no copy; owner tier | the Board binary | `board plugin copy`, or removing the copy | an edit |

## Crash points

1. A crash, kill or refusal while loaded or evaluating writes nothing the run
   queued, because writes are only queued. The thread's budget is reset at
   the next load, so a run that unwound past a limit cannot leave the next
   run with a spent budget. A writing capability the run already called keeps
   its commit. Fault tests: `a_run_after_a_memory_refusal_on_the_same_thread_has_the_whole_heap_again`
   in `crates/board-plugin-code/src/run/tests.rs`,
   `a_run_after_a_memory_refusal_through_serve_passes` in
   `crates/board-plugin-code/src/serve/tests.rs`, and
   `a_called_capabilitys_commit_stays_when_the_run_is_refused_after_the_call`
   in `crates/board-cli/src/tests/plugin_starlark.rs`.
2. A panic inside starlark other than the memory unwind is caught at the
   evaluation boundary, which needs `panic = "unwind"`, and reported as
   `board::plugin::run_failed`; nothing is written. Fault test:
   `bolero_any_source_is_refused_with_a_code_or_runs_and_never_panics` in
   `crates/board-plugin-code/src/run/tests.rs`.
3. A crash during the commit leaves one commit or none, as for every put. An
   output the schema refuses is refused before the commit. Fault tests:
   `two_lines_of_one_batch_that_give_one_id_are_refused_and_write_nothing` in
   `crates/board-ops/src/put/tests/id.rs`, and
   `run_refuses_output_its_schema_refuses_before_it_commits_and_commits_output_it_admits`
   and `refuse_ends_the_run_with_the_plugins_own_code_and_nothing_it_queued_is_written`
   in `crates/board-cli/src/tests/plugin_starlark.rs`.
4. A crash after `board plugin review` wrote the pending effect and before it
   replied: the rerun finds the same pending effect by its digest and writes
   no second one, as `decide` does. Fault test:
   `two_reviews_of_the_same_content_leave_one_pending_effect_and_an_edit_asks_again`
   in `crates/board-cli/src/tests/plugin_starlark.rs`.
5. `board plugin copy` writes the record and the source in one batch with
   expect none, so a crash leaves both or neither, and a second copy over an
   existing one is refused. Fault test:
   `copy_writes_the_shipped_code_once_and_refuses_unknown_code_or_a_second_copy`
   in `crates/board-cli/src/tests/plugin_starlark.rs`.

## Invariants

- No path with a `.board` segment, under `/effects/` or `/orders/`, or under
  a mount's own `effects/` or `orders/` is read or written by a plugin's
  code in either tier.
- A lower-tier plugin never causes a write through a nested call.
- Each commit a plugin's code causes carries one `Board-Plugin:` trailer
  naming the blob that ran: the commit of its queued writes, and each commit
  of a built-in capability it calls, unless the called plugin's own
  starlark code traces that commit. A process plugin that the code calls and
  that writes with its own `board put` commits without the trailer.
