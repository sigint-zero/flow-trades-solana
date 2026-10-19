# Open-source — Trades Solana — Pool state

**Repo:** `sigint-zero/flow-trades-solana`
**Owner:** aron
**Updated:** 2026-10-03 · verified against `flow-trades-solana@de3e09c`

## What it is

How the self-hosted Solana swap server knows the market: it ingests confirmed blocks and account
updates from Yellowstone Geyser or from RPC block subscriptions, discovers DEX pools from the swaps
it sees, and keeps their state, vault balances, ticks and bins in memory, persisted to SQLite. It
serves the quoter and swap builder (open-source/trades-solana/quote-and-swap-api) and feeds the
swap stream (open-source/trades-solana/swap-stream).

## Business rules

### Ingestion lanes

R1. Exactly one ingest lane runs: Yellowstone Geyser when `GEYSER_ENDPOINT` is set (with
`GEYSER_TOKEN` if the node needs one), otherwise RPC `blockSubscribe` over the RPC URL's websocket,
which needs a node with block subscriptions enabled. There is no failover between lanes, and
`BLOCK_SCAN_ENABLED=false` without Geyser turns ingestion off.

R2. Both lanes read at confirmed commitment.

R3. The Geyser lane subscribes to every account owned by the 21 venue programs, to the vaults,
companion accounts and pool candidates it tracks (re-sent every 2 s as the set grows), and to
blocks whose transactions include any of the programs.

R4. The RPC lane takes every full block with transactions up to version 1. For each block it
mirrors vault balances from post-transaction token balances, re-reads in the background the
known state-priced pools the block touched (at most 300 per block, one re-read in flight per
pool), then runs discovery.

R5. A dropped lane reconnects after 5 s; blocks in the gap are not replayed.

R6. The cluster clock is the newest block time advanced by the wall time since that block arrived,
and the current slot is the highest slot seen on the ingest lane or, without Geyser, on the
blockhash refresh; time- and slot-based venue fees run on them. Before any slot is seen,
slot-activated fees assume the activation point.

R7. The blockhash cache is refreshed every 400 ms from Geyser on the Geyser lane, else from RPC.

### Discovery

R8. A pool is discovered when a block carries a recognised swap instruction (top-level or inner,
matched on program id and discriminator) naming a pool not in the registry; the Geyser lane also
discovers pools from account updates of venue-owned accounts it can parse.

R9. A block-discovered candidate is registered at once with placeholder mints so it is not
discovered twice. The RPC lane then fetches it, at most 50 fetches in flight, and a failed fetch
drops it and suppresses it for 600 s, remembering at most 50,000 failures; the Geyser lane
subscribes to it and waits for its account update.

R10. Every discovered pool ends with its real mints in the registry and in SQLite, or is dropped;
a pool with placeholder mints is never left behind.

R11. Each mint's token program, Token-2022 transfer fee (the schedule with the higher rate) and
whether a transfer-hook program is set are read when a pool holding it is discovered or loaded
at startup, and kept for the life of the process.

### State and freshness

R12. Pool state, vault balances, tick arrays and bin arrays live in memory with no time-based
expiry.

R13. On the Geyser lane every account update replaces the pool's state and every vault update its
balance; post-transaction token balances in blocks also update vaults of known pools.

R14. Without Geyser, a quoted pool whose state is older than 10 s is re-read in the background
while the quote answers from memory.

R15. The tick or bin arrays a quote walks are never older than the pool state it walks them with.

R16. A pool whose cold read fails 10 times in a row is dormant: quotes skip it, it is retried
hourly, and a successful read restores it.

R17. A constant-product pool's fee is the exact on-chain fee config where the venue has one, else
the fee implied by its own swaps seen in the last 600 s (parts per million, rounded up), else the
compiled table default.

R18. A pool re-parsed from its raw account keeps the facts that live in other accounts (fee
configs, launch-curve fees, pump.fun AMM fee accounts).

### Persistence and pruning

R19. The registry persists to SQLite (`POOL_DB_PATH`, default `./pools.db`). Bootstrap takes the
first non-empty source of SQLite, warm state file, JSON snapshot and `POOLS_FILE`, and writes a
non-SQLite source back to SQLite; only the warm file carries pool state. The warm file is saved
every 30 s and the snapshot every 300 s (`WARM_SAVE_INTERVAL_SECS`, `SNAPSHOT_INTERVAL_SECS`).

R20. Every `PRUNE_INTERVAL_SECS` (default 3,600) the server removes from SQLite, registry and
cache the pools not seen trading for `PRUNE_MAX_AGE_DAYS` (default 7); a pruned pool that trades
again returns through discovery.

### Venues

R21. The server tracks these 21 pool types, under the labels the API and stream use. A pool type
not quoted is still discovered and streamed.

| Label | Quoted | Not quoted when |
|-|-|-|
| Raydium V4 | yes | pool status or open time forbids swaps |
| Raydium CPMM | yes | |
| Raydium CLMM | yes | |
| Raydium LP | yes | |
| PumpFun | yes | curve completed, quoted in a token other than SOL, or a cashback coin; a buy that would complete the curve |
| PumpFun AMM | yes | |
| Meteora | yes | stable curve |
| Meteora DLMM | yes | |
| Meteora DAMM | yes | pool status non-zero, or before activation |
| Meteora DBC | yes | a buy inside a rate-limiter window |
| Orca | yes | |
| PancakeSwap | yes | |
| Byreal | yes | the oracle imbalance term applies to the swap |
| DefiTuna Fusion | yes | |
| Saros | yes | |
| Dooar | yes | curve type other than 0 |
| FluxBeam | yes | |
| Pumpup | yes | |
| Pumpup Bonding | yes | |
| FlashTrade | no | stale; executor exists |
| DefiTuna Pools | no | stale; executor exists |

The OnChain Labs DEX V2 program is watched for discovery and streaming only; it has no pool type.

## Boundaries

| Direction | What | Other end |
|-|-|-|
| in | Account updates, blocks, latest blockhash | Yellowstone Geyser node (operator's) |
| in | Full blocks by subscription; pool, vault, tick, bin, mint and blockhash reads | the operator's RPC |
| out | Pool registry by mint pair, state, vault balances, ticks, bins, mint facts, slot, clock, blockhash | open-source/trades-solana/quote-and-swap-api |
| out | Each ingested block, for swap parsing | open-source/trades-solana/swap-stream |
| in | Observed per-pool fees | open-source/trades-solana/swap-stream |
| out | Pool rows; warm state file; JSON snapshot | local disk |

## Edge cases

| Condition | Behaviour |
|-|-|
| Geyser endpoint set but unreachable | Reconnect every 5 s; no fallback to RPC blocks; quotes run on stale memory (R1, R5) |
| RPC node without block subscriptions | No discovery and no swap stream; reconnect loop (R1, R5) |
| Restart with a populated SQLite | Registry restored, warm file ignored, state empty: each pool's first quote reads RPC (R19, open question 9) |
| A block touches more than 300 state-priced pools | The rest wait for their next touch or the 10 s re-read (R4, R14) |
| Pool keeps failing cold reads | Dormant after 10, retried hourly (R16) |
| Pool traded daily for a week | Must survive pruning; today it is pruned 7 days after discovery (R20) |
| Candidate is not a pool (RPC lane) | Dropped and suppressed for 600 s (R9) |
| No slot seen yet | Slot-activated fees use the activation point (R6) |
| Swap stream disabled | No fee is observed; constant-product pools without a fee config use the table default (R17) |
| Mint sets a transfer hook after first lookup | Not seen until restart (R11) |

## Open questions

1. `PoolDb::touch_pool` is never called outside tests (`src/storage/sqlite.rs:132`), so
   `last_seen` stays at insertion and every pool, majors included, is pruned 7 days after discovery
   (`src/main.rs:77-109`) and returns only through rediscovery. Wiring it into the ingest paths
   makes R20 true; README says "unseen for 7 days" (`README.md:361`).
2. On the Geyser lane a pool first seen in a block is registered and stored with placeholder mints
   (`src/stream/geyser.rs:420-431`); its later account update skips known pools (`:573`) and the
   SQLite insert ignores existing rows (`src/storage/sqlite.rs:91`), so the pool is unquotable,
   across restarts, until pruned. Updating the entry on the account update makes R10 true.
3. On the Geyser lane CLMM tick arrays are loaded once and never re-read: their freshness check is
   the cache TTL (`src/quote/router.rs:597`), which is unbounded (`src/main.rs:64`), and nothing on
   that lane reloads them. Quotes walk stale liquidity as positions change; reloading with the
   state makes R15 true.
4. Geyser-lane discovery never reads mint facts (only `src/stream/block_scanner.rs:668` does), and
   a hot quote treats an unknown mint as fee-free (`src/pool/mints.rs:7-8`), so a new Token-2022
   transfer-fee pair is over-quoted until a cold quote or `/swap` reads it. Reading at discovery
   makes R11 true.
5. Dead keys: `DISCOVERY_MODE` (`none` does nothing), `BLOCK_SCAN_INTERVAL_MS`
   (`src/stream/block_scanner.rs:513`), `POOL_CACHE_TTL_MS` (`src/main.rs:64`); TOML warm and
   snapshot keys are parsed but never applied (`src/config_file.rs:52-62`). Remove or implement.
6. Should the lanes fail over (Geyser to RPC) and replay the reconnect gap? Today a gap silently
   leaves touched pools stale until their next update (R5).
7. README calls Pumpup and Pumpup Bonding stale and unquoted, but both are quoted
   (`src/quote/router.rs:59-60`). Drop them from quoting, or correct the README?
8. Drift: the landing page claims "500 pools/minute" (`index.html:343`) against `config.toml`'s
   "~24 new pools/minute"; the docs site's venue table predates exact quoting (`docs.html:338-340`);
   Geyser comments still count 19 programs (`src/stream/geyser.rs:1-4`).
9. Bootstrap reads the warm file only when SQLite is empty (`src/main.rs:530-541`), so once SQLite
   holds rows the state saved every 30 s is never read and every restart quotes cold, against the
   vault pre-warm's stated aim (`src/main.rs:114-116`). Should a populated SQLite still take state
   from the warm file?

## Decisions

- **2026-09-23** — Time-based fees run on the cluster clock from the block stream, because wall
  time runs 1–2 s ahead and picks the wrong fee period. → R6
- **2026-09-23** — A pool re-parsed from its raw account keeps facts that live in other accounts,
  after the Geyser path lost config fees on re-parse. → R18
- **2026-09-23** — Raydium V4 is parsed from the pool account alone, after wrong offsets left every
  V4 pool a placeholder that never reached the registry. → R10, R21
- **2026-09-23** — CLMM tick arrays are found through the pool's bitmap, so sparse pools price.
- **2026-09-18** — Without Geyser, freshness is block-driven: vault balances from each block and
  batched re-reads of touched pools, with background revalidation and a negative cache. → R4, R14, R16
- **2026-09-18** — Fees observed from streamed swaps are the fallback where no config states the
  fee. → R17

## Research
