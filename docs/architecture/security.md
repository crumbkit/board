# Security

This doc states security limits that the other docs do not. The signing
design is in [writes/signing.md](writes/signing.md), and the write path is
in [writes.md](writes.md).

## A plan kept in a repository file

A plan record can keep its plan in a file of the change's repository
(plugins/changes/README.md, "A plan kept in a file"). The record names the
file's path and the git blob id the file held when the plan was sent. The
gates, `changes pr` and the owner's approval all read the plan as the text
of that blob, and only while the change's head holds that blob at that
path.

The blob id is the only name Board keeps for the approved text. Two limits
follow from that.

- **A SHA-1 blob id is only as strong as SHA-1.** In a repository that uses
  SHA-1 object ids, the 40-digit blob id is a SHA-1 hash. Someone who can
  make two files with the same SHA-1 hash could show the owner one text and
  later have the head hold the other under the same id. Git's
  collision-detecting SHA-1 refuses the known attacks, but SHA-1 is not
  collision-resistant in general. A repository that uses SHA-256 object
  ids gives 64-digit blob ids, which do not have this limit. Board accepts
  both lengths and does not check which hash the repository uses.
- **An approved blob that git removes lapses the approval.** The approval
  is judged against the text of the blob the record names. When that blob
  is no longer in the clone, for example after a rebase and `git gc`
  pruned it, Board cannot read the text, so the revision counts as
  unreadable and an approval of it lapses. This fails closed: the owner
  must approve again. Keep the plan file's commit reachable, for example on
  the change's branch, until the change merges.
