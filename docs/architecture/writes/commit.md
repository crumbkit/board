# Committing a put

A put commits after its files are written. It takes git's `index.lock` when
it stages the commit, polling every 20 milliseconds. `board.lock` and every
`index.lock` wait, including the waits for staging again, share one deadline
that starts when the put begins, so a put refuses by that wait and never later.
A lock still held then refuses with `board::put::locked`; the first staging
does so before any file is written.

The commit holds a written file as executable when HEAD, the commit it is
built on, does, and as a plain file otherwise. The put never reads the bit
from the disk or the index, so a person's uncommitted `chmod` stays
uncommitted. A file that is missing on disk is written there with HEAD's bit,
also when the board does not commit its puts, and one that is there keeps its
mode.

Before it checks `--expect`, the put notes the HEAD it sees. If HEAD moved by
the time it moves HEAD itself, the put stages the same writes again on the new
HEAD and tries again, up to three more times. Before each try it compares,
for every path it wrote, the blob in the commit it is about to finish with the
blob in the HEAD it noted. A different blob means another program changed a
path the put overwrote, so the put refuses with `board::put::head_moved`.

The put also refuses with `board::put::head_moved` when HEAD still moves
after the third retry, and when the commit cannot be staged again, for example
because a merge began. In each case the files are already written and stay
uncommitted for the next sync to adopt.

To move HEAD, the put locks the branch, waiting within the same deadline if
another process holds it, and checks the branch still holds the commit the put
staged on. It then replaces git's index and only then moves the branch. An
index that cannot be written therefore leaves HEAD where it was, with
`board::put::failed` and the files for sync to adopt. A plain `git commit`
reads the index before it takes `index.lock` and HEAD after, so one that
straddles a put can still commit a tree without the put's files; this order
does not change that.

A board can name the oldest Board that may write it: [minimum.md](minimum.md).
