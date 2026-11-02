# Open-source — Trades EVM — Swap stream — Architecture

How one chain's swaps reach subscribers: a head follower or log subscription feeds blocks or events
in, traces are walked for swap calls, each swap is scaled by token decimals and priced, and a
bounded broadcast fans it out to filtered websocket subscribers. Behaviour is bound by SPEC.md;
this file only draws it.

## The picture

```text
 ┌──────────────────────────────┐   ┌──────────────────────────────┐   ┌──────────────────┐
 │ RPC websocket                │   │ RPC HTTP (tracing node)      │   │ Binance ticker   │
 └──────┬────────────────┬──────┘   └──────┬───────────────┬───────┘   └────────┬─────────┘
        │ (1) new heads  │ (3) swap        │ (1) polling   │ (2) block          │ (5) native
        │                │     events      │     head      │     traces         │     USD price
        ▼                │                 ▼               │                    │
 ┌─────────────────────────────────┐       │               │                    │
 │ head follower (ws-heads/polling)│◄──────┘               │                    │
 └──────────────┬──────────────────┘                       │                    │
                │ (2) block numbers                        ▼                    │
                ▼                          ┌──────────────────────────────┐     │
 ┌──────────────────────────────┐          │ tracer, ≤ 8 blocks at once   │     │
 │ trace walker: V2/V3/V4,      │◄─────────│                              │     │
 │ Curve, Balancer V2           │   (2)    └──────────────────────────────┘     │
 └──────────────┬───────────────┘                                               │
                │ (4)            ┌──────────────────────────────┐               │
                │◄───────────────│ core decoders (logs mode)    │◄── (3)        │
                ▼                └──────────────────────────────┘               │
 ┌──────────────────────────────────────────────────────────────┐               │
 │ decimals (chain table, else read) · native and USD pricing   │◄──────────────┘
 └──────────────┬───────────────────────────────────────────────┘
                │ (6) broadcast buffer, 8,192 by default
                ▼
 ┌──────────────────────────────────────────────────────────────┐
 │ /v1/{chain}/swap-stream: filter per subscriber, lagged, ping │──► (7) subscribers
 └──────────────────────────────────────────────────────────────┘
```

## The flows

1. In trace modes the follower takes new heads over websocket, or polls the head over HTTP, and
   hands each block on (R2, R3).
2. Each block is traced with the call tracer, several at once, and must not be skipped on failure
   (R3, R4).
3. In `logs` mode V2 and V3 swap events arrive over websocket instead, and an unseen pool's tokens
   are read first (R5).
4. The walker, or in `logs` mode the core's decoders, turns each swap call or event into a swap
   with its pool, user, amounts and venue label (R6, R7, R16).
5. Amounts are scaled by real token decimals, from the core's chain table or read on chain, and
   valued in native and US dollars where a stablecoin or wrapped-native side allows (R8–R10).
6. Swaps enter a bounded broadcast that never back-pressures the follower (R13).
7. Each subscriber gets the swaps its filter matches, a `lagged` count when it falls behind, and
   pings (R11–R14).
