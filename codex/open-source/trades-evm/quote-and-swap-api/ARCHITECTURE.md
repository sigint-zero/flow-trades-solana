# Open-source — Trades EVM — Quote and swap API — Architecture

How a request moves through the EVM swap API: per-chain state built at startup, quotes answered from
in-memory pool state, and a client's quote turned into an unsigned transaction aimed either at a DEX
router or at FlowRouterEvm. The client signs and submits; the service never does. Behaviour is bound
by SPEC.md; this file only draws it.

## The picture

```text
 ┌──────────────────────────────┐            ┌──────────────────────────────┐
 │ operator: CLI, env, TOML     │            │ RPC endpoints, per chain     │
 └──────────────┬───────────────┘            └──────────────┬───────────────┘
                │ (1) chains, routers,                      │ (2) pool state,
                │     FlowRouter address                    │     fee history
                ▼                                           ▼
 ┌──────────────────────────────────────────────────────────────────────────┐
 │ per-chain state: pool registry + pool cache (2 s) · fees · router table  │
 └──────────────┬──────────────────────────────────────────┬────────────────┘
                │ (3)                                      │ (5)
                ▼                                          ▼
 ┌──────────────────────────────┐            ┌──────────────────────────────┐
 │ quoter                       │            │ swap builder (stateless)     │
 │ direct · 2-hop · split       │            │  fee path: FlowRouterEvm     │
 │ minimum_out (gross)          │            │   swapV2 / swapV3 /          │
 └──────┬───────────────▲───────┘            │   swapCurve / executeSwap    │
        │ (4) quote,    │ (4) GET /quote,    │  direct path: V2 / V3 router │
        │ quote-ws ticks│ quote-ws subscribe │  unsigned EIP-1559 tx        │
        ▼               │                    └──────┬───────────────▲───────┘
 ┌──────────────────────┴────────────────────────────┴───────┐       │
 │ integrator client                              (6) tx     │───────┘
 │                                                           │ (5) POST /swap
 │                                                           │     with the quote
 └──────────────────────────────┬────────────────────────────┘
                                │ (7) signs and submits
                                ▼
 ┌──────────────────────────────────────────────────────────────────────────┐
 │ chain: FlowRouterEvm (open-source/router-evm/swap-routing) or DEX router │
 └──────────────────────────────────────────────────────────────────────────┘
```

## The flows

1. At startup each enabled chain gets its state: router table, FlowRouterEvm address and listening
   settings (R1–R4).
2. Pool state and fee history come from the chain's RPC into memory, keeping quotes and fees off
   the request path (R8, R9, R24).
3. The quoter reads only in-memory state, treating anything older than 2 s as absent (R8, R10).
4. `/quote` and quote-ws validate the request and answer the best route with a gross floor (R5–R7,
   R11–R13).
5. `/swap` takes the client's quote as given and builds the call for the fee path or the direct
   path (R14–R23).
6. The response is an unsigned EIP-1559 transaction with gas and fees, plus any approval needed
   first (R14, R24–R26).
7. The client signs and submits; on the fee path FlowRouterEvm charges the fee and enforces the
   floor (R11, R16, R18).
