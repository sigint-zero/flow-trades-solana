# Open-source — Router EVM — Swap routing — Architecture

How one swap passes through FlowRouterEvm: the caller's input comes in, the router runs a typed
route of one to three hops, making every pool call itself, measures the output by balance
difference, and pays the recipient, the treasury and any whitelisted referrer in the same
transaction. The admin's levers, the integrator whitelist and the admin handover, sit to the side.
Behaviour is bound by SPEC.md; this file only draws it.

## The picture

```text
 ┌──────────────────────────────┐                       ┌──────────────────────────────┐
 │ caller (wallet signing a     │                       │ admin (multisig)             │
 │ call built by an integrator) │                       │ whitelist · admin handover   │
 └──────────────┬───────────────┘                       └──────────────┬───────────────┘
                │ (1) swap(route), input by                            │ (8)
                │     exact allowance or ETH value                     ▼
                ▼                                       ┌──────────────────────────────┐
 ┌───────────────────────────────────────────────┐      │ integrator whitelist, admin  │
 │ FlowRouterEvm (immutable, one address per     │      └──────────────┬───────────────┘
 │ version on every chain)                       │                     │
 │  lock · deadline · route and pool checks ·    │◄────────────────────┘
 │  pull exactly amountIn · wrap native          │          (6) referrer check
 │                                               │
 │  per hop, 1 to 3: V2 · Solidly · V3 · V4      │ (2)   ┌─────────────────────────────┐
 │  (2) pay the hop input, never approve         ├──────►│ DEX: V2 pair, Solidly pool, │
 │  (3) call the pool with a router-encoded call ├──────►│ V3-shape pool, PoolManager  │
 │                                               │ (3)   │ (hookless V4 pools only)    │
 │  (4) callback from the running hop's pool or  │       └──────────────┬──────────────┘
 │      the PoolManager only, capped at the hop  │                      │
 │      input; output measured by balance        │◄─────────────────────┘
 │  (5) gross − fee ≥ minAmountOut or revert     │          (4) callback, output
 │  (6) fee = gross × feeBps; split if referrer  │
 └────┬───────────┬───────────┬───────────┬──────┘
      │ (7) net   │ (7) fee   │ (7) share │ (7) leftover input
      ▼           ▼           ▼           ▼
 ┌─────────┐ ┌─────────┐ ┌─────────┐ ┌─────────┐
 │recipient│ │treasury │ │referrer │ │ caller  │
 └─────────┘ └─────────┘ └─────────┘ └─────────┘
```

## The flows

1. The caller enters `swap` under the lock with a typed route; the router checks the deadline, the
   route and each pool's tokens, pulls exactly the input from the caller and wraps a native input
   (R6, R7, R35, R37, R38, R40–R42, R52).
2. Each hop's input goes to its pool by transfer to a V2 or Solidly pair, or is held for a V3
   callback or V4 settle; the router grants no allowance (R39, R44, R30).
3. The router calls each pool with a call it encodes itself, forwarding no more ETH than the caller
   sent, and refuses V4 pools with hooks (R36, R31, R51).
4. A V3 callback or V4 unlock is honoured only from the running hop's pool or the PoolManager, once,
   for at most the hop's input and its whole input; the output lands in the router and is measured
   by balance difference (R14, R29, R39, R45, R47, R49, R50).
5. Gross output less the fee is checked against the caller's floor (R16, R53).
6. The fee is taken from the gross in the output token and split with the referrer when it is
   whitelisted; an unlisted referrer reverts (R16–R18).
7. Net output, fee share and referral share leave the router in this transaction, as ETH for a
   native output, any leftover input goes back to the caller, and one `Swap` event records them
   (R19, R28, R46, R48, R52, R54).
8. The admin adds or removes integrators and hands its role over in two steps, the only state that
   changes after deployment (R4, R55, R56).
