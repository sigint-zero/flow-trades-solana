# TODO

Where each task stands. Tasks are defined in `tasks.yaml`; the rules they prove are in `codex/`.

## The swap core (open-source/trades-solana/quote-and-swap-api.R42–R48)

- [ ] route-builder: the public route builder, typed routes, inputs handed in, the router config
      reader, and golden builds recorded from the pre-refactor `/swap`.
- [ ] core-crate: the server-free `flow-trades-core` crate under `crates/core`, standalone
      manifest, nothing client-specific, version 0.5.0 with a changelog.
