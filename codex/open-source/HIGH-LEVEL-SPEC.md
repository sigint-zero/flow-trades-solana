# Open-source — High-Level Spec

**Repo:** `sigint-zero/flow-trades-solana`, `sigint-zero/flow-router-solana`, `trueoriginlabs/flow-trades-evm`, `trueoriginlabs/flow-router-evm`, `sigint-zero/flow-trades.github.io`
**Owner:** aron
**Updated:** 2026-11-02 · verified against `flow-trades-solana@de3e09c`, `flow-router-solana@581aa70`, `flow-trades-evm@e5ff405`, `flow-router-evm@7bd82f3`; the docs site describes and was not verified

## Role and boundary

Open-source is what an integrator runs and builds on: a Solana and an EVM swap server, each one
binary against the integrator's own RPC and each built on its chain family's swap core library, and
the two on-chain routers their swaps pass through. The servers quote exact-input swaps, return
unsigned transactions and stream every swap they see; the routers run the swap, enforce its floor
and charge the protocol fee on every swap. Nothing here holds a user's key, submits a transaction or
needs a Flow-run service. It shares the routers and the swap core releases with managed but no
running code or data (`flow.H8`), and every root principle binds it (`flow.H1` to `flow.H11`).

## Parts

The picture is in [README.md](README.md).

| Part | Owns | Code | Rules |
|-|-|-|-|
| [trades-solana](trades-solana/) | The Solana server: ingest lanes and pool state, quotes and router-wrapped swaps, the swap stream | `sigint-zero/flow-trades-solana` | 87 (21 + 48 + 18) |
| [router-solana](router-solana/) | The Solana router program: config, the N-hop swap instruction, the fee | `sigint-zero/flow-router-solana` | 22 |
| [trades-evm](trades-evm/) | The EVM swap core library and the server on it: verified chain tables, exact quotes, every swap through router-evm, the swap stream | `trueoriginlabs/flow-trades-evm` | 84 (35 + 33 + 16) |
| [router-evm](router-evm/) | FlowRouterEvm, an immutable typed-route contract at one address per version: typed hops, callbacks, net floor, fee, funds safety, deployment | `trueoriginlabs/flow-router-evm` | 47 in force (64 numbered) |
| docs-site | The public landing page and docs for trades-solana; describes, never defines | `sigint-zero/flow-trades.github.io` | none |

## Data ownership

| Store | Data | Single writer | Readers |
|-|-|-|-|
| router-solana config account, per deployment | admin, fee rate, treasury, referral split | the deploying authority, once (`open-source/router-solana/swap-routing.R2`, `R4`); today any signer (question 6) | the program; trades-solana at startup |
| router-solana integrator accounts | the whitelist | the admin (`open-source/router-solana/swap-routing.R7`) | the program |
| router-evm contract | fee rate, split, treasury, wrapped native, PoolManager | the constructor, once (`open-source/router-evm/swap-routing.R56`) | the contract |
| router-evm storage | the whitelist and the admin | the admin; the admin role moves only by a two-step handover (`open-source/router-evm/swap-routing.R55`) | the contract |
| Treasury and integrator token accounts | fee shares | the router, in the swap's transaction; on Solana the user's wallet creates them (`open-source/trades-solana/quote-and-swap-api.R25`) | their owners |
| Router balances between transactions | nothing (`open-source/router-evm/swap-routing.R28`) | none | none |
| trades-solana memory, SQLite and files | pools, state, prices | `open-source/trades-solana/HIGH-LEVEL-SPEC.md` | trades-solana |
| trades-evm swap core release | chain and venue rows with how each address was verified | the verify tool, through a reviewed commit (`open-source/trades-evm/swap-core.R3`, `R4`) | trades-evm; any program that links the core |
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
them (`open-source/router-solana/swap-routing.R2`, `open-source/router-evm/swap-routing.R56`,
`open-source/trades-solana/quote-and-swap-api.R24`).

H4. Both routers charge one fee model: `floor(gross × fee_bps / 10000)` in the output token, capped
at 10,000 bps, of which `floor(fee × referral_split_bps / 10000)` goes to an admin-whitelisted
integrator and the rest to the treasury, in the swap's own transaction. A named integrator that is
not whitelisted reverts the swap, and the admin's only powers are the whitelist and, on router-evm,
a two-step handover of the admin role (`open-source/router-solana/swap-routing.R3`, `R7`, `R11`,
`R17`, `open-source/router-evm/swap-routing.R2`, `R55`, `R16`, `R18`).

H5. A quote's `minimum_out` bounds what the recipient receives after the router fee and is never
zero: router-evm checks it on the net output after its fee, and router-solana, which checks the
gross output before its fee, is handed the least gross whose remainder after the fee meets it
(`open-source/trades-solana/quote-and-swap-api.R9`, `R20`, `open-source/trades-evm/swap-core.R20`,
`R31`, `open-source/trades-evm/quote-and-swap-api.R11`, `R16`,
`open-source/router-solana/swap-routing.R13`, `open-source/router-evm/swap-routing.R53`).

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
first-generation router by default. router-solana's second generation is built at `581aa70`, with no
deployment recorded; the first generation is deployed and immutable, its source absent. trades-evm
at `e5ff405` serves its API and stream but cannot quote; its swap core is wave 1 of the program
(`flow` step 6). router-evm's first version, `7bd82f3`, is the base of the typed router that is its
version of record, not yet built or deployed (`flow` step 1).

Next, in order; steps 1 and 2 gate any new router deployment, and step 5 builds on step 1. Component
detail is in [trades-solana/HIGH-LEVEL-SPEC.md](trades-solana/HIGH-LEVEL-SPEC.md) and
[trades-evm/HIGH-LEVEL-SPEC.md](trades-evm/HIGH-LEVEL-SPEC.md).

| Step | What | Checkpoint |
|-|-|-|
| 1 | router-evm: the typed router, rehearsed on each chain | the drain suite moves nothing a victim approved through any function or retired selector, the router's balances are unchanged by every test swap, and each chain's rehearsal passes (`open-source/router-evm/swap-routing.R34`, `R48`, `R61`, `R64`) |
| 2 | router-solana second generation: gated init, pre-funding proof, 128-bit fee maths, deployment recorded | on a test deployment a stranger's `initialize_config` is refused and a pre-funded config still initialises; the id and admin are in the spec (`open-source/router-solana/swap-routing.R4`, `R5`, `R18`) |
| 3 | trades-solana: refuse what the router cannot honour, floor net of the fee, gate the suites that sign | trades-solana step 1 and 2 checkpoints, and a quote's `minimum_out` leaves the recipient its floor after the fee (`open-source/trades-solana/quote-and-swap-api.R9`) |
| 4 | trades-solana: pool state and health that tell the truth | trades-solana steps 3 and 4 |
| 5 | trades-evm: the swap core, five chains verified, goldens, then the server on it | trades-evm steps 1 to 8; its builder and goldens wait on step 1 |

## Open questions

1. H5: trades-solana does not yet add the router fee to the floor it hands router-solana
   (`open-source/trades-solana/quote-and-swap-api` OQ 13).
2. H4: trades-solana neither checks its referral wallet against the whitelist nor reports the split
   (`open-source/trades-solana/quote-and-swap-api` OQ 6, 7).
3. H7: router-evm's first version lets anyone spend allowances granted to it, and the typed router
   that closes it is not built (`open-source/router-evm/swap-routing` OQ 1); router-solana never
   reads intermediate accounts, so a short hop can draw on an old balance
   (`open-source/trades-solana/quote-and-swap-api` OQ 4).
4. Data ownership: anyone can write a new router-solana config first or brick it by pre-funding
   (`open-source/router-solana/swap-routing` OQ 1, 2). Who holds router-solana's second-generation
   id and upgrade authority is unrecorded (`open-source/router-solana/swap-routing` OQ 7, 8).
5. H10: trades-evm reads no decimals past its seed list and seeds BSC stables wrong
   (`open-source/trades-evm/swap-stream` OQ 1); its native price has no fallback that
   trades-solana's has (OQ 6).
6. H11: both servers report `ok` whatever their state
   (`open-source/trades-solana/quote-and-swap-api` OQ 11,
   `open-source/trades-evm/quote-and-swap-api` OQ 1, `open-source/trades-evm/swap-stream` OQ 4), and
   trades-evm takes a bad streaming mode silently (stream OQ 3).
7. H12: both servers apply a file value only where the flag still equals its default, and some keys
   are dead (`open-source/trades-solana/quote-and-swap-api` OQ 10,
   `open-source/trades-solana/pool-state` OQ 5, `open-source/trades-evm/quote-and-swap-api` OQ 2).
8. H6: trades-evm's pool registry is never filled, so every quote is a 404, until its swap core is
   built (`open-source/trades-evm/quote-and-swap-api` OQ 1).

## Decisions

- **2026-11-02** — Owner: the floor bounds what the recipient receives after the router fee on both
  chains; router-evm checks it after its fee and trades-solana hands the gross-checking
  router-solana the floor with the fee added. → H5
- **2026-11-02** — Every EVM swap trades-evm builds goes through FlowRouterEvm, as on Solana, so the
  direct path is deleted and every swap pays the protocol fee. → H3
- **2026-11-02** — router-evm becomes a typed-route router at one address per version, with a net
  floor after its fee and a two-step admin handover; router-solana keeps its gross floor. → H4, H5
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
