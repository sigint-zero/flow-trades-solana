# Open-source — Trades Solana

The self-hosted Solana swap server: one binary an integrator runs against their own Geyser or RPC.
It ingests confirmed blocks, keeps the state of the DEX pools it discovers in memory, quotes
exact-input swaps, builds unsigned transactions wrapped in router-solana for the user to sign, and
streams every confirmed swap on the venues it tracks.

## The picture

```text
 ┌───────────┐   ┌────────────────────────────────────────────┐  (6)    ┌───────────────────┐
 │ docs-site │   │ integrators' apps and bots, no auth        ├────────►│ router-solana     │
 │ describes │   └──┬─────────▲───────────────────────────▲───┘ signed  │ on chain          │
 └─────┬─────┘      │         │                           │             └───────────────────┘
       │            │(4)      │(5)                        │(8)
       │(10)        │         │                           │
       │            │         │                           │
       │         ┌──▼─────────┴─────────────────┐     ┌───┴──────────────────┐(9)┌─────────────┐
       └────────►│ quote-and-swap-api           │     │ swap-stream          │◄──┤ Binance or  │
    ┌───────────►│ quotes, unsigned swaps       │     │ swaps, USD, frames   │   │ DexScreener │
    │            └──────────────▲───────────────┘     └─────▲─────────┬──────┘   └─────────────┘
    │                           │(3)                        │(2)      │ (2) fees
    │                           │                           │ blocks  │
    │            ┌──────────────┴───────────────────────────┴─────────▼──────┐
    │ (7)        │ pool-state                                                │
    │ router     │ ingest lane, discovery, pools in memory, SQLite           │
    │ config     └────────────▲──────────────────────────────────────────────┘
    │                         │(1)
    │                         │
    │            ┌────────────┴─────────┐
    └────────────┤ integrator's Geyser  │
                 │ or RPC, confirmed    │
                 └──────────────────────┘
```

## The flows

1. Pool state ingests confirmed blocks and account updates from the integrator's Geyser, or blocks
   from an RPC block subscription, and discovers pools from the swaps it sees
   (`open-source/trades-solana/pool-state`).
2. Each ingested block goes to the swap parser, which hands each constant-product pool's observed
   fee back to pool state (`open-source/trades-solana/swap-stream`).
3. The quoter and swap builder read pools, vault balances, ticks, bins, mint facts, slot and
   blockhash from memory (`open-source/trades-solana/pool-state`).
4. Integrators send `/quote`, `/quote-ws` and `/swap` requests, unauthenticated
   (`open-source/trades-solana/quote-and-swap-api`).
5. The API answers with exact-input quotes and unsigned transactions, each one router-solana swap
   instruction around the DEX instructions (`open-source/trades-solana/quote-and-swap-api`).
6. The user's wallet signs and submits the transaction, and router-solana runs the hops and charges
   the fee (`open-source/router-solana/swap-routing`).
7. The router's fee rate and treasury are read from its on-chain config once at startup, through the
   integrator's RPC (`open-source/trades-solana/quote-and-swap-api`).
8. Stream clients receive subscribed, swap, lagged and ping frames on `/swap-stream`
   (`open-source/trades-solana/swap-stream`).
9. The SOL/USD price that values swaps comes from Binance, else DexScreener, off the parsing path
   (`open-source/trades-solana/swap-stream`).
10. The docs site describes the server's interfaces and defines none of its behaviour
    (`open-source/trades-solana/quote-and-swap-api`).

## Navigation

| Folder | Covers | Read it when |
|-|-|-|
| [HIGH-LEVEL-SPEC.md](HIGH-LEVEL-SPEC.md) | What binds the three specs: data ownership, 9 principles, build order | Before writing or changing a trades-solana spec |
| [pool-state](pool-state/) | Ingest lanes, pool discovery, in-memory state and freshness, SQLite persistence and pruning, the 21 venues; 21 rules | You touch ingestion, discovery, pool freshness, persistence or venue support |
| [quote-and-swap-api](quote-and-swap-api/) | The HTTP and WebSocket surface: quoting, building swaps, the router wrap and fees, transactions, the quote stream, operations, the swap core library; 48 rules | You call or change `/quote`, `/swap`, `/quote-ws`, `/health` or the router wrap |
| [swap-stream](swap-stream/) | `WS /swap-stream`: swap parsing, the message, SOL/USD valuation, delivery; 18 rules | You consume or change the live swap feed |
