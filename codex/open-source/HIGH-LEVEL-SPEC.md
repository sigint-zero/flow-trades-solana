# Open-source — High-Level Spec

**Repo:** `sigint-zero/flow-trades-solana`, `sigint-zero/flow-router-solana`, `trueoriginlabs/flow-trades-evm`, `trueoriginlabs/flow-router-evm`, `sigint-zero/flow-trades.github.io`
**Owner:** aron
**Updated:** 2026-10-03 · verified against `flow-trades-solana@de3e09c`, `flow-router-solana@581aa70`, `flow-trades-evm@e5ff405`, `flow-router-evm@7bd82f3`; the docs site describes and was not verified

## Role and boundary

Open-source is what an integrator runs and builds on: a Solana and an EVM swap server, each one
binary against the integrator's own RPC, and the two on-chain routers their swaps pass through. The
servers quote exact-input swaps, return unsigned transactions and stream every swap they see; the
routers run the swap, enforce its floor and charge the protocol fee. Nothing here holds a user's
key, submits a transaction or needs a Flow-run service. It shares the routers with managed but no
code or data (`flow.H8`), and every root principle binds it (`flow.H1` to `flow.H9`).

## Parts

The picture is in [README.md](README.md).

| Part | Owns | Code | Rules |
|-|-|-|-|
| [trades-solana](trades-solana/) | The Solana server: ingest lanes and pool state, quotes and router-wrapped swaps, the swap stream | `sigint-zero/flow-trades-solana` | 87 (21 + 48 + 18) |
| [router-solana](router-solana/) | The Solana router program: config, the N-hop swap instruction, the fee | `sigint-zero/flow-router-solana` | 22 |
| [trades-evm](trades-evm/) | The EVM server for up to six chains: quotes, swaps on the fee and direct paths, the swap stream | `trueoriginlabs/flow-trades-evm` | 44 (29 + 15) |
| [router-evm](router-evm/) | FlowRouterEvm, one immutable contract per chain: entry points, floor, fee, funds safety | `trueoriginlabs/flow-router-evm` | 34 |
| docs-site | The public landing page and docs for trades-solana; describes, never defines | `sigint-zero/flow-trades.github.io` | none |

## Data ownership

| Store | Data | Single writer | Readers |
|-|-|-|-|
| router-solana config account, per deployment | admin, fee rate, treasury, referral split | the deploying authority, once (`open-source/router-solana/swap-routing.R2`, `R4`); today any signer (question 6) | the program; trades-solana at startup |
| router-solana integrator accounts | the whitelist | the admin (`open-source/router-solana/swap-routing.R7`) | the program |
| router-evm contract | fee rate, split, treasury, wrapped native, admin | the constructor, once (`open-source/router-evm/swap-routing.R1`) | the contract |
| router-evm storage | the whitelist | the admin (`open-source/router-evm/swap-routing.R3`) | the contract |
| Treasury and integrator token accounts | fee shares | the router, in the swap's transaction; on Solana the user's wallet creates them (`open-source/trades-solana/quote-and-swap-api.R25`) | their owners |
| Router balances between transactions | nothing (`open-source/router-evm/swap-routing.R28`) | none | none |
| trades-solana memory, SQLite and files | pools, state, prices | `open-source/trades-solana/HIGH-LEVEL-SPEC.md` | trades-solana |
| trades-evm memory | pools, decimals, prices | `open-source/trades-evm/HIGH-LEVEL-SPEC.md` | trades-evm |

No server writes anything on chain; every transaction is signed and sent by the integrator's user.

## Principles

H1. Nothing open-source holds a key: a server returns unsigned transactions that the user's wallet
signs, submits and pays for, and a router signs for nothing
(`open-source/trades-solana/quote-and-swap-api.R4`, `R18`,
`open-source/trades-evm/quote-and-swap-api.R14`, `open-source/router-solana/swap-routing.R12`).

H2. Self-hosted means self-sufficient: each server runs as one binary against the operator's own RPC
or Geyser and needs no Flow-run service; a Flow node is at most an endpoint the operator chose
(`open-source/trades-solana/pool-state.R1`, `open-source/trades-evm/quote-and-swap-api.R2`,
`managed/data-plane/serving.R29`).

H3. A router alone fixes what a swap is charged. Fee rate, split and treasury live in the router's
own state, set once at deployment; a server reads them or leaves them to the router, and never sets
them (`open-source/router-solana/swap-routing.R2`, `open-source/router-evm/swap-routing.R1`,
`open-source/trades-solana/quote-and-swap-api.R24`).

H4. Both routers charge one fee model: `floor(gross × fee_bps / 10000)` in the output token, capped
at 10,000 bps, of which `floor(fee × referral_split_bps / 10000)` goes to an admin-whitelisted
integrator and the rest to the treasury, in the swap's own transaction. A named integrator that is
not whitelisted reverts the swap, and the whitelist is the admin's only power
(`open-source/router-solana/swap-routing.R3`, `R7`, `R11`, `R17`,
`open-source/router-evm/swap-routing.R2`, `R3`, `R16`, `R18`).

H5. A quote's `minimum_out` is `floor(amount_out × (10000 − slippage) / 10000)`, the router checks
it on the gross output before its fee, and a server never builds a swap with a zero floor
(`open-source/trades-solana/quote-and-swap-api.R9`, `R20`,
`open-source/trades-evm/quote-and-swap-api.R11`, `open-source/router-solana/swap-routing.R13`,
`open-source/router-evm/swap-routing.R15`).

H6. Quotes are exact-input and answer from memory: no pool already priced costs an RPC read on the
request path (`open-source/trades-solana/quote-and-swap-api.R7`, `R14`,
`open-source/trades-evm/quote-and-swap-api.R8`, `R12`).

H7. A router moves only the signer's own funds, in the swap it routes, and keeps none; a server
never builds a swap that spends a balance the user held before it
(`open-source/router-solana/swap-routing.R12`, `open-source/router-evm/swap-routing.R27`, `R28`,
`open-source/trades-solana/quote-and-swap-api.R31`).

H8. The two servers present one interface. Quotes take `input`, `output`, `amount`, `slippage`
(default 50 bps, at most 10,000), `direct_only` (default true), `dexes` and `exclude`; bodies stop
at 64 KiB; errors are JSON with validation 400, no route 404 and internal detail withheld; stream
subscribers send one filter on dex, mint, pool and minimum USD, and an unknown field closes them
(`open-source/trades-solana/quote-and-swap-api.R3`, `R5`, `R7`,
`open-source/trades-evm/quote-and-swap-api.R4`, `R5`, `R27`,
`open-source/trades-solana/swap-stream.R14`, `open-source/trades-evm/swap-stream.R11`).

H9. A swap stream never waits for a subscriber: swaps pass through one bounded broadcast buffer, a
subscriber that falls behind is told how many it lost and stays connected, and every subscriber is
pinged every 30 s (`open-source/trades-solana/swap-stream.R17`, `R18`,
`open-source/trades-evm/swap-stream.R13`).

H10. A stream amount is an atomic-unit integer string with the token's real decimals, and a USD
value comes only from a stablecoin side at one dollar or a native side at an exchange price
refreshed off the parsing path, else it is null (`open-source/trades-solana/swap-stream.R9`, `R11`,
`R12`, `open-source/trades-evm/swap-stream.R7`, `R8`, `R10`).

H11. A server never runs quietly misconfigured, and its health tells the truth: configuration it
cannot honour refuses startup, and health reports whether it can quote and how fresh it is
(`open-source/trades-solana/quote-and-swap-api.R6`, `R38`,
`open-source/trades-evm/quote-and-swap-api.R2`, `R3`, `R28`,
`open-source/trades-evm/swap-stream.R2`, `R15`).

H12. Every configuration key resolves the same way: command-line flag, then environment, then the
TOML file, then the compiled default (`open-source/trades-solana/quote-and-swap-api.R41`,
`open-source/trades-evm/quote-and-swap-api.R2`).

H13. A server is unauthenticated, listens on localhost by default and allows any CORS origin;
exposing it is the operator's decision (`open-source/trades-solana/quote-and-swap-api.R1`, `R2`,
`open-source/trades-evm/quote-and-swap-api.R4`).

## Build order and status

Built: trades-solana at `de3e09c`, quoting 19 of its 21 venues and wrapping every swap in the
first-generation router by default. router-solana's second generation is built at `581aa70`, with
no deployment recorded; the first generation is deployed and immutable, its source absent.
trades-evm at `e5ff405` serves its API and stream but cannot quote (`flow` step 6, not a priority).
router-evm at `7bd82f3` is built, with no deployment recorded.

Next, in order; steps 1 and 2 gate any new router deployment. Component detail is in
[trades-solana/HIGH-LEVEL-SPEC.md](trades-solana/HIGH-LEVEL-SPEC.md) and
[trades-evm/HIGH-LEVEL-SPEC.md](trades-evm/HIGH-LEVEL-SPEC.md).

| Step | What | Checkpoint |
|-|-|-|
| 1 | router-evm: close the allowance drain, refund unspent input, bound forwarded ETH | drain tests through `executeSwap`, `swapMulti` and `swapCurve` move nothing a victim approved, and the router's balance is zero after every test swap (`open-source/router-evm/swap-routing.R27`, `R28`, `R34`) |
| 2 | router-solana second generation: gated init, pre-funding proof, 128-bit fee maths, deployment recorded | on a test deployment a stranger's `initialize_config` is refused and a pre-funded config still initialises; the id and admin are in the spec (`open-source/router-solana/swap-routing.R4`, `R5`, `R18`) |
| 3 | trades-solana: refuse what the router cannot honour, gate the suites that sign | trades-solana step 1 and 2 checkpoints |
| 4 | trades-solana: pool state and health that tell the truth | trades-solana steps 3 and 4 |
| 5 | trades-evm: quote from live state, fix the fee and direct paths, fix decimals | trades-evm steps 1 to 3; its fee path waits on step 1 |

## Open questions

1. H5: `open-source/trades-evm/quote-and-swap-api.R16` builds whatever floor the client sends, zero
   included, against H5 and `open-source/trades-solana/quote-and-swap-api.R20`. trades-evm gains a
   refusal rule, or H5 changes first.
2. H5: whether the floor binds gross or net is for the owner
   (`open-source/router-solana/swap-routing` OQ 3, `open-source/router-evm/swap-routing` OQ 11,
   `open-source/trades-solana/quote-and-swap-api` OQ 13); router-evm's own ABI comments call
   `minAmountOut` post-fee.
3. H3: an EVM swap takes the router only when asked (`open-source/trades-evm/quote-and-swap-api` OQ
   6), while every Solana swap is routed. The answer decides whether the direct path stays.
4. H4: trades-evm never names a referrer (`open-source/trades-evm/quote-and-swap-api` OQ 12), and
   trades-solana neither checks its referral wallet against the whitelist nor reports the split
   (`open-source/trades-solana/quote-and-swap-api` OQ 6, 7).
5. H7: router-evm lets anyone spend allowances granted to it and keeps stray balances
   (`open-source/router-evm/swap-routing` OQ 1 to 3, 7, 8); router-solana never reads intermediate
   accounts, so a short hop can draw on an old balance
   (`open-source/trades-solana/quote-and-swap-api` OQ 4).
6. Data ownership: anyone can write a new router-solana config first or brick it by pre-funding
   (`open-source/router-solana/swap-routing` OQ 1, 2). Who holds each router's admin, treasury and
   upgrade authority is unrecorded (`open-source/router-solana/swap-routing` OQ 8, 9,
   `open-source/router-evm/swap-routing` OQ 9, 10).
7. H10: trades-evm reads no decimals past its seed list and seeds BSC stables wrong
   (`open-source/trades-evm/swap-stream` OQ 1, 2); its native price has no fallback or age bound
   that trades-solana's has (OQ 8); `ui_amount` is exact on EVM and f64 on Solana (`swap-stream` OQ
   9).
8. H11: both servers report `ok` whatever their state
   (`open-source/trades-solana/quote-and-swap-api` OQ 11,
   `open-source/trades-evm/quote-and-swap-api` OQ 10, `open-source/trades-evm/swap-stream` OQ 6),
   and trades-evm drops a bad router address or streaming mode silently (OQ 7; stream OQ 4).
9. H12: both servers apply a file value only where the flag still equals its default, and some keys
   are dead (`open-source/trades-solana/quote-and-swap-api` OQ 10,
   `open-source/trades-solana/pool-state` OQ 5, `open-source/trades-evm/quote-and-swap-api` OQ 7).
10. H6: trades-evm's pool registry is never filled, so every quote is a 404
    (`open-source/trades-evm/quote-and-swap-api` OQ 1).

## Decisions

- **2026-09-20** — The Solana server reads the fee rate and treasury from the router's on-chain
  config, and that config is write-once with no update instruction. → H3
- **2026-05-23** — The EVM server matches its Solana sibling: `direct_only` true by default, 64 KiB
  bodies, decimal-string amounts and a subscribe filter that refuses unknown fields. → H8, H10
- **2026-05-22** — The EVM router matches the Solana router: gross pre-fee floor, a 10,000 bps cap,
  referrals only to whitelisted integrators, at most five hops. → H4, H5
- **2026-05-22** — An EVM swap goes through FlowRouterEvm only when the caller sets
  `use_fee_router`; otherwise it goes to the DEX router and pays no fee.
- **2026-05-21** — The EVM server returns unsigned EIP-1559 transactions only and holds no key, like
  the Solana sibling. → H1
