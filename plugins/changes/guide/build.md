# Building a change

## Starting a builder

Once the plan is written, start a builder with a prompt whose first line is
the brief's `brief_line`, followed by the whole brief as `changes brief`
prints it now, as plain text. Read each rule in the brief's
`rules_left_out` with `rules.for-path`, since a rule left out for want of
room still applies. A UI change's brief lists its `mockups` and warns
`changes::ux::not_agreed` while one lacks the owner's decision.

A prototype's builder commits and pushes to `proto/<name>` after every
round with the owner, and edits only there.

## The write guard

With the `board-changes` mod installed, an edit of the repository by an
agent not started from a brief runs with a line of advice. Two kinds of
edit are refused: `changes::guard::board_record` refuses an edit of the
board config, a change record or a mount record, and
`changes::guard::unknown` refuses an edit in a known board's checkout that
the guard cannot check. Build from `changes brief` on the brief's change and
mount, after `advance` into `build`; a prototype's builder edits only on
`proto/<name>`. Change a board record through its command.

An Agent call whose prompt breaks the brief's shape gets advice in its
result after the agent returns; that check never blocks the call, so fix
the prompt for the next builder. The guard cannot see writes made through
Bash. The README's "The write guard" and "The brief check" give the codes.

## Attaching records

Attach every record you make with
`board -C <board> changes attach --path /changes/<name> --ref <path>`.
Set the commit under test with `--head <sha>` after each push, and the
check suite with `--suite <path>` when the change names none.

`next` and `advance` fill a missing route from CODEOWNERS and a missing
head from your checkout's branch, and `filled` names each value; attach
another to replace one. A `filled` line that starts `head not filled:` only
suggests the HEAD; attach it yourself when it is this change's work. The
README's "Filling" entry gives the cases.

Name the branch after the change. To open the pull request, run
`board -C <board> changes pr --path /changes/<name>`, which writes the body
to `changes/<name>/pr.md` in the board, then run this from the checkout in
place of the `gh pr create` that `changes pr` prints. `pr-create` refuses
without `--title` and `--body`:

```bash
board -C <board> github pr-create --change /changes/<name> \
  --title '<title>' --body "$(cat <board>/changes/<name>/pr.md)"
```

It pushes through the boundary check, opens the pull request and attaches
it. When its output has `change_note`, run the command the note gives.
Record any other GitHub issue or pull request with `board -C <board> github
ref --ref <owner>/<repo>#<number>` and attach it with `--ticket` or
`--pull`.
