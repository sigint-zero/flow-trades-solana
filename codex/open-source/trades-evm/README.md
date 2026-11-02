# Open-source — Trades EVM

The self-hosted EVM swap binary and the swap core library it is built on. One process serves every
chain its chain table carries against the integrator's own RPC: it quotes exact-input swaps from
in-memory pool state, turns a quote into an unsigned EIP-1559 transaction through router-evm, and
streams the swaps in every block it follows. The core is released by tag, so any program can build
the same swaps without the server.

## The picture

```text
 ┌─────────────────────────────────────────────────────────────────────────────────────┐
 │ integrators' apps and bots, no auth; wallets sign                                   ├──────────┐
 └───┬────────────▲────────────────────────────────────────────────────────▲───────────┘          │
     │(2)         │(3)                                                     │(7)                   │
     │            │                                                        │                      │
 ┌───▼────────────┴──────┐      ┌───────────────────────┐      ┌───────────┴───────────┐      (4) │
 │ quote-and-swap-api    ├─────►│ swap-core: chain rows,│◄─────┤ swap-stream           │   signed │
 │ quotes, unsigned txs, │  (9) │ decoders, pool state, │  (8) │ swaps, USD, frames,   │          │
 │ approvals, deadline   │      │ quoter, router builder│      │ venue labels          │          │
 └───────────▲───────────┘      └───────────────────────┘      └─────▲────────────▲────┘          ▼
             │ (1) startup state,                                    │ (5)        │ (6)    ┌────────────┐
             │ router config, fees                                   │            │        │ router-evm │
             │                                                       │            │        └──────┬─────┘
             │                                                       │            │               │ (4)
 ┌───────────┴───────────────────────────────────────────────────────┴───┐   ┌────┴────┐          ▼
 │ integrator's RPC per chain: HTTP, a tracing node in trace             │   │ Binance │   ┌────────────┐
 │ modes, and websocket                                                  │   └─────────┘   │ DEX pools  │
 └───────────────────────────────────────────────────────────────────────┘                 └────────────┘
```

## The flows

1. Pool state at startup, router config and fee history come from the integrator's RPC into
   memory, off the request path (`open-source/trades-evm/quote-and-swap-api`).
2. Integrators send `/v1/{chain}/quote`, `quote-ws` and `swap` requests, unauthenticated
   (`open-source/trades-evm/quote-and-swap-api`).
3. The API answers with quotes and unsigned EIP-1559 transactions, with any approvals to submit
   first (`open-source/trades-evm/quote-and-swap-api`).
4. The user's wallet signs and submits to router-evm, which charges the fee and calls the pools
   (`open-source/trades-evm/quote-and-swap-api`).
5. The stream follows each enabled chain's new heads and block traces, or its swap logs, on the
   integrator's RPC (`open-source/trades-evm/swap-stream`).
6. The native token's USD price comes from Binance, else DexScreener
   (`open-source/trades-evm/swap-stream`).
7. Subscribers receive subscribed, swap, lagged and ping frames on `/v1/{chain}/swap-stream`
   (`open-source/trades-evm/swap-stream`).
8. The stream decodes pool events and labels venues with the swap core, and its events keep the
   core's pool state current (`open-source/trades-evm/swap-stream`).
9. The API quotes from the core's pool state and builds every swap with the core's one builder
   (`open-source/trades-evm/swap-core`).

## Navigation

| Folder | Covers | Read it when |
|-|-|-|
| [HIGH-LEVEL-SPEC.md](HIGH-LEVEL-SPEC.md) | What binds the three specs: data ownership, 9 principles, build order | Before writing or changing a trades-evm spec |
| [swap-core](swap-core/) | The library: chain tables with provenance, taxonomy, decoders, pool state, exact quotes, the router builder, budgets; 35 rules | You add a chain or venue, change a quote or the bytes of a build, or link the core |
| [quote-and-swap-api](quote-and-swap-api/) | Chains and configuration, quoting, building swaps through router-evm, errors and operations, the core's release; 33 rules | You call or change `/quote`, `/swap` or `/quote-ws`, or configure chains and routers |
| [swap-stream](swap-stream/) | Following the chain, what counts as a swap, venue labels, subscribers; 16 rules | You consume or change the live swap feed |
