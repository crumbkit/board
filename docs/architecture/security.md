# Security

This doc states security limits that the other docs do not. The signing
design is in [writes/signing.md](writes/signing.md), and the write path is
in [writes.md](writes.md).

## A plan kept in a repository file

A plan record can keep its plan in a file of the change's repository
(plugins/changes/README.md, "A plan kept in a file"). The record names the
file's path and the git blob id the file held when the plan was sent. The
gates and `changes pr` read the current plan as the text of that blob, and
only while the change's head holds that blob at that path. The
owner-approval check reads each earlier revision's text by its blob id,
from wherever the clone holds that blob, whether or not the head holds it,
because an approval binds the blob and not the head.

The blob id is the only name Board keeps for the approved text. These
limits follow from that.

- **A SHA-1 blob id is only as strong as SHA-1.** In a repository that uses
  SHA-1 object ids, the 40-digit blob id is a SHA-1 hash. Someone who can
  make two files with the same SHA-1 hash could show the owner one text and
  later have the head hold the other under the same id. Git's
  collision-detecting SHA-1 refuses the known attacks, but SHA-1 is not
  collision-resistant in general. A repository that uses SHA-256 object
  ids gives 64-digit blob ids, which do not have this limit. Board accepts
  both lengths and does not check which hash the repository uses.
- **An approved blob that git removes lapses an approval of an earlier
  revision.** When the blob of an earlier revision is no longer in the
  clone, for example after a rebase and `git gc` pruned it, Board cannot
  read its text, so an approval of that revision lapses and the owner must
  approve again. An approval of the current revision reads no text and
  does not lapse; instead the gates and `changes pr`, which read the
  current plan at the head, cannot read it and fail closed. Keep the plan
  file's commit reachable, for example on the change's branch, until the
  change merges.
- **Git in the clone can return other bytes for a blob id.** Board reads a
  blob with `git cat-file blob <id>`, which honours git replace refs, and
  it does not check that the bytes it reads hash to the id. After
  `git replace <blob> <other>`, or after the loose object file of the blob
  is overwritten, the gates, `changes pr` and the owner-approval check read
  the other text while the record still names the approved blob. Both
  need a deliberate shell workaround in the clone, so under decision
  20261203T2223Z-b36a this is a stated limit, not a guarantee. The
  signature still binds the record and the blob id, which reads as the
  approved text in any other clone and on GitHub. The hardening, if it is
  wanted, is to run the reads with `--no-replace-objects` (or
  `GIT_NO_REPLACE_OBJECTS=1`), or to hash the bytes read with
  `git hash-object --stdin` and compare the result with the id.
