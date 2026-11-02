# Open-source — Trades EVM — Swap core

**Repo:** `trueoriginlabs/flow-trades-evm` (`crates/core`, the crate `flow-trades-evm-core`)
**Owner:** aron
**Updated:** 2026-11-02

## What it is

The library inside trades-evm that knows EVM venues and builds EVM swaps: chain and venue tables
with on-chain provenance, one pool taxonomy, pure log decoders, block-stamped pool state, exact
quoting, and the one builder that encodes a FlowRouterEvm swap into an unsigned EIP-1559
transaction. The server (open-source/trades-evm/quote-and-swap-api, open-source/trades-evm/swap-stream)
is built on it, and any program that links a tagged release quotes and builds exactly the swaps
`/swap` builds. What the crate is and how it is released is
open-source/trades-evm/quote-and-swap-api.R30–R36.

## Business rules

### Chains and venues

R1. Every chain the core serves is one row of its chain table: id, slug, aliases, wrapped native,
bridge tokens with their decimals, block time, reorg window, confirmation depth, state-age bound,
Multicall3, V4 PoolManager and StateView, and FlowRouterEvm; and per venue its family, factory,
pool-address rule, fee model and any priority-fee surcharge threshold. Adding a chain adds rows and
no code.

R2. Every address in the chain table is an EIP-55 checksummed string, and a table holding one that
is not fails to load.

R3. Every address in the chain table records how it was verified: the block number and hash, the
method called and the value it returned; an address without one fails to load.

R4. The verify tool proves each address by calls at one block: a factory by deriving an existing
pool's address from the venue's pool-address rule and matching the factory's own getter; a token by
`decimals()` and `symbol()`; a StateView by `poolManager()`; a FlowRouterEvm by `VERSION()`.

R5. Block time, reorg window, confirmation depth and state-age bound come from the chain's row; none
is compiled as an Ethereum default, and windows given in time are converted with the row's block
time.

### Taxonomy

R6. One taxonomy names pools for the core and its clients: a `Family` (the maths and call shape), a
`Venue` (a named deployment, or `unknown:<factory>`) and a `PoolId` (an address, or a V4 PoolManager
and pool id); a fee is typed as basis points or as pips, never one integer for both.

### Decoders

R7. Pool event decoders are pure functions of a log's emitter, topics and data, one per event
layout, for every family the core quotes or attributes; the swap stream and any client's ingestion
decode pool events with them.

R8. A log whose topic matches a layout but whose data does not decode to that layout exactly is
dropped, never decoded by another layout.

### Pool state

R9. A pool enters the state only through registration, which derives its address from its venue's
pool-address rule (CREATE2 through the factory or its deployer, a deterministic clone, or a V4 pool
key on the chain's PoolManager) and refuses a pool whose address does not match.

R10. Every pool state, tick range included, carries the block number and hash it was observed at,
and a quote reports each hop's block.

R11. A rewind to a fork block restores each pool to the latest state observed at or below the fork;
a pool with none is absent until it is read again.

R12. The state holds at most its configured number of pools and drops a pool not observed for its
configured number of blocks, a pool named by a pinned route excepted.

R13. A quote reports, against the head the caller last observed, every hop whose state is older
than the chain's state-age bound, and every hop whose fee is dynamic and was not read at the head.

### Quoting

R14. A quote is computed in exact integer arithmetic that matches the pool's on-chain maths, so the
router's measured gross output for the quoted route at the state's block equals the quote's
`amount_out`.

R15. A V2-shape pool is quoted with its venue's fixed fee in pips, or with the fee read with its
state where the venue's fee can change.

R16. A Solidly stable pool is quoted on x³y + xy³ = k and a volatile pool on the constant product,
each with the fee its factory or fee module reports for that pool.

R17. A pool whose fee is dynamic (Algebra, Slipstream, Aero) is quoted only with a fee read at the
block of its state, and that fee is never applied to a later block.

R18. A V4 pool is quoted only when its hooks address is zero and its fee is not the dynamic-fee
flag; a V4 pool whose currency is native is used only at a route end whose side is native.

R19. A route has one to three hops, uses no pool twice, and converts between native and wrapped
native only at its two ends.

R20. `minimum_out` bounds what the recipient receives after the router fee: it is
`net × (10,000 − slippage) / 10,000`, rounded down, where `net` is `amount_out` less
`floor(amount_out × fee_bps / 10,000)` at the fee rate the router's config reports, the net that
FlowRouterEvm checks (`open-source/router-evm/swap-routing.R53`); a quote whose `minimum_out` would
be zero is refused.

R21. A V3-shape or V4 hop whose pool cannot take the hop's whole input within its liquidity is
refused.

R22. A token the core's facts record with a transfer tax is refused as a route's input, output or
intermediate token; a token with no recorded facts is quoted untaxed.

R23. A build through a venue that charges a priority-fee surcharge is refused when the swap's
priority fee exceeds the venue's recorded threshold.

R24. Between routes of equal output, the quote takes the one with fewer hops, then the lower pool
ids in hop order, so one state and one request always yield one route.

### Building

R25. The builder encodes FlowRouterEvm's `swap` from the ABI of the router release the core
vendors, with the native sentinel at a native end, and a value equal to the input for a native
input, else zero.

R26. A build is an unsigned EIP-1559 transaction with the chain table's id and the caller's nonce,
fees and deadline, returned with its unsigned encoding and signing hash.

R27. A build's gas limit is the caller's, else the core's per-family estimate summed over the hops,
with each crossed tick counted.

R28. When the caller reports an allowance to the router that differs from the input, the build
returns, before the swap, an approval of zero if that allowance is not zero and an approval of
exactly the input, at the caller's first nonces, and the swap at the next.

R29. A build names a referrer only when the router's whitelist, read with its config, holds it;
otherwise it is refused.

R30. The builder grants an allowance only to the chain's FlowRouterEvm, never to a DEX router, an
aggregator or Permit2.

R31. A build is refused for a route with a family the router's config does not list, a
`minimum_out` of zero, a deadline of zero, or a router config that was not read.

### Performance

R32. `Quoter::quote` over 300 pools with routes of up to 3 hops completes in at most 1 ms on one
core.

R33. `RouteBuilder::build` completes in at most 50 µs, including RLP encoding and the signing hash.

R34. `SwapState` takes at most 1 µs to observe one event and at most 5 µs to register a pool,
CREATE2 check included.

R35. A core release carries its criterion results against the previous release.

## Boundaries

| Direction | What | Other end |
|-|-|-|
| in (build time) | Chain and venue rows with their provenance, embedded in the release (R1–R3) | the verify tool, at a recorded block (R4) |
| in (build time) | FlowRouterEvm's ABI, vendored from a router release (R25) | open-source/router-evm/swap-routing |
| in | Logs: emitter, topics, data, block (R7) | the caller's log source: open-source/trades-evm/swap-stream, or a client's ingestion |
| in | Pool states, head, nonce, fees, deadline, router config, token facts, allowance (open-source/trades-evm/quote-and-swap-api.R32) | the caller |
| out | Quotes; unsigned swaps and approvals with their encodings and signing hashes (R26, R28) | the caller, who signs or hands them on |
| out | Calls encoded for FlowRouterEvm `swap` (R25) | open-source/router-evm/swap-routing |
| out (build time) | The core, copied unmodified at a tagged release (open-source/trades-evm/quote-and-swap-api.R30, R34) | `managed/evm-daemon/swap-execution` |
| peer | The Solana swap core | `open-source/trades-solana/quote-and-swap-api.R42`–`.R48` |

## Edge cases

| Condition | Behaviour |
|-|-|
| A chain-table address in lower case | The table fails to load (R2) |
| A pool registered at an address its venue's rule does not derive | Refused; it never enters a route (R9) |
| A log whose topic is a known swap event but whose data is another length | Dropped (R8) |
| A reorg below the oldest state a pool kept | The pool is absent until it is read again (R11) |
| An Algebra pool whose fee was read two blocks before the head | Quoted at its state's block and reported in the quote's stale hops (R13, R17) |
| A V4 pool with a hook or the dynamic-fee flag | Not quoted (R18) |
| A native-currency V4 pool between two ERC-20 hops | Not used (R18, R19) |
| A V3 trade larger than the pool's in-range liquidity can fill | Refused, never partly filled (R21) |
| Router fee zero | `net` equals `amount_out`, so the floor is the plain slippage floor (R20) |
| Slippage that rounds the floor to zero | The quote is refused (R20) |
| A token recorded with a transfer tax, anywhere in the route | Refused (R22) |
| An Aero venue with the swap's priority fee above the venue's threshold | The build is refused (R23) |
| Two routes with equal output | The one with fewer hops, then lower pool ids (R24) |
| Allowance to the router already equals the input | No approval; the swap takes the caller's nonce (R28) |
| Allowance non-zero and not the input | Reset to zero, then exact approval, then the swap, at three consecutive nonces (R28) |
| A referrer the router's whitelist does not hold | The build is refused (R29) |
| A deadline of zero, or no router config read | The build is refused (R31) |

## Open questions

1. The crate does not exist at `flow-trades-evm@e5ff405`: venue addresses are Rust constants with
   four bad checksums (`src/chain/addresses.rs:53`), V3 quotes are single-tick
   (`src/quote/router.rs:566`) and the builders are private to `src/api/swap.rs:188-585`. Every rule
   here is a target until the trades-evm build order delivers it.

## Decisions

- **2026-11-02** — The core's hot paths carry ceilings, measured by criterion on every release, from
  the perf design (perf proposals P32–P35) adopted the same day. → R32–R35
- **2026-11-02** — Every build is a FlowRouterEvm `swap` with a required deadline, and its only
  allowance is an exact one to that router after a reset; no Permit2 in 0.1, and the chain table
  carries no DEX router because no swap is built without the router. → R1, R28, R30, R31
- **2026-11-02** — Tokens with a recorded transfer tax are refused in 0.1; routing them on V2-shape
  and Solidly ends with the tax deducted waits for its own design. → R22
- **2026-11-02** — An Aero venue is quoted and built, and a build whose priority fee passes the
  venue's surcharge threshold is refused rather than leaving Aero detect-only. → R23
- **2026-11-02** — The floor binds what the recipient receives after the router fee, on both chains;
  FlowRouterEvm v2 checks it after taking its fee (`open-source/router-evm/swap-routing.R53`). → R20
- **2026-11-02** — V4 is quoted hookless only, matching router v2's refusal of hooked pools
  (`open-source/router-evm/swap-routing.R51`); a per-chain hook allowlist was declined for now. → R18
- **2026-11-02** — The owner adopted a shared EVM swap core split like trades-solana's: venue
  knowledge is data with on-chain provenance, state is block-stamped per instance, and one builder
  encodes the router call. → R1–R31

## Research

- [2026-11-02 — The EVM swap core as a library](research/2026-11-02-evm-swap-core.md) — aron (Claude) — adopted (R1–R31)
