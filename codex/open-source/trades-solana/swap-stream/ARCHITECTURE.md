# Open-source — Trades Solana — Swap stream — Architecture

The path from an ingested block to a client's socket: the parser that finds swaps and their legs,
the USD enrichment from the SOL/USD price this spec refreshes off the parsing path, the lossy
broadcast buffer, and the per-connection filter. Behaviour is bound by SPEC.md; this file only
draws it.

## The picture

```text
 ┌──────────────────────────────────────┐        ┌──────────────────────────────┐
 │ open-source/trades-solana/pool-state │        │ SOL/USD price, refreshed     │
 │ ingested confirmed blocks            │        │ from Binance / DexScreener   │
 └──────────────────┬───────────────────┘        └──────────────┬───────────────┘
                    │ (1) every block                           │ (3)
                    ▼                                           ▼
 ┌──────────────────────────────────────────────────────────────────────────────┐
 │ parser                                                                       │
 │ (2) successful tx → recognised swap ix → vault legs, else fee-payer legs     │
 │ (3) native price, USD value · (4) implied fee ──► pool-state                 │
 └──────────────────┬───────────────────────────────────────────────────────────┘
                    │ (5) never waits
                    ▼
 ┌──────────────────────────────────────────────────────────────────────────────┐
 │ broadcast buffer, SWAP_STREAM_BUFFER_SIZE (default 8,192), oldest lost first │
 └───────┬──────────────────────────────┬───────────────────────────────────────┘
         │ (6)                          │ (6)
         ▼                              ▼
 ┌──────────────────────────┐   ┌──────────────────────────┐
 │ connection: filter fixed │   │ connection: no filter    │   (7) subscribed, swap,
 │ after first frame / 5 s  │   │                          │       lagged, ping 30 s
 └───────┬──────────────────┘   └───────┬──────────────────┘
         ▼                              ▼
     stream client                  stream client
```

## The flows

1. Each block the ingest lane delivers reaches the parser, in arrival order (R2, R16).
2. The parser yields at most one swap per signature and pool, with vault legs or the fee-payer
   fallback (R2–R5).
3. Each swap gets its native price and, where a reference exists, its USD value from the
   periodically refreshed SOL/USD price (R10–R13).
4. Constant-product swaps record the pool's implied fee for the quoter (R6).
5. Swaps enter the broadcast buffer without waiting for any subscriber (R17).
6. Each connection reads the buffer through its own filter, and a lagging one is told how many it
   lost (R14, R15, R17).
7. Frames on the socket are the subscription acknowledgement, swaps, lag notices and pings
   (R1, R7–R9, R15, R18).
