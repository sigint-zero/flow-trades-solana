# Changelog

The swap core (`flow-trades-core`, `crates/core`) and the server (`flow-trades`) share one version
and are released together by tag. A change to the bytes of a transaction built from an unchanged
route is at least a minor version and is named here; the golden builds in
`tests/fixtures/golden` pin those bytes.

## 0.5.0

The swap core becomes its own library crate, `flow-trades-core`, and the server is built on it.
Transactions built from the same route are byte-identical to 0.4.0: the golden builds did not
change.

### The core

- A library with no HTTP server, database, metrics or Geyser dependency. Its manifest inherits
  nothing from the workspace, so `crates/core` builds wherever it is copied.
- It holds no key and never signs or submits: it returns unsigned transactions.
- Public API:
  - `quote::Quoter::new(registry, cache, rpc)` and `Quoter::quote(&QuoteRequest)`: exact-input
    quotes and route search, direct and through the SOL, USDC, USDT and PYUSD bridges.
  - `build::Route::from_quote(&QuoteResponse)`: the typed route, one `Hop` per pool with its
    `PoolType`.
  - `build::RouteBuilder::new(rpc, cache, registry, router)`, with `with_lookup_tables`,
    `with_known_fee_accounts` and `with_mint_programs`, and
    `RouteBuilder::build(&Route, &BuildParams) -> UnsignedSwap`: the router-wrapped unsigned v0
    or v1 transaction `/swap` returns, with its version, last valid block height, compute limit,
    priority fee and optional simulation.
  - `execution::router::RouterConfig::load(rpc, program_id)` and
    `RouterConfig::from_account_data`: a router deployment's fee rate, treasury and account
    layout.
  - `clock::note_slot` and `clock::note_block_time`: the slot and cluster clock from the caller's
    ingest lane; without them the core quotes at slot 0 on the wall clock.
  - `pool` (registry, cache, decoders, account mirror, observed fees), `execution` (venue
    executors, router wrap, v0 and v1 builders, simulation, lookup tables), `constants`,
    `error::TradeError` and `tx_version`.
- The process-wide inputs the quoter and builder read, each with its setter and compiled default,
  are listed in the `build` module documentation.

### The server

- Depends on the core and re-exports its modules at their old paths (`flow_trades::pool`,
  `quote`, `execution`, `build`, `constants`; `flow_trades::stream` for the clock, the account
  mirror, observed fees and `tx_version`), so the server's tests, benches and examples compile
  unchanged.
- `TradeError` no longer implements axum's `IntoResponse`: `flow_trades::error::ApiError` maps it
  onto its HTTP status and JSON body, and `handle_quote` and `handle_swap` return it.
