# Credential approval

This file holds detail for docs/architecture/writes.md, Credentials, and
extends docs/architecture/writes/effects.md.

`board put --allow-credential <rule>` ([scan](scan.md))
asks the owner through a pending effect before a put stores what gitleaks
finds as a credential.

- When every finding's rule is allowed, Board builds a `board/effect/v1`
  naming the board root, plugin `board`, op `put` and the landed path. Its
  `text` says `writes sha256:<hex> (<n> bytes)`, the SHA-256 of the exact
  bytes the put writes, then each finding's rule, line and pointer, with
  each key that could be a credential shown as `*`. It never holds the
  credential. Its digest covers the text, so an approval
  admits only those bytes at that path.
- With no answer, Board releases the write's lock, writes the effect at
  `/effects/pending/<id>` in the personal board, writes nothing else, and
  refuses with `board::settings::asked`, whose `effect` field is the id and
  whose hint says to run `board answer <id> approve`, then the same put.
- The answer signs the statement after Touch ID, as every approval does.
- The same put then finds the approval, checks its signature, and writes.
  A refusal refuses it with `board::settings::refused`, and a bad signature
  with `board::settings::unsigned`. Other bytes are another effect.
- Only the command line takes the flag, so a plugin's put never asks.
- The digest in the effect's text is public: the personal board is
  pushed, so anyone who reads its remote can compute the SHA-256 of a
  guess. For a file whose other bytes they know and whose secret has low
  entropy, such as a short password in a known template, that confirms a
  guess offline. A token that gitleaks's prefixed rules find has too much
  entropy for this. Board keeps the plain SHA-256 so that the approval
  binds the bytes on any Mac with no key to keep; before storing a
  low-entropy secret with `--allow-credential`, the owner should prefer a
  secret store.
