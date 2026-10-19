# Open-source — Router EVM — Swap routing — Architecture

How one swap passes through FlowRouterEvm: the caller's input comes in, the router drives one DEX
family (or up to five generic hops), measures the output by balance difference, and pays the
recipient, the treasury and any whitelisted referrer in the same transaction. The admin's only lever,
the integrator whitelist, sits to the side. Behaviour is bound by SPEC.md; this file only draws it.

## The picture

```text
 ┌──────────────────────────────┐                       ┌──────────────────────────────┐
 │ caller (wallet signing a     │                       │ admin                        │
 │ call built by an integrator) │                       │ add / remove integrator      │
 └──────────────┬───────────────┘                       └──────────────┬───────────────┘
                │ (1) swap call, input by                              │ (8)
                │     allowance or ETH value                           ▼
                ▼                                       ┌──────────────────────────────┐
 ┌───────────────────────────────────────────────┐      │ integrator whitelist         │
 │ FlowRouterEvm (immutable, one per chain)      │      └──────────────┬───────────────┘
 │  reentrancy lock · input checks · wrap native │                     │
 │                                               │◄────────────────────┘
 │  swapV2 · swapV3 · swapV4 · swapCurve ·       │          (6) referrer check
 │  swapMulti (≤ 5 hops) · executeSwap           │
 │                                               │ (2)   ┌─────────────────────────────┐
 │  (2) pay or approve input                     ├──────►│ DEX: V2 pair, V3 pool,      │
 │                                               │ (3)   │ V4 PoolManager, Curve pool, │
 │  (3) call the DEX                             ├──────►│ generic target              │
 │                                               │       └──────────────┬──────────────┘
 │  (4) V3 callback / V4 unlock, from the        │                      │
 │      stashed pool only; output to the router  │◄─────────────────────┘
 │  (5) balance after − before = gross;          │          (4) output
 │      gross ≥ minAmountOut or revert           │
 │  (6) fee = gross × feeBps; split if referrer  │
 └──────┬────────────────┬────────────────┬──────┘
        │ (7) net        │ (7) fee share  │ (7) referral share
        ▼                ▼                ▼
 ┌──────────────┐ ┌──────────────┐ ┌──────────────┐
 │ recipient    │ │ treasury     │ │ referrer     │
 └──────────────┘ └──────────────┘ └──────────────┘
```

## The flows

1. The caller enters one swap entry point under the shared lock; the router checks inputs, pulls
   the declared input from the caller only, and wraps a native input (R5–R12, R27).
2. The input goes to the DEX: transferred to a V2 pair, held for a V3 or V4 callback, or approved
   to a Curve pool or generic target (R8, R22, R23, R25, R26, R30).
3. The router calls the DEX with the caller's parameters, forwarding no more ETH than the caller
   sent; a revert reverts the swap (R22–R26, R31).
4. A V3 callback or V4 unlock is accepted only from the pool or PoolManager stashed for this swap
   and pays at most this swap's input (R23, R25, R29).
5. Gross output is the router's balance difference in the output token, checked against the
   caller's pre-fee floor (R14, R15, R20).
6. The fee is taken from the gross in the output token and split with the referrer when it is
   whitelisted; an unlisted referrer reverts (R16–R18).
7. Net output, fee share and referral share leave the router in this transaction, as ETH for a
   native output, and one `Swap` event records them (R13, R19, R21, R28).
8. The admin adds or removes integrators, the only state that changes after deployment (R1, R3,
   R4).
