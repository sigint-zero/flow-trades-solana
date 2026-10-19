# Open-source — Trades Solana — Pool state — Architecture

The two mutually exclusive ingest lanes, the discovery path that turns a seen swap into a
registered pool, the in-memory stores the quoter reads, and their SQLite and file persistence with
the pruning pass. Behaviour is bound by SPEC.md; this file only draws it.

## The picture

```text
 ┌───────────────────────────────┐   either / or   ┌───────────────────────────────┐
 │ Yellowstone Geyser (gRPC)     │       (1)       │ RPC blockSubscribe (ws)       │
 │ venue-owned accounts, tracked │                 │ every full block, confirmed   │
 │ accounts, venue blocks        │                 │                               │
 └──────┬──────────────┬─────────┘                 └──────┬───────────────┬────────┘
        │ (2) account  │ (3) blocks                       │ (3) blocks    │ (4) post token
        │ updates      │                                  │               │ balances, touched
        ▼              ▼                                  ▼               ▼ pools ≤ 300
 ┌──────────────────────────────────────────────────────────────────────────────────┐
 │ discovery (5): swap instruction → unknown pool → placeholder → RPC fetch (≤ 50)  │
 │                or Geyser account update → real mints, or drop and suppress 600 s │
 └──────┬───────────────────────────────────────────────────────────────────┬───────┘
        ▼                                                                   │ every block
 ┌──────────────────────────────────────────────┐                           ▼ (9)
 │ in memory (6)                                │                  open-source/trades-solana/
 │ registry by mint pair · pool state (no TTL)  │                  swap-stream
 │ vault mirror · ticks · bins · mint facts     │◄── observed fees ──┘
 │ dormant after 10 failures · slot · clock     │
 └──────┬──────────────────────┬────────────────┘
        │ (7) quotes, swaps    │ (8) persist, bootstrap, prune
        ▼                      ▼
 open-source/trades-solana/   ┌──────────────────────────────┐
 quote-and-swap-api           │ SQLite pools.db · warm file  │
  (stale pool re-read,        │ · JSON snapshot · prune pass │
   background, 10 s) (7)      └──────────────────────────────┘
```

## The flows

1. One lane runs, chosen by whether a Geyser endpoint is configured, at confirmed commitment, and
   reconnects after a drop without replay (R1, R2, R5).
2. On the Geyser lane, account updates replace pool state and vault balances, and discover pools
   from venue-owned accounts (R3, R8, R13, R18).
3. Blocks from either lane advance slot and clock and carry the swaps discovery reads (R3, R4, R6).
4. On the RPC lane, each block mirrors vault balances and schedules re-reads of touched pools
   with their tick and bin arrays (R4, R15, R18).
5. Discovery registers a candidate, fetches it, and keeps it with real mints or drops it
   (R8–R11).
6. Memory holds everything quotes need, with no expiry, dormancy for failing pools and the fee
   priority (R12, R16, R17).
7. The quoter and swap builder read it; without Geyser a quiet pool is re-read in the background
   (R14).
8. The registry persists to SQLite and files, bootstraps from them, and prunes pools that stop
   trading (R19, R20).
9. Every block goes to the swap parser, which returns observed fees (R17).
