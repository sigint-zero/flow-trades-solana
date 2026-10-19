# TODO

Where each task stands. Tasks are defined in `tasks.yaml`; the rules they prove are in `codex/`.

## The swap core (open-source/trades-solana/quote-and-swap-api.R42–R48)

- [ ] route-builder: the public route builder, typed routes, inputs handed in, the router config
      reader, and golden builds recorded from the pre-refactor `/swap`.
  - [x] Specs `tests/golden_builds.rs` and `tests/router_config.rs`; 33 goldens recorded from
        the pre-refactor `/swap` by `examples/record_goldens.rs`: 18 direct venues (all with a
        live funded pool; Pumpup's AMM has none), four 2-hop and two 3-hop at a fixed budget;
        seven on the builder's defaults, two sized by a DLMM walk; v0 and v1 pinned. Stubs of
        `flow_trades::build` and `RouterConfig::{from_account_data, load}`.
  - [x] `RouterConfig::load` and its parser `RouterConfig::from_account_data`, used by `main.rs`
        and the recorder.
  - [x] Typed routes: `Route::from_quote` resolves each hop's label once (`PoolType::from_label`).
  - [x] `RouteBuilder` holding the multi-hop builder, router wrap, hop floors and compute sizing,
        taking its inputs explicitly; process-wide inputs documented with setters and defaults;
        `/swap` calls it and nothing else builds a swap. All 33 goldens byte-identical.
  - [ ] Review: owner answered the first passes (setters satisfy R44, Pumpup's AMM unrecordable,
        `src/config.rs` left as on harness, default compute path now pinned); awaiting a PASS.
- [ ] core-crate: the server-free `flow-trades-core` crate under `crates/core`, standalone
      manifest, nothing client-specific, version 0.5.0 with a changelog.
  - [x] Spec `crates/core/tests/standalone.rs` (R42, R46, R48): a copy of the folder builds on
        its own, no server crate in its normal dependencies, no key, signing or submission in its
        sources, version 0.5.0 named in `CHANGELOG.md`. The root manifest is a workspace; the
        core is a stub at 0.0.0 inheriting its edition.
  - [x] Move pool, quote, execution, the route builder, the router config reader, the chain
        clock (`clock`), the account mirror and observed fees (`pool`) and `tx_version` into the
        core; the server re-exports them at their old paths and maps `TradeError` onto HTTP
        through its own `ApiError`. Goldens byte-identical, 697 unit tests green.
  - [x] Version 0.5.0 for the core and the server; `CHANGELOG.md` names the core and its public
        API, and that built bytes are unchanged.
  - [x] README: the workspace layout, linking the core, and the test commands.
  - [x] The owner ruled `tower-http` allowed transitively (it reaches every Solana RPC client
        through `reqwest`) and forbidden as a direct dependency; the spec says so, folded into
        its own commit. Every check passes.
  - [ ] Review: awaiting a PASS.
