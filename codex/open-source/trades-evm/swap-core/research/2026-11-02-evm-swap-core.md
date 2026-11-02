# Research — The EVM swap core as a library

**Date:** 2026-11-02
**By:** aron (Claude)
**Status:** adopted (R1–R31)
**Question:** What must trades-evm expose, and promise, so that the managed EVM daemon and any integrator quote, route and build exactly the swaps `/swap` builds, on every chain its tables carry, without running the server?

## TL;DR

trades-evm becomes a workspace, as trades-solana did: `crates/core` is `flow-trades-evm-core`, a
library with no HTTP, database, metrics or stream dependency, and the server at the root is built
on it. Managed carries an unmodified copy of a tagged release, so both products build the same
EVM swaps.

How it works:

1. Venue knowledge is data. Each chain is a row of a chain table; each venue a row with its family,
   factory, pool-address rule and fee model. Every address is EIP-55 and records the block, method
   and value that proved it. Adding a chain adds rows, not code.
2. One taxonomy names pools everywhere: family, venue and pool id.
3. Pure decoders turn logs into pool events, for the server's stream and any client's ingestion.
4. Pool state is per instance and block-stamped. A pool enters only if its address derives from its
   factory's rule, so a fake pool cannot win a route.
5. Quotes are exact integer maths matching each pool on chain, over routes of one to three hops.
6. One builder encodes FlowRouterEvm v2's `swap` into an unsigned EIP-1559 transaction with its
   signing hash and exact approvals. Builds are pure, so golden files pin quotes and bytes offline.

Aron's answers on 2026-11-02 changed the proposals on adoption:

- Every swap goes through the router, as on Solana. The direct path (old R20–R23) is retired; P18
  and P24 were not adopted, and P14, P20 and P23 lost their direct-router parts.
- The floor is net: P40 now subtracts the router fee before applying the slippage (swap-core R20).
- Taxed tokens are refused in 0.1: P42 became a refusal (R22).
- Aero's surcharge: P43 kept, refuse above the threshold (R23). V4 hookless only: P38 kept (R18).
- No Permit2: P20 lost the Permit2 address. The deadline is required (P17, P51).
- Version 0.1.0 carries eth, base, bsc, robinhood and arb; OP and Polygon follow in tier 2.
- A zero `minimum_out` is refused by the builder (R31), which H5 of the open-source level requires.

Where the rules landed: swap-core R1–R31 (P20–P51 without P24) and R32–R35 from the perf design;
quote-and-swap-api R30–R36 (P1–P7) and R37 (P17), with R1, R3, R7–R11, R16–R19, R24, R25, R28 and
R29 amended and R20–R23 retired; swap-stream R16 (P52) with R8 and R9 amended (P53). P54 and P55
went to the high-level specs. Nothing is left undecided.

## Findings

### What trades-evm is at `e5ff405` (read from source)

| Part | Today | Becomes |
|-|-|-|
| Chains | a `Chain` enum and `src/chain/addresses.rs` constants; four bad checksums (`:53`, `:119`, `:130`, `:143`), a suspect Camelot factory | chain and venue rows in `crates/core/data/chains/<slug>.toml`, provenance per address |
| Taxonomy | `PoolType` with 23 labels; `fee_bps` holds bps or pips | `Family`, `Venue`, `PoolId`; `Bps` and `Pips` typed apart |
| Decoders | backend `dex.rs` and `normalize.rs` (V2, V3, V4); `pool/discovery.rs` parsers | one module for every layout |
| State | `pool/registry.rs`, `cache.rs` with a 2 s TTL, filled by nothing | `SwapState` per instance, block-stamped, rewindable |
| Maths | `quote/math.rs` (V2 exact; a V3 walker at `:371` never called), `dex/solidly.rs` | kept; walker wired; Algebra and V4 added |
| Quoter | single tick (`quote/router.rs:566`), Algebra stub (`:604`), no 3-hop, `dex: String` | typed `Quoter` |
| Builders | private in `api/swap.rs:188-585`; nonce 0 (`tx_builder.rs:114`); `U256::MAX` approval (`approval.rs:99`) | `RouteBuilder::build` |
| Router encoder | v1 entries `swapV2`, `swapV3`, `swapCurve`, `swapMulti`, `executeSwap` | v2 `swap(SwapParams)` only |
| Direct encoders, Curve and Balancer encoders, relays | `routers/*`, `submission/` | deleted |

Because nothing fills the registry, every `/quote` answered 404, and `/swap` built only from quotes
made elsewhere.

### Venues by family (reasoned from venue sources and the router-evm design)

| Family | Router v2 family | Fee model | Address rule | 0.1.0 |
|-|-|-|-|-|
| V2 shape (Uniswap, Sushi, Pancake, ShibaSwap, QuickSwap) | V2, fee in pips | fixed, or mutable (ShibaSwap) | CREATE2 through the factory | quoted |
| Solidly volatile and stable (Aerodrome, Velodrome, Aero Basic) | Solidly | per pool, read with state | clone with salt (t0, t1, stable) | quoted |
| V3 shape (Uniswap, Sushi, Pancake) | V3 | per pool | CREATE2 through the factory or Pancake's deployer | quoted |
| Slipstream (Aerodrome, Velodrome, Aero) | V3 | dynamic | clone with salt (t0, t1, tick spacing) | quoted; Aero under the surcharge rule |
| Algebra V1 and Integral (Camelot V3, QuickSwap V3, Thena) | V3 | dynamic, never cached | CREATE2 through the pool deployer | quoted |
| Uniswap V4 | V4 | key fee; the dynamic flag refused | the pool key on the chain's PoolManager | hookless only |
| Curve, Balancer V2 | none in router v2 | per pool | registry | detect only |

### Tier-1 rows for 0.1.0

eth (WETH; USDC, USDT, DAI), base (WETH; USDC, USDbC), bsc (WBNB; USDT and USDC at 18 decimals)
and arb (WETH; USDC, USDT) were drafted from the backend's tables; robinhood, ranked fourth by DEX
volume with Uniswap V4 and V3 carrying most of it, was added on approval and its row is sourced the
same way. Each row is re-verified by the verify tool before it lands. Base moves to 200 ms blocks in
November 2026, which is why every window is kept in time and converted with the row's block time.
BSC also gains detect-only Pancake Infinity decoders before it is enabled. OP and Polygon keep the
rows drafted for them and land in tier 2.

### Trust boundaries (reasoned)

Every RPC answer and every log is untrusted. The core answers that in three places: registration
derives a pool's address from its factory's rule, so a fake pair fed by ingestion is refused; state
reads are pinned to one block number whose hash must match the caller's head; and the router config
must match the chain table's wrapped native and PoolManager. The core logs no endpoint URL.

### The references a quote must match bit for bit

1. The chain: on an anvil fork at each golden's block, the router release executes the golden's
   calldata, and the router's measured gross output equals the quote's `amount_out`.
2. Recorded results of QuoterV2, Algebra's quoter, V4Quoter, `getAmountsOut` and Solidly
   `getAmountOut` at pinned blocks, replayed offline against the core's maths.
3. The goldens themselves: quote, unsigned encoding and signing hash, byte for byte, in the core and
   in any client that carries it.

### Why the direct path was dropped

Keeping it cost about 1,200 lines of direct encoders and a direct router per venue that had to be
bound to its factory; it also let a default EVM swap pay no fee while every Solana swap is routed.
With every swap through FlowRouterEvm, the chain table needs no DEX router and the builder has one
output shape.

## Proposed rules

Into `open-source/trades-evm/quote-and-swap-api/SPEC.md`, the swap core (new section) and amended rules:

P1. (new R30) The swap core is a library crate in this repository, `flow-trades-evm-core`, with no
HTTP server, database, metrics or swap-stream dependency, whose manifest inherits nothing from the
workspace, so its folder builds on its own wherever it is copied. The server is built on it and adds
the swap stream, the API, persistence and metrics.

P2. (new R31) The core exposes quoting, a typed route of one to three hops, and one route builder
that turns a route and build parameters into the unsigned transaction the fee path of `/swap`
returns; `/swap` calls that builder, and nothing else encodes a FlowRouterEvm call.

P3. (new R32) Everything a quote or a build depends on, from pool state with its block, the head
block, nonce and fees to the deadline, router config and token facts, is handed to the core by its
caller; the core keeps no process-wide state, and two instances in one process share nothing.

P4. (new R33) The core reads a router deployment's version, families, fee rate, referral split,
treasury, wrapped-native token and PoolManager with one public function, which the server uses for
R18; a deployment whose major version the core does not support, or whose wrapped-native token or
PoolManager differ from the chain's table, is refused.

P5. (new R34) The core is released by tag with a semantic version. A change to the bytes of a
transaction built from an unchanged route, or to the quote from an unchanged pool state, is at least
a minor version, named in the changelog.

P6. (new R35) Golden builds pin the core's output: for every quotable venue on every chain the
core's tables carry, a recorded pool state at a pinned block with its quote request, quote, build
parameters, unsigned transaction bytes and signing hash, covering direct, two-hop and three-hop
routes, native input, native output and an approval step; the build fails when a quote or bytes
differ, until they are re-recorded in the same commit as the version bump.

P7. (new R36) The core holds nothing that belongs to one client: no keys, signing, submission,
relays, orders or accounts, and it reads no nonce or fee from chain (`open-source.H1`).

P8. (amends R1) One process serves any chain the core's chain table carries, addressed by its slug
in the path or an alias the table names; a chain that is unknown or not enabled gets 400.

P9. (amends R3) Each chain's FlowRouterEvm address is the chain table's, overridden by
`<CHAIN>_FLOW_ROUTER`; a value that does not parse as a checksummed address refuses startup.

P10. (replaces R7) The quote is the best output across the pair's quotable pools: direct pools and,
when `direct_only` is false, routes of two or three hops through the chain's bridge tokens. A quote
is one route; no route gets 404.

P11. (amends R8) Quotes are computed from in-memory pool state with no RPC on the request path; a
pool whose state is more than the chain's state-age bound behind the head is treated as absent.

P12. (replaces R9) The pool registry and pool state are filled from the swap stream's logs through
the core's decoders, and at startup every registered pool's state is read once, so a quote for a pair
with live liquidity on a quotable venue returns a route.

P13. (amends R10) A V3-shape or V4 quote walks every initialized tick the trade crosses, from tick
data read at the state's block; a trade that would leave the tick data held is refused, never
extrapolated.

P14. (replaces R18) With `use_fee_router` true, `/swap` requires a configured router (R3) and builds
one FlowRouterEvm `swap` call carrying the route's one to three typed hops, the quote's
`minimum_out`, a deadline and the configured referrer. V2-shape, Solidly, V3-shape and V4 hops are
built; a route with any other family gets 400.

P15. (replaces R19) Each hop of a quote carries its direction, true exactly when its input token is
the pool's token0 as the registry records it; the fee path leaves the direction to the router.

P16. (amends R25) When the wallet's allowance to the spender differs from the input, the response
carries the approvals to submit first: an approval of zero when the allowance is not zero, then an
approval of exactly the input; never an unlimited allowance.

P17. (new, beside R16) Every fee-path build carries a deadline, the request's or the build time
plus `SWAP_DEADLINE_SECS` (compiled default 120).

P18. (amends R22) The direct path names a DEX router only where the chain table records one for the
quoted pool's venue; a route whose venue has none gets 400.

P19. (amends R28) Health reports, per chain, whether the quote state has finished its startup read
and the newest block it has observed.

Into `open-source/trades-evm/swap-core/SPEC.md` (new): chains and venues, taxonomy, decoders, pool state, quoting, building.

P20. Every chain the core serves is one row of its chain table: id, slug, aliases, wrapped native,
bridge tokens with their decimals, block time, reorg window, state-age bound, Multicall3, V4
PoolManager and StateView, Permit2 and FlowRouterEvm; and per venue its family, factory, pool-address
rule, fee model and direct router. Adding a chain adds rows and no code.

P21. Every address in the chain table is an EIP-55 checksummed string, and a table holding one that
is not fails to load.

P22. Every address in the chain table records how it was verified: the block number and hash, the
method called and the value it returned; an address without one fails to load.

P23. The verify tool proves each address by calls at one block: a factory by deriving an existing
pool's address from the venue's pool-address rule and matching the factory's own getter; a direct
router by its `factory()` and wrapped-native getter; a token by `decimals()` and `symbol()`; a
StateView by `poolManager()`; a FlowRouterEvm by `VERSION()`.

P24. A venue records a direct router only when that router's `factory()` returns the venue's
factory.

P25. Block time, reorg window, confirmation depth and state-age bound come from the chain's row;
none is compiled as an Ethereum default, and windows given in time are converted with the row's
block time.

P26. One taxonomy names pools for the core and its clients: a `Family` (the maths and call shape), a
`Venue` (a named deployment, or `unknown:<factory>`) and a `PoolId` (an address, or a V4 PoolManager
and pool id); a fee is typed as basis points or as pips, never one integer for both.

P27. Pool event decoders are pure functions of a log's emitter, topics and data, one per event
layout, for every family the core quotes or attributes; the swap stream and any client's ingestion
decode pool events with them.

P28. A log whose topic matches a layout but whose data does not decode to that layout exactly is
dropped, never decoded by another layout.

P29. A pool enters the state only through registration, which derives its address from its
venue's pool-address rule (CREATE2 through the factory or its deployer, a deterministic clone, or a
V4 pool key on the chain's PoolManager) and refuses a pool whose address does not match.

P30. Every pool state, tick range included, carries the block number and hash it was observed at,
and a quote reports each hop's block.

P31. A rewind to a fork block restores each pool to the latest state observed at or below the fork;
a pool with none is absent until it is read again.

P32. The state holds at most its configured number of pools and drops a pool not observed for its
configured number of blocks, a pool named by a pinned route excepted.

P33. A quote reports, against the head the caller last observed, every hop whose state is older
than the chain's state-age bound, and every hop whose fee is dynamic and was not read at the head.

P34. A quote is computed in exact integer arithmetic that matches the pool's on-chain maths, so the
router's measured output for the quoted route at the state's block equals the quote's `amount_out`.

P35. A V2-shape pool is quoted with its venue's fixed fee in pips, or with the fee read with its
state where the venue's fee can change.

P36. A Solidly stable pool is quoted on x³y + xy³ = k and a volatile pool on the constant product,
each with the fee its factory or fee module reports for that pool.

P37. A pool whose fee is dynamic (Algebra, Slipstream, Aero) is quoted only with a fee read at the
block of its state, and that fee is never applied to a later block.

P38. A V4 pool is quoted only when its hooks address is zero and its fee is not the dynamic-fee
flag; a V4 pool whose currency is native is used only at a route end whose side is native.

P39. A route has one to three hops, uses no pool twice, and converts between native and wrapped
native only at its two ends.

P40. `minimum_out` is `amount_out` × (10,000 − slippage) / 10,000, rounded down, and a quote whose
`minimum_out` would be zero is refused.

P41. A V3-shape or V4 hop whose pool cannot take the hop's whole input within its liquidity is
refused.

P42. A token the core's facts record with a transfer tax is routed only through V2-shape or Solidly
hops at the route end where it appears, and the quote deducts every taxed transfer; a token with no
recorded facts is quoted untaxed.

P43. A build through a venue that charges a priority-fee surcharge is refused when the swap's
priority fee exceeds the venue's recorded threshold.

P44. Between routes of equal output, the quote takes the one with fewer hops, then the lower pool
ids in hop order, so one state and one request always yield one route.

P45. The builder encodes FlowRouterEvm's `swap` from the ABI of the router release the core
vendors, with the native sentinel at a native end, and a value equal to the input for a native
input, else zero.

P46. A build is an unsigned EIP-1559 transaction with the chain table's id and the caller's nonce,
fees and deadline, returned with its unsigned encoding and signing hash.

P47. A build's gas limit is the caller's, else the core's per-family estimate summed over the hops,
with each crossed tick counted.

P48. When the caller reports an allowance to the router that differs from the input, the build
returns, before the swap, an approval of zero if that allowance is not zero and an approval of
exactly the input, at the caller's first nonces, and the swap at the next.

P49. A build names a referrer only when the router's whitelist, read with its config, holds it;
otherwise it is refused.

P50. The builder grants an allowance only to the chain's FlowRouterEvm, never to a DEX router, an
aggregator or Permit2.

P51. A build is refused for a route with a family the router's config does not list, a deadline of
zero, or a router config that was not read.

Into `open-source/trades-evm/swap-stream/SPEC.md`:

P52. (new, beside R6) The stream decodes pool events with the core's decoders and labels each swap
with the venue the core's chain table attributes its pool's factory to, else `unknown:<factory>`.

P53. (amends R8, R9) A bridge token's decimals come from the core's chain table, and any other
token's are read on chain before its first use; no token is scaled by a default.

Into the high-level specs:

P54. (`flow.H11`, new; wording shared with evm-execution P65) Both products quote, route and build
EVM swaps with one swap core, open-source/trades-evm's library: the same chain and venue tables,
decoders, swap maths, route search and router encoding. Managed carries an unmodified copy of a
tagged release, and neither runs the other's binaries
(`managed/evm-daemon/swap-execution.R6`, `R8`, `open-source/trades-evm/quote-and-swap-api.R30`,
`R31`, `R35`).

P55. (`open-source/trades-evm/HIGH-LEVEL-SPEC.md`, build order) The library split is a build step:
the core crate, its chain tables verified on chain, its goldens, then the server on it.

## Open questions

None remain. The seven questions this research raised were answered by the owner on 2026-11-02, and
the answers are recorded in the TL;DR and in the decisions of the specs the rules landed in.
