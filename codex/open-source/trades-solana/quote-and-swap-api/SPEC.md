# Open-source — Trades Solana — Quote and swap API

**Repo:** `sigint-zero/flow-trades-solana`
**Owner:** aron
**Updated:** 2026-10-19 · verified against `flow-trades-solana@cd3954e` (v0.5.0)

## What it is

The HTTP and WebSocket surface of the self-hosted Solana swap server: it quotes exact-input swaps
across the venues the server tracks and builds unsigned transactions that wrap every swap in the
on-chain flow-router, which enforces the route minimum and charges the protocol fee. Integrators,
bots and wallet backends run it against their own RPC and sign and submit what it returns
themselves. Pool state behind the quotes is open-source/trades-solana/pool-state; the observed-swap
feed is open-source/trades-solana/swap-stream.

## Business rules

### Surface and access

R1. One listener (default `127.0.0.1:8080`, `LISTEN_ADDR`) serves `GET /quote`, `POST /swap`,
`GET /health`, `GET /metrics`, `GET /program-id-to-label`, `WS /quote-ws` and `WS /swap-stream`.

R2. The API has no authentication, rate limit or API key, and allows any CORS origin, method and
header. Exposing it beyond localhost is the operator's decision and risk.

R3. A request body over 64 KB is refused.

R4. The server never holds, requests or uses a private key: `/swap` returns an unsigned
transaction, and the caller signs and submits it.

R5. Handler errors are JSON `{"error": ...}`: validation 400, no route or unknown pool 404, RPC,
execution and internal failures 500 with the detail withheld. A malformed or oversize body or query
is refused by the HTTP framework before any handler, not in that shape.

R6. The server refuses to start without an RPC URL.

### Quoting

R7. `/quote` takes `input` and `output` (distinct base58 mints), `amount` (integer string above
zero, atomic input units), `slippage` (bps, default 50, at most 10,000), `direct_only` (default
true), `dexes` and `exclude` (comma-separated venue labels, exact match) and `mode`, where anything
other than `ExactIn` is refused.

R8. Quotes are exact-input only. `amount_out` is what the route delivers to the user's output
account, net of Token-2022 transfer fees on both legs and before the router fee. Each route step
reports its own amounts and the venue fee in the token the venue charges it in.

R9. `minimum_out` bounds what the recipient receives after the router fee. The floor is
`floor(net × (10000 − slippage) / 10000)`, where
`net = amount_out − floor(amount_out × fee_bps / 10000)`, and `minimum_out`, which the router
checks on the gross output before its fee
(open-source/router-solana/swap-routing.R13), is the least gross output whose remainder after the
fee, rounded down as the router rounds it, is at least that floor.

R10. `platform_fee` reports the router's fee rate and `floor(amount_out × fee_bps / 10000)` in the
output token. It is informational: the user receives `amount_out` less that fee, and neither
`amount_out` nor `minimum_out` is reduced by it.

R11. Candidates are every quotable pool for the pair and, with `direct_only=false`, 2- and 3-hop
routes through the bridge mints SOL, USDC, USDT and PYUSD. The search is greedy: only the best
first-hop pool per bridge, and the best second hop per bridge pair, is extended.

R12. Each later hop is priced on the previous hop's guaranteed output,
`max(1, floor(out × (10000 − min(slippage, 9999)) / 10000))`, which is exactly what `/swap`
spends on it (R30).

R13. The route with the highest `amount_out` wins, and on a tie the one with fewer hops. Split
routes are never offered.

R14. A quote prices every pool it has priced before from memory without waiting on RPC; only a
pool never priced costs RPC reads (open-source/trades-solana/pool-state).

R15. A quote's `slot` is the highest slot the server has seen, from ingested blocks or the
blockhash refresh, 0 before the first; it is not the slot of the state priced.

R16. A concentrated-liquidity or bin quote walks no further than the tick or bin arrays one swap
instruction carries, and a CLMM walk no further than one transaction's compute budget allows (at
most 1.2M units for the hop); a size that cannot execute is not quoted.

### Building swaps

R17. `/swap` takes `wallet`, `quote` (as `/quote` returned it), and optionally `priority_fee`,
`compute_limit`, `simulate`, `tip` and `tx_version`. It returns the base64 transaction, its
version, the last valid block height, the compute limit, the priority fee and, when asked, the
simulation result.

R18. The user's wallet is the only signer and the fee payer of every transaction `/swap` builds: it
pays the network and priority fees, any tip, the SOL it wraps, and the rent of every account the
transaction creates, the router's fee accounts included (R25).

R19. `/swap` builds routes of one to three hops and refuses a quote with no route or more than
three.

R20. `/swap` refuses a quote that is not internally consistent: the hops' mints chain from the
quote's `input_token` to its `output_token`, and `minimum_out` parses and is above zero.

R21. Before building on a pool, `/swap` re-reads any pool whose cached state is older than 3 s;
if the read fails it builds on the cached state.

### Router wrap and fees

R22. Every swap `/swap` builds is one flow-router swap instruction around the DEX instructions;
there is no unwrapped path. When the router config could not be read at startup, every `/swap`
fails while `/quote` keeps answering.

R23. The router is the compiled-in first-generation deployment unless `ROUTER_PROGRAM_ID` names
another. The account layout follows the program id: the first-generation id gets the legacy
layout, any other id the `TransferChecked` layout (open-source/router-solana/swap-routing).

R24. The fee rate and treasury wallet come only from the router's on-chain config, read once at
startup; no flag, environment variable or file sets them.

R25. With a non-zero fee, fee accounts are the treasury's and the referral wallet's associated
token accounts for the output mint; one not yet confirmed on chain gets an idempotent create
instruction paid by the user's wallet. With a zero fee no fee account is created or read and no
referral is passed.

R26. `REFERRAL_ACCOUNT` names an integrator wallet: the server derives its token account for each
output mint and appends its integrator PDA, so the router pays it the referral share.

R27. `platform_fee` and `/health` report the total fee the user is charged; neither reports the
integrator's share of it.

R28. With a non-zero fee, `/swap` refuses an output mint the configured router cannot charge: a
Token-2022 mint with a transfer-hook program under either layout, and a Token-2022 transfer-fee
mint under the legacy layout, whose plain `Transfer` such a mint rejects.

R29. A pump.fun bonding sell pays native SOL: the transaction wraps exactly `minimum_out` lamports
into the user's WSOL account inside the router, so the router charges its fee on the route
minimum, not on the actual proceeds, and the surplus reaches the user as native SOL.

### Multi-hop

R30. A later hop spends exactly the previous hop's guaranteed output (R12). Every intermediate hop
carries a DEX floor of its own guaranteed output and the last hop the route minimum, each at least
1; any surplus stays in the user's intermediate token account.

R31. A swap never spends or unwraps balances the user held before the transaction: a short hop
fails rather than drawing on an existing intermediate balance, and only WSOL the swap itself
created is unwrapped.

### Transactions

R32. With `tx_version` omitted the server builds v0 (with the operator's lookup tables, else a
legacy message) and rebuilds as v1 when that exceeds 1,232 bytes; `tx_version: 0` refuses an
oversized build; `tx_version: 1` always builds v1 (4,096 bytes, at most 64 accounts and 64
instructions, no lookup tables, compute budget in the header).

R33. The compute limit is the caller's, else 400k, 600k or 800k units for one, two or three hops,
raised to the walk estimate of any CLMM or DLMM hop and capped at 1.4M. With `simulate` and no
caller limit the transaction is simulated at 1.4M and the limit set to the units used × 1.1 plus
1,000; a failed simulation still returns the transaction with the failure.

R34. `priority_fee` is a total in lamports (default 5,000), turned into a per-unit price over the
compute limit; the server does not estimate fees.

R35. A `tip` is a system transfer of more than zero lamports from the wallet to any address the
caller names, placed last.

### Quote stream

R36. `/quote-ws` waits up to 30 s for a subscription `{input_mint, output_mint, amount (number),
slippage_bps?, interval_ms?}` (interval default 1,000 ms, at least 100), then pushes a full quote
each interval, skipping ticks a slow quote overran. A failed quote sends `{"error"}` and streaming
continues; a new valid subscription replaces the current one, an invalid one is reported and the
current one continues. A missing or invalid first subscription gets an error and the socket closes.

R37. `/quote-ws` quotes always include multi-hop routes and cannot filter venues.

### Operations and configuration

R38. `/health` reports pool, registry, database and dormant counts, blockhash age, stream
counters, lookup-table counts, and the router's program id, config address, referral wallet, fee
rate and layout (null when the config was not read). It reflects liveness and staleness in
`status`.

R39. `/metrics` serves Prometheus counters and gauges for quotes, quote latency, cache, registry
and database sizes, stream updates and errors, and discovery.

R40. `/program-id-to-label` returns the 21 venue program ids with the labels used in quote `dex`
fields, `dexes`/`exclude` filters and the swap stream.

R41. Configuration precedence is command-line flag, then environment variable, then
`config.toml`, then the compiled default, for every key; a file that cannot be read or parsed is
reported in the log.

### The swap core

R42. The swap core is a library crate in this repository with no HTTP server, database, metrics or
Geyser dependency, whose manifest inherits nothing from the workspace, so its folder builds on its
own wherever it is copied. The server is built on it and adds the ingest lane, the API,
persistence and metrics.

R43. The core exposes quoting, a typed route, and one route builder that turns a route, a wallet
and build parameters into the unsigned transaction `/swap` returns (R17–R35). `/swap` calls that
builder, and nothing else builds a swap.

R44. Everything a quote or a build depends on, from chain time and slot to router config, lookup
tables, blockhash and fee tiers, is handed to the core by its caller; a caller that hands in
nothing gets the compiled defaults its documentation states.

R45. The core reads a router deployment's fee rate, treasury and layout with one public function,
which the server uses for R24.

R46. The core is released by tag with a semantic version. A change to the bytes of a transaction
built from an unchanged route is at least a minor version, named in the changelog.

R47. Golden builds pin the core's output: recorded pool states and routes for every quotable venue
with a live funded pool, direct and multi-hop, and for the builder's default compute budget, are stored with their unsigned transaction bytes, and the build fails when the
bytes differ, until they are re-recorded in the same commit as the version bump.

R48. The core holds nothing that belongs to one client: no keys, signing, submission, relays,
orders or accounts (`open-source.H1`).

## Boundaries

| Direction | What | Other end |
|-|-|-|
| in | Quote requests, swap requests, quote-stream subscriptions | integrator clients, unauthenticated |
| out | Quotes; unsigned v0 or v1 transactions; simulation results | integrator clients, who sign and submit |
| in | Pool state, vault balances, ticks, bins, mint facts, observed fees, latest slot | open-source/trades-solana/pool-state |
| in | Router config (fee rate, treasury) at startup; blockhash; simulation; token programs; fee-account existence | the operator's RPC |
| out | One router swap instruction per transaction, in the router's account layout | open-source/router-solana/swap-routing |
| out | Health and Prometheus metrics | the operator |
| out | Described, never defined, by | docs-site (`sigint-zero/flow-trades.github.io`) |
| out (build time) | The swap core, copied unmodified at a tagged release (R42) | `managed/sol-daemon/swap-execution` |

## Edge cases

| Condition | Behaviour |
|-|-|
| Router config unreadable at startup | `/quote` reports the compiled default of 50 bps; every `/swap` fails (R22) |
| Router fee is zero | No fee accounts created or read, no referral passed; treasury wallet in the unread slot (R25) |
| Fee account missing on chain | Idempotent create paid by the user, every build until one is confirmed (R25) |
| `slippage=10000` | `minimum_out` is 0, which `/swap` must refuse (R9, R20) |
| Quote returned to `/swap` minutes later | Built from the old amounts without re-pricing (R21, open question 2) |
| Quote whose `output_token` differs from its last hop's | Must be refused; today, with `minimum_out` 0, the router measures an account the swap never pays: no floor, no fee (R20, open question 1) |
| Quote with four routes | Refused (R19) |
| Token-2022 output with a transfer-hook program, fee above zero | Refused (R28) |
| Token-2022 transfer-fee output on the legacy router, fee above zero | Must be refused; today it builds and reverts on chain (R28) |
| Referral wallet not whitelisted on the router, fee above zero | Every swap reverts on chain with `Unauthorized` (R26) |
| pump.fun bonding sell | Fee charged on `minimum_out`, surplus paid as native SOL (R29) |
| SOL leg with WSOL already in the wallet | Must unwrap only what the swap wrapped; today cleanup unwraps all of it (R31, open question 4) |
| v0 over 1,232 bytes, version omitted / pinned to 0 | Rebuilt as v1 / refused (R32) |
| Simulation RPC fails | Transaction returned with `success: false` (R33) |
| No slot seen yet (first moments after start) | `slot` is 0 (R15) |

## Open questions

1. `/swap` takes a `minimum_out` of 0 as the router floor (one hop: the DEX floor too) and never
   checks the top-level `input_token`/`output_token` against the hops (`src/api/swap.rs:398-404`,
   `:620`). A mismatched `output_token` with floor 0 makes the router measure an account the swap
   never pays: no slippage protection and no fee. Enforcing R20 closes both.
2. `/swap` neither re-prices nor ages nor authenticates the quote; `quote.slot` is never read
   (`src/api/swap.rs:291`). An expiry or re-quote would turn a stale quote into an error instead of
   a revert or a bad fill; whether the server should own that, given the client signs, is undecided.
3. The output check refuses only transfer-hook mints, for both layouts (`src/api/swap.rs:505`), so a
   transfer-fee output on the default legacy router builds and reverts on chain. Making R28 true
   turns those reverts into 400s; should the default router stay first-generation?
4. The router never reads intermediate accounts (`flow-router-solana/src/processor.rs:336`), so a
   hop whose venue floor does not bind can be topped up from an existing balance, and SOL legs close
   the whole WSOL account (`src/execution/amms/meteora.rs:61`). R31 needs router or builder changes.
5. Charging the fee on the wrapped minimum for pump.fun bonding sells
   (`src/execution/amms/pumpfun.rs:161-164`) leaves fee revenue short by the slippage margin on
   every such sell. Is that accepted, or should the router measure native SOL?
6. A referral wallet is never checked against the router's integrator whitelist
   (`src/main.rs:411-413`); a startup check would turn a silently broken deployment into a refusal.
7. Should the referral split be read and reported, and should quotes show the user's net after fee
   (`src/main.rs:422-424` reads only fee rate and treasury)? Integrators cannot see their share.
8. With the config unread, `/quote` advertises the compiled 50 bps (`src/quote/router.rs:26`) while
   every `/swap` fails; refusing or reporting null instead changes R22 and R10.
9. Accepted and ignored: `max_accounts` (`src/quote/types.rs:59`), `auto_wrap_sol` and
   `compute_price` (`src/api/swap.rs:27-28`). Implement them or refuse them?
10. A file value applies only where the flag still equals its default (`src/config_file.rs:96-181`),
    so `log_level` and the warm/snapshot keys never apply; the router id and swap-stream keys have no
    file key; a parse error is logged before logging starts (`src/main.rs:31-45`). R41 needs fixes.
11. `/health` always reports `status: "ok"` (`src/api/health.rs:31`), and the stream, error and
    discovery counters are registered but never incremented (`src/api/metrics.rs:93-102`). R38 and
    R39 need a staleness definition and wired counters.
12. Every route step names the hop's input mint as `fee_token` (`src/quote/router.rs:1136`), though
    pump.fun bonding sells charge in SOL; the label map lacks "Pumpup Bonding", which quotes return,
    and names OnChain Labs differently (`src/constants.rs:78-100`). R8 and R40 need these fixed.
13. R9's net floor is not built at `flow-trades-solana@de3e09c`: `minimum_out` floors the gross
    output, so the user can net up to the router fee below their slippage (R9, R10).
14. README says the live suites simulate and never submit (`README.md:390`), but nine test files sign
    with `SIM_PRIVATE_KEY` and submit mainnet transactions (`tests/e2e_mainnet_swaps.rs:719`). Gate
    them or correct the README before anyone runs them with a funded key.
15. Drift: `config.toml:23-34`, `.env.example:13-21` describe a hardcoded 0.5% fee split 70/30 and a
    nonexistent `FEE_ACCOUNT`; `src/config.rs:114` calls `REFERRAL_ACCOUNT` a token account; README says
    1–5 hops (`README.md:179`) and `/health` reports the split (`:286`); docs list live venues as not
    quoted (`docs.html:338-339`), "~5 bps multi-hop" (`:351`), 1–5 hops, v0.3.0 (`index.html:334, 371`).
16. R44 is met with process-wide state behind public setters: the cluster clock and slot, the
    platform fee, pump.fun fee tables and recipients, and the tick, bin and mint caches
    (`crates/core/src/build.rs` module notes). Two quoters in one process share it; making it
    per-instance would let them differ, at the cost of touching every venue's quote path.
17. Pumpup's AMM is quotable but has no golden build (R47): no pool of it had funded vaults when
    the goldens were recorded. A funded pool would let one be recorded.

## Decisions

- **2026-11-02** — Owner: the floor bounds what the user receives after the router's fee on both
  chains; the server adds the fee to the minimum it hands the gross-checking router. → R9
- **2026-10-19** — R44 is satisfied by process-wide state behind public setters with documented
  defaults, and R47 by every venue with a live funded pool; both rulings came with the swap-core
  build (owner's delegate). → R47
- **2026-10-19** — The owner adopted the swap core as a library: the quoter, route search,
  executors and router wrap move into a server-free crate with a public route builder and golden
  builds, so the managed daemon builds the same swaps. → R42–R48
- **2026-10-19** — Owner direction: the quoter, route search, executors and router wrap become a library that
  the server is built on and other programs can link; the design is research
  2026-10-19-swap-core-library, open until its rules are adopted.
- **2026-09-23** — `/swap` refuses Token-2022 outputs whose transfer hook has a program set,
  because the router passes no hook accounts when it charges its fee. → R28
- **2026-09-23** — Every hop carries a non-zero DEX floor, because pump.fun AMM rejects a zero
  minimum; an intermediate hop's floor is what the next hop spends. → R30
- **2026-09-23** — `/swap` without `tx_version` falls back to v1 when the route does not fit 1,232
  bytes. → R32
- **2026-09-23** — `ExactOut` is refused, because the router executes exact-input swaps and the
  amount was being read as an input. → R7
- **2026-09-23** — On equal output the route with fewer hops wins: fewer accounts, compute units
  and pools that can move. → R13
- **2026-09-23** — A CLMM quote covers only what one transaction executes, and simulation without a
  caller limit runs at 1.4M units. → R16, R33
- **2026-09-23** — A new `/quote-ws` subscription replaces the current one, and overrun ticks are
  skipped. → R36
- **2026-09-20** — The fee rate is read from the router's on-chain config, and a zero-fee router
  creates no fee accounts. → R24, R25
- **2026-09-18** — The router account layout is selected by program id through
  `ROUTER_PROGRAM_ID`. → R23
- **2026-09-18** — Later hops are quoted on the previous hop's guaranteed output. → R12

## Research

- [2026-10-19 — The swap core as a library](research/2026-10-19-swap-core-library.md) — aron (Claude) — adopted (R42–R48)
