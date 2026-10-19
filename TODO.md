# TODO

Where each task stands. Tasks are defined in `tasks.yaml`; the rules they prove are in `codex/`.

## The swap core (open-source/trades-solana/quote-and-swap-api.R42–R48)

- [ ] route-builder: the public route builder, typed routes, inputs handed in, the router config
      reader, and golden builds recorded from the pre-refactor `/swap`.
  - [x] Specs `tests/golden_builds.rs` and `tests/router_config.rs`; 31 goldens recorded from
        today's `/swap` (18 direct venues, four 2-hop, two 3-hop at a fixed budget; one, two and
        three hops on the default budget; v0 and v1 pinned) by `examples/record_goldens.rs`;
        stubs of `flow_trades::build` and `RouterConfig::{from_account_data, load}`.
  - [x] `RouterConfig::load` and its parser `RouterConfig::from_account_data`, used by `main.rs`
        and the recorder.
  - [x] Typed routes: `Route::from_quote` resolves each hop's label once (`PoolType::from_label`).
  - [x] `RouteBuilder` holding the multi-hop builder, router wrap, hop floors and compute sizing,
        taking its inputs explicitly; `/swap` calls it and nothing else builds a swap. All 31
        goldens byte-identical.
  - [ ] Review: the first pass asked for goldens on the default budget (added); Pumpup's AMM
        still has none (no pool with liquidity on chain), and the config unit test edit needs sign-off.
- [ ] core-crate: the server-free `flow-trades-core` crate under `crates/core`, standalone
      manifest, nothing client-specific, version 0.5.0 with a changelog.
