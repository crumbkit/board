# Credential approval

This file holds detail for docs/architecture/writes.md, Credentials, and
extends docs/architecture/writes/effects.md.

`board put --allow-credential <rule>` ([scan](scan.md)) asks the owner
through a pending effect before a put stores what gitleaks finds as a
credential. The code is `crates/board-ops/src/effects/credential.rs`, and
`Board::approve_credentials` in `crates/board-ops/src/put/credential.rs`
calls it under the write's lock.

## The effect

When every finding's rule is allowed, Board builds a `board/effect/v1`
naming the board root, plugin `board`, op `put` and the landed path.

- Its `prior` is the blob the target file holds in the working tree,
  read under the write's lock, or none for a new file. In a board whose
  puts commit, that is HEAD's blob.
- Its `text` says `writes sha256:<hex> (<n> bytes)`, the SHA-256 and
  length of the exact bytes the put writes; `replaces blob <hex>` or
  `creates the file`; `lapses <time>`, 24 hours after Board asked, in UTC
  to the microsecond; each finding's rule, line and pointer; and the bytes
  as text, with each span gitleaks finds shown as
  `[redacted: <rule>, lines <a>-<b>, <n> bytes]`, so the owner sees how
  much each cut hides, including any non-secret lines inside it. A cut
  that joins overlapping findings of several rules names each rule.
- The redaction (`Gitleaks::redact_for_approval`) cuts the spans a
  refusal's `*` cuts, found by scanning the file alone. The put's scan
  also reads the new paths and the commit message after the file, so
  Board refuses with `board::put::credential`, before building an effect,
  unless each finding that scan counted lies, from its first line to its
  last, within one finding of the same rule that the redaction cuts, and
  a second scan of the cut text finds nothing. The effect never holds
  the credential.
- Bytes that are not UTF-8 refuse with `board::json::not_utf8`, and a text
  over 1 MiB with `board::json::too_large`, before anything is written,
  because the owner could not read what they approve.
- The effect's digest covers its text, and its id covers the digest and
  `prior`, so the owner's signature binds the bytes, the path, the blob
  they replace and the lapse time. The statement's layout and first line
  are those of every approval.

## The ask record

A re-run must find the lapse time Board asked with, so the personal board
keeps a copy of the effect last asked for each request at
`/effects/credential/<key>`. The key is the SHA-256 of the canonical JSON
of the board root, the landed path, `prior`, the bytes' SHA-256 and the
findings: everything the id covers except the lapse.

- Board uses the record only when the effect it rebuilds for this request
  with the record's lapse line equals the record, so its id recomputes,
  and the lapse is later than now and at most 24 hours after now by the
  Mac's clock.
- Otherwise Board builds a new effect lapsing 24 hours from now, so its id
  is new. The record is unsigned and only selects which signed effect to
  check, so an edited or forged record can point only at an approval the
  owner signed for this request, until its signed lapse.

## Asking and answering

- With no answer, Board releases the write's lock and writes the pending
  effect at `/effects/pending/<id>` and the ask record in one commit of the
  personal board, then refuses with `board::settings::asked`. Its `effect`
  field is the id, and its hint says to run `board answer <id> approve`,
  then the same put within 24 hours. An effect already pending, or one the
  owner answered meanwhile, is left as it is. Through a mount, the root
  board holds its own lock while the mounted board writes and may itself
  be the personal board, so the root files the pending effect, and after
  the write removes the ask record, once its lock is released.
- When Board asks again because an earlier approval no longer applies, the
  hint says why: the content at the path changed since Board asked (another
  ask record names the same bytes and path over another blob), or 24 hours
  passed.
- The answer signs the statement after Touch ID, as every approval does.
- The same put then finds the ask record and the approval, checks its
  signature against the allowed signers file, and writes, still under the
  lock that read `prior`. After the commit it removes the ask record, so
  the same request asks again with a new lapse. Once the put starts to
  change files, it removes the ask record even when its commit, or
  through a mount the move of the pin, then fails, and a re-run through a
  mount that finds the mounted commit made removes each ask record for
  those bytes at that path. When it cannot remove a record, the put
  report's `kept_asks` or the failed put's hint names it, and the command
  line warns.
- A refusal refuses with `board::settings::refused` while the ask record
  stands; once it is gone or lapsed, the same put asks again with a new
  effect. To approve the refused effect after all, the owner removes
  `/effects/seen/<id>` and runs the same put again, which files the
  effect again while its ask record stands, then answers it. A bad
  signature refuses with
  `board::settings::unsigned`. Other bytes, another path or another prior
  blob are another effect.
- Only the command line takes the flag, so a plugin's put never asks.

## Bounds

- One approval admits a write only while the path holds its prior blob
  and only before its signed lapse, which Board uses only when it is at
  most 24 hours after now. An agent that restores the ask record can
  replay the same bytes while the path holds its prior blob, or no file
  for a new one, until that lapse. A record lapsing later counts as
  absent, so no unsigned record extends an approval past 24 hours.
- `board answer` does not check a credential effect's lapse. If the owner
  approves a pending effect written by hand with a lapse months away, the
  approval is unusable until 24 hours before that lapse and then admits
  the put until the lapse. The effect does not record when Board asked,
  so the owner compares the lapse the statement shows with now and
  refuses an effect that lapses more than 24 hours from now.
- The lapse uses the Mac's clock.
- The digest in the effect's text is public: the personal board is
  pushed, so anyone who reads its remote can compute the SHA-256 of a
  guess. For a file whose other bytes they know and whose secret has low
  entropy, such as a short password in a known template, that confirms a
  guess offline. A token that gitleaks's prefixed rules find has too much
  entropy for this. Board keeps the plain SHA-256 so that the approval
  binds the bytes on any Mac with no key to keep; before storing a
  low-entropy secret with `--allow-credential`, the owner should prefer a
  secret store.
