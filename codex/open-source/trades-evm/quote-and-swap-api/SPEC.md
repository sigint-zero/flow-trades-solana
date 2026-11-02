# Open-source — Trades EVM — Quote and swap API

**Repo:** `trueoriginlabs/flow-trades-evm`
**Owner:** aron
**Updated:** 2026-11-02

## What it is

The HTTP and websocket API of the self-hosted EVM swap binary: one process quotes swaps across the
chains its swap core's table carries and turns a quote into an unsigned EIP-1559 transaction through
FlowRouterEvm, which charges the protocol fee. It serves integrators who run it against their own
RPC and sign and submit the transactions themselves. It is built on
open-source/trades-evm/swap-core, and the live swap stream it also serves is
open-source/trades-evm/swap-stream.

## Business rules

### Chains and configuration

R1. One process serves any chain the core's chain table carries, addressed by its slug in the path
or an alias the table names; a chain that is unknown or not enabled gets 400.

R2. Every chain with a `<CHAIN>_HTTPS_ENDPOINT` is enabled unless `--chains` (`CHAINS`) is set, which
is then the exact list; a listed chain that is unknown or has no endpoint refuses startup, and with
no chain enabled the process exits. Settings resolve CLI, then environment, then the TOML file
(`--config`, default `./config.toml`), then the compiled default.

R3. Each chain's FlowRouterEvm address is the chain table's, overridden by `<CHAIN>_FLOW_ROUTER`; a
value that does not parse as a checksummed address refuses startup.

R4. The API listens on `--listen` / `LISTEN_ADDR` (default `127.0.0.1:8080`), allows any CORS
origin, caps request bodies at 64 KiB and has no authentication or rate limit; operators expose it
accordingly.

### Quoting

R5. `GET /v1/{chain}/quote` takes `input`, `output` and `amount` (required, raw units, above zero),
`slippage` in bps (default 50, at most 10,000), `direct_only` (default true), `exclude` and `dexes`
(DEX labels; exclusion wins) and `recipient`. Equal input and output, a bad address or a bad amount
gets 400.

R6. A native alias (`eth`, `bnb`, `matic`, `native` or the sentinel `0xEeee…EEeE`) resolves to the
chain's wrapped-native token for pricing, and the quote says which sides were native so a swap
built from it can tell ETH from the wrapped token.

R7. The quote is the best output across the pair's quotable pools: direct pools and, when
`direct_only` is false, routes of two or three hops through the chain's bridge tokens. A quote is
one route; no route gets 404.

R8. Quotes are computed from in-memory pool state with no RPC on the request path; a pool whose
state is more than the chain's state-age bound behind the head is treated as absent.

R9. The pool registry and pool state are filled from the swap stream's logs through the core's
decoders, and at startup every registered pool's state is read once, so a quote for a pair with
live liquidity on a quotable venue returns a route.

R10. A V3-shape or V4 quote walks every initialized tick the trade crosses, from tick data read at
the state's block; a trade that would leave the tick data held is refused, never extrapolated.

R11. `minimum_out` is the core's floor on what the recipient receives after the router fee
(open-source/trades-evm/swap-core.R20), at the fee rate read from the chain's router (R33), and
FlowRouterEvm checks it after taking its fee (`open-source/router-evm/swap-routing.R53`).

R12. Only exact-in is served; `mode` set to exact-out gets 400.

R13. `/v1/{chain}/quote-ws` takes one subscribe frame (`input`, `output`, `amount`, optional
`slippage_bps`, `direct_only`, `interval_ms`), answers `subscribed`, then sends a quote every
interval (default 1,000 ms, clamped to 100–30,000) and a ping every 30 s. A bad first frame gets an
error frame and the socket closes; a failed quote sends an error frame and the subscription continues.

### Building swaps

R14. `POST /v1/{chain}/swap` takes a wallet, a quote exactly as `/quote` returned it, optional gas
limit, max fee and priority fee in gwei, and `use_fee_router`. It returns an unsigned EIP-1559
transaction (chain id, to, value, data, gas limit, fees, nonce left null) and a pre-encoded payload
whose nonce is a zero placeholder the wallet replaces. The service never signs, holds no key and
never submits.

R15. `/swap` refuses a bad wallet, a quote for another chain, a quote with no routes, a zero gas
limit and a priority fee above the max fee with 400. The recipient is the quote's recipient, else the wallet.

R16. `/swap` is stateless: it builds from the quote the client sends without re-quoting or checking
pools or amounts. The on-chain floor is the only protection, and it is whatever non-zero
`minimum_out` the client sent; a zero one gets 400 (open-source/trades-evm/swap-core.R31).

R17. Native or wrapped is decided by the quote's native flags (R6): a native input sends value, a
wrapped input does not, and a native output is unwrapped.

R18. `/swap` requires a configured router (R3) and builds one FlowRouterEvm `swap` call carrying
the route's one to three typed hops, the quote's `minimum_out`, a deadline and the configured
referrer. V2-shape, Solidly, V3-shape and V4 hops are built; a route with any other family, or a
request with `use_fee_router` false, gets 400.

R19. Each hop of a quote carries its direction, true exactly when its input token is the pool's
token0 as the registry records it; the built swap leaves the direction to the router.

~~R20.~~ Retired 2026-11-02 — superseded by R18.

~~R21.~~ Retired 2026-11-02 — superseded by R18.

~~R22.~~ Retired 2026-11-02 — superseded by R18.

~~R23.~~ Retired 2026-11-02 — superseded by R18.

R24. The gas limit is the core's estimate (open-source/trades-evm/swap-core.R27), and max and
priority fees come from the chain's recent fee history; the caller's gas limit and gwei values
override them.

R25. When the wallet's allowance to FlowRouterEvm differs from the input, the response carries the
approvals to submit first: an approval of zero when the allowance is not zero, then an approval of
exactly the input; never an unlimited allowance.

R26. `simulate` true simulates the transaction before answering and the response says so in
`simulated`.

### Errors and operations

R27. Errors are JSON `{"error": …}`: validation 400, no route or pool 404, upstream RPC 502,
missing trace or price 503, internal 500 with the detail withheld.

R28. `/health` and `/v1/{chain}/health` report per chain its id, registry pool, cache entry and
dormant pool counts and native symbol, whether the quote state has finished its startup read, the
newest block it has observed, and whether the chain can quote.

R29. `/metrics` serves Prometheus gauges for version and per-chain registry, cache and dormant
pool counts; `/program-id-to-label` maps the factories and PoolManagers the core's chain table
carries on the enabled chains, not FlowRouterEvm, to their venue (open-source/trades-evm/swap-core.R6).

### The swap core

R30. The swap core is a library crate in this repository, `flow-trades-evm-core`, with no HTTP
server, database, metrics or swap-stream dependency, whose manifest inherits nothing from the
workspace, so its folder builds on its own wherever it is copied. The server is built on it and adds
the swap stream, the API, persistence and metrics.

R31. The core exposes quoting, a typed route of one to three hops, and one route builder that turns
a route and build parameters into the unsigned transaction `/swap` returns; `/swap` calls that
builder, and nothing else encodes a FlowRouterEvm call.

R32. Everything a quote or a build depends on, from pool state with its block, the head block, nonce
and fees to the deadline, router config and token facts, is handed to the core by its caller; the
core keeps no process-wide state, and two instances in one process share nothing.

R33. The core reads a router deployment's version, families, fee rate, referral split, treasury,
wrapped-native token and PoolManager with one public function, which the server uses for R18; a
deployment whose major version the core does not support, or whose wrapped-native token or
PoolManager differ from the chain's table, is refused.

R34. The core is released by tag with a semantic version. A change to the bytes of a transaction
built from an unchanged route, or to the quote from an unchanged pool state, is at least a minor
version, named in the changelog.

R35. Golden builds pin the core's output: for every quotable venue on every chain the core's tables
carry, a recorded pool state at a pinned block with its quote request, quote, build parameters,
unsigned transaction bytes and signing hash, covering direct, two-hop and three-hop routes, native
input, native output and an approval step; the build fails when a quote or bytes differ, until they
are re-recorded in the same commit as the version bump.

R36. The core holds nothing that belongs to one client: no keys, signing, submission, relays,
orders or accounts, and it reads no nonce or fee from chain (`open-source.H1`).

### Swap deadline

R37. Every build carries a deadline, the request's or the build time plus `SWAP_DEADLINE_SECS`
(compiled default 120).

## Boundaries

| Direction | What | Other end |
|-|-|-|
| in | Quote and swap requests; quote subscriptions | Integrator clients |
| in | Decoded pool events, from the logs the stream follows (R9) | open-source/trades-evm/swap-stream |
| in | Pool state at startup, router config, fee history over HTTP RPC | The operator's RPC endpoints |
| in | Configuration: CLI, environment, TOML | The operator |
| uses | Chain table, decoders, pool state, quoting and the builder (R30–R32) | open-source/trades-evm/swap-core |
| out | Quotes; unsigned EIP-1559 transactions and approvals | Integrator clients, who sign and submit |
| out | Calls built for FlowRouterEvm `swap` | `open-source/router-evm/swap-routing` |
| out | Health, metrics, venue labels | The operator's monitoring |
| out (build time) | The swap core, copied unmodified at a tagged release (R30, R34) | `managed/evm-daemon/swap-execution` |
| peer | The same API on Solana | open-source/trades-solana/quote-and-swap-api |

## Edge cases

| Condition | Behaviour |
|-|-|
| `matic` alias on Ethereum | Resolves to Ethereum's wrapped native (R6) |
| `eth` in, wrapped native out | 400: both sides resolve to the same token (R5, R6) |
| Started from the repo directory with no settings | The committed `config.toml` enables `eth` against a placeholder URL (R2) |
| The pool moved against the quote before the swap was mined | Fills if what the recipient receives after the fee clears `minimum_out`, else reverts (R11) |
| A route with a Curve or Balancer hop | 400 (R18) |
| A three-hop quote | Built as one `swap` call (R18) |
| `use_fee_router` false | 400 (R18) |
| `/swap` on a chain with no router in the table or the environment | 400 (R3, R18) |
| Wallet signs the pre-encoded payload as is | It signs nonce 0 (R14) |
| Signed transaction mined after its deadline | Reverts on chain (R37, `open-source/router-evm/swap-routing.R40`) |
| Only the max fee is overridden, below the default priority fee | 400 (R15, R24) |
| Client edits `minimum_out` to zero before `/swap` | 400 (R16) |
| Allowance already equal to the input | No approval returned (R25) |
| Allowance non-zero and not the input | A reset to zero, then an exact approval, before the swap (R25) |
| Malformed JSON body or missing query parameter | Plain-text 4xx from the framework, not the JSON error shape (R27) |
| quote-ws client never sends its first frame | The socket stays open waiting (R13) |
| Body over 64 KiB | Refused (R4) |
| A CLI or environment value equal to the compiled default, the TOML file setting another | The TOML value wins (R2) |

## Open questions

1. `flow-trades-evm@e5ff405` predates the swap core (R30–R37) and the rules amended on 2026-11-02:
   the registry is never filled, `zeroForOne` is always true, V3 is single-tick, health is always
   `ok` and the direct path is still built (`src/api/swap.rs:188-585`). These rules are the target
   the trades-evm build order delivers.
2. The TOML `log_level` never applies because logging starts before the file is read
   (`src/main.rs:37-40`), breaking R2.
3. Fees are a fixed fallback (41 gwei max, 1 gwei priority) set once and never refreshed because the
   fee oracle is not wired (`src/main.rs:147`), breaking R24; Polygon is under-priced.
4. `simulate` is accepted and ignored (`src/api/swap.rs:180-181`), breaking R26, and so is
   `wrap_native`, which duplicates R17. Wiring the unwired simulator, or refusing the field, decides
   what R26 promises.

## Decisions

- **2026-11-02** — Every build carries a deadline, and the only allowance `/swap` asks for is an
  exact one to FlowRouterEvm after a reset, never unlimited and never to Permit2 in 0.1. → R25, R37
- **2026-11-02** — The swap names the configured referrer, which the core checks against the
  router's whitelist. → R18
- **2026-11-02** — The floor binds what the recipient receives after the router fee, on both chains,
  and FlowRouterEvm v2 checks it after its fee. → R11
- **2026-11-02** — A quote is one route of up to three hops, never a split, because the router
  executes one route per call. → R7
- **2026-11-02** — Every swap goes through FlowRouterEvm, as on Solana: the direct path and its
  encoders are deleted, so every EVM swap pays the protocol fee. → R18
- **2026-11-02** — Chains are rows of the core's table, not code; version 0.1.0 carries eth, base,
  bsc, robinhood and arb, and OP and Polygon follow in tier 2. → R1, R3
- **2026-11-02** — The owner adopted the EVM swap core as a library, split like trades-solana's, so
  the server and managed build the same swaps; the design is
  `open-source/trades-evm/swap-core` research 2026-11-02-evm-swap-core. → R30–R36
- **2026-05-23** — `direct_only` defaults to true and request bodies are capped at 64 KiB, matching
  the Solana sibling: fewer pool reads, less MEV and cross-pool slippage exposure, no oversized
  `/swap` bodies. → R4, R5
- **2026-05-22** — `/swap` wraps the transaction in FlowRouterEvm only when the caller sets
  `use_fee_router`; without it the transaction goes to the DEX router and charges no fee. → R18, R20
- **2026-05-21** — Split routes and mixed V2/V3 two-hops are refused on the direct path rather than
  built through a universal router. → R23
- **2026-05-21** — Routes are scoped by chain in the path, `/v1/{chain}/…`, one process serving every
  enabled chain. → R1
- **2026-05-21** — The service returns unsigned EIP-1559 transactions only and never holds keys,
  like the Solana sibling. → R14

## Research
