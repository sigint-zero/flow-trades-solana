# Research — The swap core as a library

**Date:** 2026-10-19
**By:** aron (Claude)
**Status:** adopted (R42–R48)
**Question:** What must trades-solana expose so that another Rust program can quote, route and build exactly the swaps `/swap` builds, without running the server?

## TL;DR

The owner directed on 2026-10-19 that the managed Solana daemon use trades-solana's routing
system: its venues, executors, route search and router wrap. The managed side of that design is
`managed/sol-daemon/swap-execution` research 2026-10-19-shared-swap-core. This file is what
trades-solana itself changes. Nothing in it is managed-specific, and any integrator could use the
result.

Today half the system is a library and half is not. `Quoter`, the pool decoders, the 21
executors, `wrap_swap` and the transaction builders are public and work without the server, and
the tests already use them that way. But the multi-hop builder, the router wrap with its fee
accounts, compute sizing and the quote-to-build glue live in private functions in `api/swap.rs`
that take the whole server state. The crate also always pulls in axum, SQLite, Prometheus and
Geyser, and several facts a quote depends on are process globals that only the stream fills.

The design:

1. Split the crate into a workspace: `flow-trades-core`, a library with no HTTP, database,
   metrics or Geyser dependency, and the `flow-trades` server built on it.
2. Move the builder into the core as one public function that turns a typed route, a wallet and
   build parameters into an unsigned transaction. `/swap` calls it and nothing else builds swaps.
3. Make quotes typed. A route is a list of hops naming their pool type, not a label parsed back
   from a string.
4. Hand in everything a quote or build depends on through explicit handles: chain clock and slot,
   router config, lookup tables, blockhash, fee tiers.
5. Publish the router-config reader as a core function, so every client reads fee and treasury
   the same way.
6. Version the core with tags and keep golden builds: recorded pool states and quotes whose
   transaction bytes are checked in, so any change to what a swap contains is deliberate.

The server's behaviour does not change. Every rule in this spec still holds, and the split is
proved by the goldens being byte-identical before and after.

Undecided: whether process-wide caches become per-instance or stay global with setters; whether
the swap-stream parser joins the core; and how the WSOL cleanup squares with R31.

## Findings

### What is a library today (read from source at `de3e09c`)

`src/lib.rs` declares 11 public modules and re-exports `Quoter`, `QuoteRequest`, `QuoteResponse`,
`PoolRegistry`, `PoolCache`, `PoolState`, `PoolType`, `SwapOrder`, `SwapInstructions`,
`AmmExecutorType`, `RouterConfig`, `AltCache`, `build_unsigned_versioned_tx`,
`simulate_versioned` and `cu_with_headroom`. A caller can already do the following without the
server:

- build `Quoter::new(registry, cache, rpc)` and call `quote()`;
- decode any pool with `fetcher::fetch_pool_state`;
- build a single hop with `AmmExecutorType::build_swap_ix`;
- wrap with `execution::router::wrap_swap`;
- encode v0 or v1.

### What is not (read from source)

| Gap | Where | Effect on another caller |
|-|-|-|
| Multi-hop assembly, hop floors (R12, R30), WSOL tidy-up, tick-array pruning | `api/swap.rs:604-1022`, private | Must copy about 1,000 lines to build what `/swap` builds |
| Router wrap with fee-account creation, transfer-hook refusal (R25, R28), integrator PDA (R26) | `wrap_in_router`, `api/swap.rs:388`, private, takes `&AppState` | Same |
| Compute sizing (R33) | `walk_route_compute_units`, `api/swap.rs:360` | Same |
| Router config read: fee at bytes 40..42, treasury 42..74 | inline in `main.rs:409-446` | Every client re-implements the layout |
| Quote to build | `pool_type_from_label`, `api/swap.rs:1022` | A label typo becomes a runtime error |
| axum in `error.rs`; rusqlite, prometheus, yellowstone-grpc, tonic always linked | `Cargo.toml`, `error.rs` | A daemon links a web server and SQLite it never runs |
| `LATEST_SLOT`, cluster clock, `PLATFORM_FEE_BPS`, tick, bin, fee-tier and observed-fee caches | `stream/mod.rs`, `quote/router.rs:26`, `quote/clmm.rs`, `quote/dlmm.rs`, `stream/observed_fees.rs` | Without the stream, DAMM v2 and DBC quote at their highest fee, and two quoters in one process share state |

### Shape of the core

```text
flow-trades-solana/
  crates/core/     flow-trades-core: pool, quote, execution (amms, router, tx_builder, tx_v1,
                   simulator, address_lookup), route builder, chain clock, router config reader
  crates/server/   flow-trades: api, stream, storage, config, metrics, enrichment, main
```

The core's public contract is four calls:

| Call | Returns |
|-|-|
| `Quoter::quote(&QuoteRequest)` | a typed `Route` (hops with pool, pool type, mints, amounts) plus `amount_out` and `minimum_out`; `QuoteResponse` is its JSON form |
| `RouteBuilder::build(&Route, &BuildParams)` | the unsigned transaction `/swap` returns (R17, R18, R22–R35): version, bytes, last valid block height, compute limit, priority fee |
| `RouterConfig::load(&rpc, program_id)` | fee rate, treasury and layout for R23, R24 |
| `ChainClock` setters | slot and block time from whatever ingest lane the caller runs (R15, `open-source/trades-solana/pool-state.R6`) |

`BuildParams` carries the wallet, priority fee, compute limit, tip and `tx_version`, which are
today's `/swap` fields. The builder takes the pool cache, router config, lookup tables, blockhash
source and known-fee-account cache by reference. It takes no server state.

### Why golden builds

The managed daemon proposes to prove it is in step by comparing its build with `/swap`'s for the
same quote. That comparison is only stable if the core's own output is pinned. A golden set holds
recorded pool states for each quotable venue and a handful of 2- and 3-hop routes, the quotes
they give, and the exact unsigned bytes for a fixed wallet and blockhash. A change that alters a
built transaction fails the goldens until they are re-recorded in the same commit, and that commit
is a version bump.

## Proposed rules

P1. The swap core is a library crate in this repository with no HTTP server, database, metrics or
Geyser dependency, whose manifest inherits nothing from the workspace, so its folder builds on its
own wherever it is copied. The server is built on it and adds the ingest lane, the API,
persistence and metrics.

P2. The core exposes quoting, a typed route, and one route builder that turns a route, a wallet and
build parameters into the unsigned transaction `/swap` returns. `/swap` calls that builder, and
nothing else builds a swap.

P3. Everything a quote or a build depends on, from chain time and slot to router config, lookup
tables, blockhash and fee tiers, is handed to the core by its caller. A caller that hands in
nothing gets the compiled defaults of `open-source/trades-solana/pool-state.R6` and R24, stated in
its documentation.

P4. The core reads a router deployment's fee rate, treasury and layout with one public function,
which the server uses for R24.

P5. The core is released by tag with a semantic version. A change to the bytes of a transaction
built from an unchanged route is at least a minor version, named in the changelog.

P6. Golden builds pin the core's output. Recorded pool states and routes for every quotable venue,
direct and multi-hop, are stored with their unsigned transaction bytes, and the build fails when
the bytes differ, until they are re-recorded in the same commit as the version bump.

P7. The core holds nothing that belongs to one client: no keys, signing, submission, relays,
orders or accounts (`open-source.H1`).

## Open questions

1. Should the process-wide caches become fields of a core instance, or stay global with explicit
   setters? These are the tick and bin caches, fee tiers and observed fees. Per-instance isolates
   two quoters in one process but touches every venue's quote path. Global with setters is a
   smaller change, and the daemon runs one quoter.
2. Does the swap-stream parser join the core? The managed daemon's ingestion decodes the same
   venues with its own parser (`managed/sol-daemon/swap-execution` research question 3).
3. Executors close the whole WSOL account in cleanup, while R31 says only WSOL the swap created is
   unwrapped. Does the builder need to leave a pre-existing WSOL balance in place? It matters most
   for a custodial wallet that holds WSOL between trades.
4. Repository and crate names: keep `flow-trades-core` inside `sigint-zero/flow-trades-solana`,
   or publish to crates.io so a client needs no git dependency?
