# Open-source — Trades Solana — Quote and swap API — Architecture

How a quote and a swap move through the server: the API front, the quoter reading in-memory pool
state, the swap builder turning a returned quote into venue instructions, the router wrap that adds
the fee accounts, and the transaction encoder. Behaviour is bound by SPEC.md; this file only draws
it.

## The picture

```text
 ┌──────────────────────────────────────────┐
 │ integrator client (no auth, any origin)  │◄───────────────────────────────────────────────┐
 └───┬─────────────────┬─────────────────┬──┘                                                │
     │                 │                 │                                        (7) unsigned
     │ (1) GET /quote  │ (3) POST /swap  │ (8) WS /quote-ws                       tx, signed │
     ▼                 ▼                 ▼                                        and sent by│
 ┌──────────────────────────────────────────────────────────────────────────────┐ the client │
 │ API (9): body ≤ 64 KB, JSON errors, /health /metrics /program-id-to-label    │            │
 └───┬───────────────────┬──────────────────────────────────────────────────────┘            │
     │                   │                                                                   │
     ▼                   ▼                                                                   │
 ┌────────────────┐   ┌────────────────────────────┐    ┌──────────────────────────────┐     │
 │ quoter (2)     │   │ swap builder (4)           │    │ router wrap (5)              │     │
 │ direct, 2- and │   │ client quote as sent,      ├───►│ fee ATAs (user pays create), │     │
 │ 3-hop greedy   │   │ ≤ 3 hops, hop floors,      │    │ referral PDA, layout by id,  │     │
 │ memory first   │   │ pools > 3 s old re-read    │    │ refuses unchargeable output  │     │
 └───┬────────────┘   └───────┬────────────────────┘    └─────────────────────────────┬┘     │
     ▼                        ▼                             ▲ (5) config at startup   ▼      │
 ┌──────────────────────────────────────┐ ┌─────────────────┴─────┐   ┌───────────────────┐  │
 │ pool state, mint facts, slot         │ │ operator RPC          │   │ encoder (6)       │  │
 │ open-source/trades-solana/pool-state │ │ router config,        ├──►│ v0 / v1, compute, ├──┘
 └──────────────────────────────────────┘ │ blockhash, simulation │   │ priority fee, tip │
                                          └───────────────────────┘   └─────────┬─────────┘
                                                                                ┊
                                                           executed on chain by ┊
                                                                                ▼
                                                        open-source/router-solana/swap-routing
```

## The flows

1. A quote request is validated and priced as exact-input over direct and, when asked, bridged
   routes (R1–R3, R5, R7, R11, R13).
2. The quoter prices from memory and reports amount, floor, fee and slot (R8–R10, R12, R14–R16).
3. A swap request carries the quote back; it must be consistent and at most three hops (R17,
   R19, R20).
4. The builder reloads stale pools and builds each hop with its spend and floor (R21, R30,
   R31).
5. The router wrap adds fee and referral accounts from the startup config and refuses outputs the
   router cannot charge (R22–R29).
6. The encoder picks v0 or v1, sizes compute, prices priority and appends any tip; it takes the
   cached blockhash (open-source/trades-solana/pool-state), else the operator's RPC, which also runs
   any simulation (R32–R35).
7. The unsigned transaction goes back to the client, which signs, submits and pays for it
   (R4, R18).
8. The quote stream re-runs the quoter on an interval for one subscription at a time (R36, R37).
9. Operators read health, metrics and the label map (R38–R40).
