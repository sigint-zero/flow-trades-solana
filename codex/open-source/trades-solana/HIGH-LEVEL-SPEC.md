# Open-source — Trades Solana — High-Level Spec

**Repo:** `sigint-zero/flow-trades-solana`
**Owner:** aron
**Updated:** 2026-10-03 · verified against `flow-trades-solana@de3e09c`

## Role and boundary

trades-solana is the self-hosted Solana swap server: one binary that follows the chain on the
operator's Geyser or RPC, keeps the pools it discovers in memory, quotes exact-input swaps, builds
unsigned transactions wrapped in router-solana and streams every confirmed swap on its venues. It
owns its pool registry, SQLite file, warm state and snapshot files, and the SOL/USD price it values
swaps with. It never signs, submits, sets the router's fee or authenticates a caller
(`open-source.H1`, `open-source.H3`, `open-source.H13`). Every open-source principle binds it. The
picture is in [README.md](README.md).

## Parts

| Spec | Owns | Rules |
|-|-|-|
| [pool-state](pool-state/SPEC.md) | The ingest lane, discovery, pools, vaults, ticks, bins and mint facts in memory, slot and cluster clock, SQLite and pruning, the 21 venues | 21 |
| [quote-and-swap-api](quote-and-swap-api/SPEC.md) | The HTTP and WebSocket surface: quoting, building swaps, the router wrap and fees, transactions, the quote stream, health and configuration, the swap core library | 48 |
| [swap-stream](swap-stream/SPEC.md) | `WS /swap-stream`: swap parsing, the frame, SOL/USD valuation, delivery, observed pool fees | 18 |

## Data ownership

| Store | Data | Single writer | Readers |
|-|-|-|-|
| Process memory | Pool registry, pool state, vault balances, tick and bin arrays | pool-state (`R12`, `R13`, `R14`); quote-and-swap-api also writes today (question 1) | quote-and-swap-api |
| Process memory | Mint facts: token program, transfer fee, transfer hook | pool-state (`R11`) | quote-and-swap-api |
| Process memory | Current slot, cluster clock, blockhash cache | pool-state (`R6`, `R7`) | quote-and-swap-api |
| Process memory | Observed per-pool fees | swap-stream (`open-source/trades-solana/swap-stream.R6`) | pool-state (`R17`) |
| Process memory | SOL/USD price | swap-stream (`open-source/trades-solana/swap-stream.R12`) | swap-stream |
| Process memory | Router fee rate, treasury, layout | quote-and-swap-api, once at startup (`open-source/trades-solana/quote-and-swap-api.R24`) | quote-and-swap-api, `/health` |
| SQLite (`POOL_DB_PATH`) | Pool rows and `last_seen` | pool-state (`R19`, `R20`) | pool-state at bootstrap |
| Warm state file, JSON snapshot | Pool state; the registry | pool-state (`R19`) | pool-state at bootstrap |
| Router config on chain | Fee rate, split, treasury | router-solana's deploying authority (`open-source/router-solana/swap-routing.R2`) | quote-and-swap-api |

Bare rule numbers in this table are pool-state's.

## Principles

H1. One ingest lane, at confirmed commitment, is the server's only view of the chain: pool state and
the swap stream read the same blocks, and quotes read what pool state built from them
(`open-source/trades-solana/pool-state.R1`, `R2`, `open-source/trades-solana/swap-stream.R2`,
`open-source/trades-solana/quote-and-swap-api.R14`).

H2. Chain time and slot come from the ingest lane, never the wall clock: fee periods, a quote's
`slot` and a swap's `slot` all use the slot and block time the lane delivered
(`open-source/trades-solana/pool-state.R6`, `open-source/trades-solana/quote-and-swap-api.R15`,
`open-source/trades-solana/swap-stream.R8`).

H3. The server has one venue vocabulary: the labels in pool state's venue table are those quotes
report, filters match, the stream emits and `/program-id-to-label` returns
(`open-source/trades-solana/pool-state.R21`, `open-source/trades-solana/quote-and-swap-api.R7`,
`R40`, `open-source/trades-solana/swap-stream.R7`, `R14`).

H4. A quote prices only what one transaction will execute, on the state it read: tick and bin arrays
no older than the pool state, walks within one instruction and one compute budget, and each later
hop priced on exactly what `/swap` lets it spend (`open-source/trades-solana/pool-state.R15`,
`open-source/trades-solana/quote-and-swap-api.R12`, `R16`, `R30`).

H5. A pool's fee is the best fact available: the exact on-chain config, else the fee its own recent
swaps imply, never understated, else the compiled table (`open-source/trades-solana/pool-state.R17`,
`open-source/trades-solana/swap-stream.R6`).

H6. A mint's token program, transfer fee and transfer hook are read once per mint, and quoting,
building and the router wrap all honour them (`open-source/trades-solana/pool-state.R11`,
`open-source/trades-solana/quote-and-swap-api.R8`, `R28`).

H7. Streaming never slows ingestion or quoting: the parser never waits for a subscriber, and with
the stream off quotes fall back to configured or table fees
(`open-source/trades-solana/swap-stream.R1`, `R17`, `open-source/trades-solana/pool-state.R17`).

H8. Trouble is visible: a startup that cannot serve refuses, a pool that keeps failing turns dormant
and is counted, and health and metrics reflect staleness and errors
(`open-source/trades-solana/quote-and-swap-api.R6`, `R38`, `R39`,
`open-source/trades-solana/pool-state.R16`).

H9. Every configuration key is live and resolves flag, then environment, then `config.toml`, then
the compiled default (`open-source/trades-solana/quote-and-swap-api.R41`,
`open-source/trades-solana/pool-state.R19`, `R20`).

## Build order and status

Built: all three specs at `de3e09c`. Quotes cover 19 of the 21 venues; every swap is wrapped in the
first-generation router unless `ROUTER_PROGRAM_ID` names another. Next, in order:

| Step | What | Checkpoint |
|-|-|-|
| 1 | `/swap` refuses what the router cannot honour (`open-source/trades-solana/quote-and-swap-api.R20`, `R28`) | 400 for a zero `minimum_out`, an `output_token` that is not the last hop's, and a transfer-fee output under the legacy layout |
| 2 | Gate the live suites that sign with `SIM_PRIVATE_KEY` and submit on mainnet | no test submits unless an explicit opt-in is set; the README says which suites sign |
| 3 | Pool state that stays true: `last_seen` touched, Geyser placeholders replaced, tick arrays reloaded, mint facts read at discovery (`open-source/trades-solana/pool-state.R10`, `R11`, `R15`, `R20`) | a pool trading daily survives eight days; a Geyser-discovered pool quotes after a restart; a Token-2022 transfer-fee pair quotes net on its first hot quote |
| 4 | Health and metrics that tell the truth (`open-source/trades-solana/quote-and-swap-api.R38`, `R39`) | `/health` leaves `ok` when the blockhash goes stale; stream, error and discovery counters move under load |
| 5 | Stream fixes: relayer-paid swaps, the block's own slot, a stale-price bound (`open-source/trades-solana/swap-stream.R5`, `R8`, `R13`) | a fee-only relayer swap streams; slots match `getBlock` after a skipped slot; USD fields go null once the price passes its bound |
| 6 | Default to the second-generation router once it is deployed (`open-source/router-solana/swap-routing` OQ 8) | a default build charges a Token-2022 transfer-fee output on chain |
| 7 | Split the crate into a swap-core library and the server on it, with the route builder public and golden builds (`open-source/trades-solana/quote-and-swap-api` R42–R48): built, v0.5.0 | Met: the server builds on `flow-trades-core` with every unit test green and its 33 golden `/swap` builds byte-identical before and after |

## Open questions

1. Data ownership: the quoter and `/swap` write the pool cache themselves, on a cold quote and on
   the pre-build re-read (`src/quote/router.rs:964`, `src/api/swap.rs:556`, `:588`), so pool state
   has two writers (`open-source/trades-solana/quote-and-swap-api.R21`). Should every read go
   through pool state, or does the cache take writes from both?
2. H1: lanes neither fail over nor replay a reconnect gap, so touched pools stay stale and the
   stream skips those swaps (`open-source/trades-solana/pool-state` OQ 6, `swap-stream` OQ 6).
3. H2: the RPC lane stamps swaps with the parent slot plus one
   (`open-source/trades-solana/swap-stream` OQ 2).
4. H3: "Pumpup Bonding" is quoted and streamed but missing from `/program-id-to-label`, and OnChain
   Labs is named two ways (`open-source/trades-solana/quote-and-swap-api` OQ 12, `swap-stream` OQ 5,
   `pool-state` OQ 7).
5. H4: Geyser-lane tick arrays are never reloaded (`open-source/trades-solana/pool-state` OQ 3), and
   `/swap` builds stale quotes without re-pricing (`open-source/trades-solana/quote-and-swap-api` OQ
   2).
6. H5: the latest observation replaces the last however noisy, routed swaps understate, and
   relayer-paid swaps are never observed (`open-source/trades-solana/swap-stream` OQ 1, 8).
7. H6: Geyser discovery reads no mint facts, so a new transfer-fee pair is over-quoted
   (`open-source/trades-solana/pool-state` OQ 4); the legacy layout's gap is
   `open-source/trades-solana/quote-and-swap-api` OQ 3.
8. H8: `/health` is always `ok` and three counter families never move
   (`open-source/trades-solana/quote-and-swap-api` OQ 11).
9. H9: file values apply only where the flag still equals its default, and several keys are dead
   (`open-source/trades-solana/quote-and-swap-api` OQ 10, `open-source/trades-solana/pool-state` OQ
   5).

## Decisions

- **2026-10-19** — Owner direction: the quoter, route search, executors and router wrap become a
  library the server is built on and the managed Solana daemon links, so both build the same swaps.
- **2026-09-23** — Time-based venue fees run on the cluster clock from the block stream, because
  wall time runs ahead and picks the wrong fee period. → H2
- **2026-09-23** — A CLMM quote covers only what one transaction executes. → H4
- **2026-09-18** — Fees observed from streamed swaps are the fallback where no config states the
  fee. → H5
- **2026-09-18** — Later hops are quoted on the previous hop's guaranteed output, which is what
  `/swap` spends. → H4
