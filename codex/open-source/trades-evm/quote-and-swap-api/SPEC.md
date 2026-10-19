# Open-source — Trades EVM — Quote and swap API

**Repo:** `trueoriginlabs/flow-trades-evm`
**Owner:** aron
**Updated:** 2026-10-03 · verified against `flow-trades-evm@e5ff405`

## What it is

The HTTP and websocket API of the self-hosted EVM swap binary: one process quotes swaps across up to
six EVM chains and turns a quote into an unsigned EIP-1559 transaction: by default straight to a
DEX router with no fee, or, when the request asks, wrapped in FlowRouterEvm so the protocol fee is
charged. It serves integrators who run it
against their own RPC and sign and submit the transactions themselves. The live swap stream it also
serves is open-source/trades-evm/swap-stream.

## Business rules

### Chains and configuration

R1. One process serves any of six chains, addressed by slug in the path: `eth` (1), `base` (8453),
`bsc` (56), `arb` (42161), `op` (10) and `polygon` (137), plus their aliases. A chain that is
unknown or not enabled gets 400.

R2. Every chain with a `<CHAIN>_HTTPS_ENDPOINT` is enabled unless `--chains` (`CHAINS`) is set, which
is then the exact list; a listed chain that is unknown or has no endpoint refuses startup, and with
no chain enabled the process exits. Settings resolve CLI, then environment, then the TOML file
(`--config`, default `./config.toml`), then the compiled default.

R3. Each chain's FlowRouterEvm address is set by `<CHAIN>_FLOW_ROUTER`. Unset disables the fee path
on that chain (R18); a value that does not parse as an address refuses startup.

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

R7. The quote is the best output across the pair's V2, V3 and Solidly pools: direct pools and, when
`direct_only` is false, two-hop routes through the chain's common quote tokens and two-pool splits.
No route gets 404.

R8. Quotes are computed from in-memory pool state with no RPC on the request path; a pool's state
older than 2 s is treated as absent.

R9. The pool registry and pool state are filled from the chain at runtime, so a quote for a pair
with live liquidity returns a route.

R10. A V3 quote accounts for every tick the trade crosses.

R11. `minimum_out` is `amount_out` × (10,000 − slippage) / 10,000, rounded down, and is a floor on
the gross output before any router fee (open-source/router-evm/swap-routing).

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
pools, amounts or `minimum_out`. The on-chain floor is the only protection, and it is whatever
`minimum_out` the client sent.

R17. Native or wrapped is decided by the quote's native flags (R6) on every path: a native input
sends value, a wrapped input does not, and a native output is unwrapped.

R18. With `use_fee_router` true, `/swap` requires exactly one route and a configured router (R3) and
builds a FlowRouterEvm call with the quote's `minimum_out`: V2, Pancake V2 and
Solidly pools through `swapV2`, V3-shape pools through `swapV3`, Curve through `swapCurve` (needs
the coin indices) and Balancer V2 through `executeSwap` to the Vault. V4 and other families get 400.

R19. On the fee path, `zeroForOne` is true exactly when the input token is the pool's token0.

R20. With `use_fee_router` false (the default), `/swap` calls the chain's DEX router directly and
no fee is charged.

R21. The direct path executes on the quoted pool at the quoted pool's fee tier.

R22. The direct path refuses with 400 a family whose router on that chain is missing or speaks a
different ABI.

R23. The direct path builds one router call for a single route or a two-hop route of two V2 pools
or two V3 pools; a split, a mixed two-hop or more than two routes gets 400.

R24. The default gas limit is 250,000, and max and priority fees come from the chain's recent fee
history; the caller's gwei values override both.

R25. When the wallet's allowance to the spender is below the input, the response carries the
approve transaction to submit first in `approval_required`, for exactly the input amount and never
an unlimited allowance.

R26. `simulate` true simulates the transaction before answering and the response says so in
`simulated`.

### Errors and operations

R27. Errors are JSON `{"error": …}`: validation 400, no route or pool 404, upstream RPC 502,
missing trace or price 503, internal 500 with the detail withheld.

R28. `/health` and `/v1/{chain}/health` report per chain its id, registry pool, cache entry and
dormant pool counts and native symbol, and say whether the chain can quote.

R29. `/metrics` serves Prometheus gauges for version and per-chain registry, cache and dormant
pool counts; `/program-id-to-label` maps the DEX routers and factories the binary knows on the
enabled chains, not FlowRouterEvm, to `<slug>:<Label>`.

## Boundaries

| Direction | What | Other end |
|-|-|-|
| in | Quote and swap requests; quote subscriptions | Integrator clients |
| in | Pool state and fee history over HTTP RPC | The operator's RPC endpoints |
| in | Configuration: CLI, environment, TOML | The operator |
| out | Quotes; unsigned EIP-1559 transactions | Integrator clients, who sign and submit |
| out | Calls built for FlowRouterEvm | `open-source/router-evm/swap-routing` |
| out | Health, metrics, address labels | The operator's monitoring |
| peer | The same API on Solana | open-source/trades-solana/quote-and-swap-api |

## Edge cases

| Condition | Behaviour |
|-|-|
| `matic` alias on Ethereum | Resolves to Ethereum's wrapped native (R6) |
| `eth` in, wrapped native out | 400: both sides resolve to the same token (R5, R6) |
| Started from the repo directory with no settings | The committed `config.toml` enables `eth` against a placeholder URL (R2) |
| Fee-path V2 swap after the pool moved against the quote | The pair is asked for the quoted `amount_out` exactly (`open-source/router-evm/swap-routing`), so it reverts even inside the slippage (R18) |
| Fee path on a Kyber Elastic pool | Built through `swapV3`, which cannot trade one (`open-source/router-evm/swap-routing`) (R18) |
| Wallet signs the pre-encoded payload as is | It signs nonce 0 (R14) |
| Signed transaction mined long after it was built | No path sets a real deadline, so it fills at the later price if it clears `minimum_out` (R16) |
| Only the max fee is overridden, below the default priority fee | 400 (R15, R24) |
| Client edits `minimum_out` to zero before `/swap` | Built as sent; no on-chain floor (R16) |
| `use_fee_router` true on a chain with no router configured | 400 (R3, R18) |
| `use_fee_router` true with a two-hop quote | 400 (R18) |
| Malformed JSON body or missing query parameter | Plain-text 4xx from the framework, not the JSON error shape (R27) |
| quote-ws client never sends its first frame | The socket stays open waiting (R13) |
| Body over 64 KiB | Refused (R4) |
| A CLI or environment value equal to the compiled default, the TOML file setting another | The TOML value wins (R2) |

## Open questions

1. `main.rs` builds every chain's pool registry and cache empty (`src/main.rs:142-146`) and nothing
   fills them (no discovery, fetcher or SQLite load is wired), so every `/quote` and quote-ws tick
   answers 404, breaking R9. Wiring discovery and the fetcher, or feeding the registry from the
   swap stream, decides what "self-hosted quotes" means.
2. The fee path sets `zeroForOne` from `input == step.pool.input_token`, always true for one route
   (`src/api/swap.rs:335`, `:362`), so every swap whose input is token1 reverts on chain,
   breaking R19. The quote must carry the pool's token order for this to be fixable.
3. The direct path hard-codes the V3 fee tier to 3000 (`src/api/swap.rs:605`, two-hop `:560`) and
   sends V2 through the chain's canonical router, which picks its own pair (`:226`), not the quoted
   pool, breaking R21. Carrying the fee tier in the quote, or routing only via the fee path, fixes it.
4. Arbitrum and Polygon have no V2 router (`src/main.rs:207`, `:218`) but `/swap` still builds a
   transaction to address zero (`src/api/swap.rs:244`), and Base and Optimism use Aerodrome and
   Velodrome routers whose ABI differs from V2Router02, breaking R22. Which chains are in scope for
   `/swap` decides the router table.
5. The quote drops the native flags (`src/quote/types.rs:241`), so the direct V2 path treats wrapped
   input as ETH (`src/api/swap.rs:217`) and the fee path can never see the sentinel (`:330`), breaking
   R6 and R17. Adding the flags and emitting the sentinel for the fee path fixes both.
6. The fee path is opt-in and off by default (`src/api/swap.rs:66`), so a default EVM swap pays no
   protocol fee, while the Solana sibling refuses to build without its router. Owner to confirm
   opt-in is intended (R20); making it mandatory replaces R20 and needs multi-route fee-path support.
7. `<CHAIN>_FLOW_ROUTER` that fails to parse silently disables the fee path (`src/main.rs:135-137`),
   breaking R3, and the TOML `log_level` never applies because logging starts before the file is
   read (`src/main.rs:37-40`), breaking R2.
8. Fees are a fixed fallback (41 gwei max, 1 gwei priority) set once and never refreshed because the
   fee oracle is not wired (`src/main.rs:147`), breaking R24; Polygon is under-priced.
9. `approval_required` is always null and `simulate` is accepted and ignored
   (`src/api/swap.rs:180-181`), breaking R25 and R26; so is `wrap_native`, which duplicates R17. The
   approval planner, simulator, submission relays and their config keys, SQLite catalog and
   discovery exist as unwired library code: wire or delete each.
10. The V3 quote uses single-tick math (`src/quote/router.rs:566`) though a multi-tick walker
    exists, so large V3 trades are over-quoted, breaking R10. Health always reports `ok` with no
    quote readiness (`src/api/health.rs:64`), breaking R28.
11. R25's exact-amount approval is unconfirmed policy; the unwired planner approves an unlimited
    amount by design (`src/execution/approval.rs:99`). Owner to confirm R25: wired as is, every
    fee-path wallet would leave its whole balance open to the router's allowance drain
    (`open-source/router-evm/swap-routing`).
12. The fee path always names no referrer (`src/api/swap.rs:348`, `:383`), so the treasury takes the
    whole fee and an integrator cannot earn the referral share, while the Solana sibling pays a
    configured referral wallet. A referrer setting would add a rule beside R18.
13. V4, Curve and Balancer V2 pools have no pool state to quote from (`src/pool/types.rs:282`) and
    Algebra math is a stub (`src/quote/router.rs:603`), though the repo README promises them; so the
    Curve and Balancer fee paths (R18) build only from client-made quotes. Quote them, or narrow R18.

## Decisions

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
