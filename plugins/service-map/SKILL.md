---
name: service-map
description: 'Publishes each repository''s needs and provides from mxv into the board and lists who needs what from whom. Use it after an mxv.toml changes, or to see which repositories depend on which.'
---

# service-map

## Publish a repository's needs and provides

1. Run `board service-map publish` from inside the repository's checkout.
   To read other checkouts, add `--repo <dir>` once for each. To read the
   checkout of every repository the board mounts under `/repos`, add
   `--mounted`.
2. Running it again is safe. A repository whose declarations did not change
   gets no new commit, and `written` and `removed` are 0.
3. A need or provide that a repository no longer declares is removed in the
   same commit. A repository that this run did not read keeps its records.

## List who needs what

- Run `board service-map list`. Each need has its `consumer`, `provider`,
  `from` and `status`. `unclaimed` lists each provide that no need names.
- Add `--repo <origin key>`, such as `--repo github.com/acme/harness`, for
  the needs that repository declares or is named by, and its own provides.
- `met`: the provider is published and provides `from`.
- `unknown_from`: the provider is published but does not provide `from`.
  Tell the person that the consumer names something the provider lacks.
- `unpublished`: no record of the provider is published. Publish the
  provider's checkout, or tell the person it is not on this machine.
- `contract`: a contract names the provider, and nothing resolves contracts
  yet.

## Codes

- `service-map::mxv::missing` or `service-map::mxv::too_old`: tell the
  person to install or upgrade mxv to the release the hint names.
- `service-map::mxv::unread` (a warning): mxv could not read the directory
  it names, for the mxv code it gives. That repository's records are
  unchanged. Tell the person the message.
- `service-map::mxv::warned` (a warning): mxv refused or ignored a table of
  that repository's `mxv.toml`. Tell the person the file, line and message.
- `service-map::mount::no_checkout` (a warning): the mount has no checkout
  on this machine, so it was skipped.
- `service-map::publish::no_directory`: pass `--repo` with an absolute
  directory, or run from inside the checkout.
- Any other code: tell the person the message.
