# Open-source — Trades EVM — Swap core — Architecture

What the library holds and how a swap moves through it: verified chain rows give each venue its
address rule, decoded logs keep block-stamped pool state, the quoter reads that state, and the one
builder encodes the route for FlowRouterEvm from the router release's ABI. The core does no I/O on
these paths; its caller hands in logs, state reads, the head and build parameters. Behaviour is
bound by SPEC.md; this file only draws it.

## The picture

```text
                                   ┌──────────────────────┐          ┌──────────────────────┐
                                   │ verify tool          ├─────────►│ chain table          │
                                   │ calls at one block   │ (1)      │ chains, venues       │
                                   └──────────────────────┘          └──────────┬───────────┘
                                                                                │ (2) address rules
                                                                                ▼
 ┌──────────────────────┐          ┌──────────────────────┐          ┌──────────────────────┐
 │ caller's logs        ├─────────►│ decoders             ├─────────►│ pool state           │
 │ stream or ingestion  │ (3) logs │ pure, per layout     │ (4)      │ block-stamped        │
 └──────────────────────┘          └──────────────────────┘          └──────────┬───────────┘
                                                                                │ (5) snapshots
                                                                                ▼
 ┌──────────────────────┐          ┌──────────────────────┐          ┌──────────────────────┐
 │ router release       ├─────────►│ route builder        │◄─────────┤ quoter               │
 │ vendored ABI         │ (6) ABI  │ FlowRouterEvm swap   │ (7)      │ exact, 1 to 3 hops   │
 └──────────────────────┘          └──────────┬───────────┘          └──────────▲───────────┘
                                              │ (9) unsigned swap,              │ (8) quote
                                              ▼ approvals, hash                 │ request
 ┌──────────────────────────────────────────────────────────────────────────────┴───────────┐
 │ caller: the server, or a program that links a tagged release                             │
 └──────────────────────────────────────────────────────────────────────────────────────────┘
```

## The flows

1. The verify tool proves every address at one block and writes it into the chain table with its
   provenance; the table refuses an address without one (R1–R4).
2. Each venue's pool-address rule and fee model gate registration, so only a pool its factory
   derives enters the state (R5, R9).
3. The caller's log source, the swap stream or a client's ingestion, hands logs to the decoders
   (R7, R8).
4. Decoded events update block-stamped pool state, which rewinds on a reorg and is bounded in size
   (R10–R12).
5. The quoter reads each hop's snapshot once and reports its block and any stale hop (R10, R13).
6. The builder encodes FlowRouterEvm's `swap` from the ABI of the router release the core vendors
   (R25).
7. A quote is one exact route of one to three hops with its net floor, handed to the builder
   (R14–R24).
8. The caller asks the quoter for a route with the pair, amount, slippage, head and token facts
   (R13, R22, `open-source/trades-evm/quote-and-swap-api.R32`).
9. With the caller's nonce, fees, deadline, allowance and router config, the builder returns the
   unsigned swap, any approvals before it and the signing hash, and refuses what the router would
   not honour (R26–R31).
