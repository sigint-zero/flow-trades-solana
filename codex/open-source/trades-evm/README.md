# Open-source — Trades EVM

The self-hosted EVM swap binary: one process serving up to six EVM chains against the integrator's
own RPC. It quotes exact-input swaps from in-memory pool state, turns a quote into an unsigned
EIP-1559 transaction aimed at a DEX router or, on the fee path, at router-evm, and streams the swaps
in every block it follows.

## The picture

```text
 ┌──────────────────────────────────────────────────────────┐
 │ integrators' apps and bots, no auth; wallets sign        ├──────────────────────────────┐
 └──┬───────────────▲───────────────────────────▲───────────┘                              │
    │               │                           │                                   (4)    │
    │(2)            │(3)                        │(7)                                signed │
    │               │                           │                                          │
 ┌──▼───────────────┴─────────┐     ┌───────────┴───────────┐ (6) ┌─────────────┐          │
 │ quote-and-swap-api         │     │ swap-stream           │◄────┤ Binance     │          │
 │ quotes, unsigned EIP-1559  │     │ swaps, USD, frames    │     └─────────────┘          │
 └─────────────▲──────────────┘     └───────────▲───────────┘                              │
               │                                │                                          │
               │(1) pools, fee history          │(5) heads,                ┌───────────────┤
               │                                │    traces, logs          │ fee path      │
 ┌─────────────┴────────────────────────────────┴───────────┐     ┌────────▼─────────┐     │
 │ integrator's RPC per chain                               │     │ router-evm       │     │
 │ HTTP, a tracing node in trace modes, and websocket       │     └────────┬─────────┘     │
 └──────────────────────────────────────────────────────────┘              │               │
                                                                           │ (4)           │
                                                                           │       direct  │
                                                                  ┌────────▼─────────┐     │
                                                                  │ DEX contracts    │◄────┘
                                                                  └──────────────────┘
```

## The flows

1. Pool state and fee history come from the integrator's RPC into memory, off the request path
   (`open-source/trades-evm/quote-and-swap-api`).
2. Integrators send `/v1/{chain}/quote`, `quote-ws` and `swap` requests, unauthenticated
   (`open-source/trades-evm/quote-and-swap-api`).
3. The API answers with quotes and unsigned EIP-1559 transactions, with any approval to submit first
   (`open-source/trades-evm/quote-and-swap-api`).
4. The user's wallet signs and submits, to router-evm, which calls the DEX, when the caller set
   `use_fee_router`, else straight to the chain's DEX router with no fee
   (`open-source/trades-evm/quote-and-swap-api`).
5. The stream follows each enabled chain's new heads and block traces, or its swap logs, on the
   integrator's RPC (`open-source/trades-evm/swap-stream`).
6. The native token's USD price comes from Binance, else DexScreener
   (`open-source/trades-evm/swap-stream`).
7. Subscribers receive subscribed, swap, lagged and ping frames on `/v1/{chain}/swap-stream`
   (`open-source/trades-evm/swap-stream`).

## Navigation

| Folder | Covers | Read it when |
|-|-|-|
| [HIGH-LEVEL-SPEC.md](HIGH-LEVEL-SPEC.md) | What binds the two specs: data ownership, 7 principles, build order | Before writing or changing a trades-evm spec |
| [quote-and-swap-api](quote-and-swap-api/) | Chains and configuration, quoting, building swaps on the fee and direct paths, errors and operations; 29 rules | You call or change `/quote`, `/swap` or `/quote-ws`, or configure chains and routers |
| [swap-stream](swap-stream/) | Following the chain, what counts as a swap, subscribers; 15 rules | You consume or change the live swap feed |
