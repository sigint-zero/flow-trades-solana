# Open-source — Router EVM

FlowRouterEvm, an immutable contract with one address per version on every EVM chain it is
deployed to. It runs a typed route of one to three hops, making every pool call itself, measures
what arrived, charges the protocol fee in the output token, splits it with a whitelisted referrer
and pays the rest to the recipient, all in the caller's transaction. trades-evm's swap core and the
managed EVM daemon build calls to it.

## The picture

```text
 ┌────────────────────────────────┐                 ┌─────────┐
 │ trades-evm swap core, managed  │                 │ admin   │
 │ EVM daemon, or the integrator  │                 └────┬────┘
 └────┬───────────────────────────┘                      │
      │ (1) unsigned call                                │
      │                                                  │ (5) whitelist and
 ┌────▼─────────────────┐                                │ admin handover
 │ user's wallet        │                                │
 └────┬─────────────────┘                                │
      │ (2) signed call, input by                        │
      │ exact allowance or ETH value                     │
 ┌────▼──────────────────────────────────────────────────▼──────────────────────┐(6)┌──────────┐
 │ swap-routing                                                                 ├──►│ indexers │
 │ lock, typed hops, router-encoded pool calls, net minimum, fee split          │   └──────────┘
 │ immutable, one address per version; integrator whitelist, admin handover     │
 └──────▲─────────────────────┬────────────────────┬────────────────────┬───────┘
        │                     │                    │                    │
        │ (3) call,           │ (4) net            │ (4) fee            │ (4) share
        │ output              │                    │                    │
 ┌──────▼─────────┐   ┌───────▼────────┐   ┌───────▼────────┐   ┌───────▼───────┐
 │ DEX contracts  │   │ recipient      │   │ treasury       │   │ referrer      │
 └────────────────┘   └────────────────┘   └────────────────┘   └───────────────┘
```

## The flows

1. trades-evm's swap core builds a FlowRouterEvm `swap` call on the fee path
   (`open-source/trades-evm/swap-core`), the managed EVM daemon builds one for each custodial swap
   (`managed/evm-daemon/swap-execution`), and an integrator may build one itself.
2. The user's wallet signs and sends the call, with the input by exact allowance or as ETH value
   (`open-source/router-evm/swap-routing`).
3. The router pays each hop's input to its pool by transfer or in the pool's callback, calls it with
   a call it encodes itself, and measures the output as its own balance difference
   (`open-source/router-evm/swap-routing`).
4. The net output goes to the recipient and the fee shares to the treasury and any whitelisted
   referrer, in the same transaction (`open-source/router-evm/swap-routing`).
5. The admin adds and removes integrators and hands its role over in two steps, the only state
   that changes after deployment (`open-source/router-evm/swap-routing`).
6. Every swap, whitelist change and admin handover is emitted as an event for indexers
   (`open-source/router-evm/swap-routing`).

## Navigation

| Folder | Covers | Read it when |
|-|-|-|
| [swap-routing](swap-routing/) | Configuration and admin, output and fee, funds safety, the typed route, input and leftovers, callbacks, native ends and floor, deployment and release; 47 rules | You build calls to the router, deploy it to a chain, or audit what it can move |
