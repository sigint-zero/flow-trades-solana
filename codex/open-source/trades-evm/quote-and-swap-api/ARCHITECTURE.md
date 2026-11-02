# Open-source — Trades EVM — Quote and swap API — Architecture

How a request moves through the EVM swap API: per-chain state kept by the swap core and fed from
the swap stream, quotes answered from that state in memory, and a client's quote turned into an
unsigned transaction to FlowRouterEvm by the core's one builder. The client signs and submits; the
service never does. Behaviour is bound by SPEC.md; this file only draws it.

## The picture

```text
 ┌──────────────────────────────┐   ┌──────────────────────────────┐   ┌───────────────────────┐
 │ operator: CLI, env, TOML     │   │ RPC endpoints, per chain     │   │ swap-stream           │
 └──────────────┬───────────────┘   └──────────────┬───────────────┘   └───────────┬───────────┘
                │ (1) chains, router               │ (2) startup reads,            │ (2) decoded
                │     override                     │     router config, fees       │     pool events
                ▼                                  ▼                               ▼
 ┌─────────────────────────────────────────────────────────────────────────────────────────────┐
 │ swap core, per chain: chain table · block-stamped pool state · router config · fee history  │
 └──────────────┬────────────────────────────────────────────────────┬─────────────────────────┘
                │ (3)                                                │ (5)
                ▼                                                    ▼
 ┌──────────────────────────────┐                     ┌──────────────────────────────┐
 │ quoter: 1 to 3 hops,         │                     │ route builder (stateless)    │
 │ one route, net floor         │                     │ FlowRouterEvm swap,          │
 └──────┬───────────────▲───────┘                     │ deadline, exact approvals    │
        │ (4) quote,    │ (4) GET /quote,             └──────┬───────────────▲───────┘
        │ quote-ws ticks│ quote-ws subscribe                 │ (6) tx,       │ (5) POST /swap
        ▼               │                                    ▼ approvals     │     with the quote
 ┌──────────────────────┴────────────────────────────────────────────────────┴───────┐
 │ integrator client                                                                 │
 └──────────────────────────────────────────┬────────────────────────────────────────┘
                                            │ (7) signs and submits
                                            ▼
 ┌───────────────────────────────────────────────────────────────────────────────────┐
 │ chain: FlowRouterEvm (open-source/router-evm/swap-routing), which calls the pools │
 └───────────────────────────────────────────────────────────────────────────────────┘
```

## The flows

1. At startup each enabled chain gets its row from the core's chain table, its router address and
   listening settings (R1–R4).
2. Every registered pool's state is read once at startup, then kept current from the stream's
   decoded events; router config and fee history come from the chain's RPC (R9, R24, R33).
3. The quoter reads only in-memory state, treating anything past the chain's state-age bound as
   absent and walking every crossed tick (R8, R10).
4. `/quote` and quote-ws validate the request and answer one route with its floor on what the
   recipient receives (R5–R7, R11–R13, R19).
5. `/swap` takes the client's quote as given and hands it to the core's builder (R14–R18, R31).
6. The response is an unsigned EIP-1559 transaction with gas, fees and a deadline, plus any
   approvals to submit first (R14, R24–R26, R37).
7. The client signs and submits; FlowRouterEvm charges the fee and enforces the floor (R11, R16,
   R18).
