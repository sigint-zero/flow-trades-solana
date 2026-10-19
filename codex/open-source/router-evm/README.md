# Open-source — Router EVM

FlowRouterEvm, an immutable contract deployed once per EVM chain. It runs one swap on a DEX the
caller names, measures what arrived, charges the protocol fee in the output token, splits it with a
whitelisted referrer and pays the rest to the recipient, all in the caller's transaction. trades-evm
builds calls to it on its fee path.

## The picture

```text
 ┌────────────────────────────────┐                 ┌─────────┐
 │ trades-evm quote-and-swap-api  │                 │ admin   │
 │ fee path, or the integrator    │                 └────┬────┘
 └────┬───────────────────────────┘                      │
      │ (1) unsigned call                                │
      │                                                  │ (5) add or remove
 ┌────▼─────────────────┐                                │ integrators
 │ user's wallet        │                                │
 └────┬─────────────────┘                                │
      │ (2) signed call, input by                        │
      │ allowance or ETH value                           │
 ┌────▼──────────────────────────────────────────────────▼──────────────────────┐(6)┌──────────┐
 │ swap-routing                                                                 ├──►│ indexers │
 │ lock, input checks, DEX call, gross minimum, fee split                       │   └──────────┘
 │ immutable, one per chain; integrator whitelist                               │
 └──────▲─────────────────────┬────────────────────┬────────────────────┬───────┘
        │                     │                    │                    │
        │ (3) call,           │ (4) net            │ (4) fee            │ (4) share
        │ output              │                    │                    │
 ┌──────▼─────────┐   ┌───────▼────────┐   ┌───────▼────────┐   ┌───────▼───────┐
 │ DEX contracts  │   │ recipient      │   │ treasury       │   │ referrer      │
 └────────────────┘   └────────────────┘   └────────────────┘   └───────────────┘
```

## The flows

1. trades-evm's `/swap` builds a FlowRouterEvm call when the caller asks for the fee path; an
   integrator may build one itself (`open-source/trades-evm/quote-and-swap-api`).
2. The user's wallet signs and sends the call, with the input by allowance or as ETH value
   (`open-source/router-evm/swap-routing`).
3. The router pays or approves the input to the DEX contract, calls it, and measures the output as
   its own balance difference (`open-source/router-evm/swap-routing`).
4. The net output goes to the recipient and the fee shares to the treasury and any whitelisted
   referrer, in the same transaction (`open-source/router-evm/swap-routing`).
5. The admin adds and removes integrators, the only state that changes after deployment
   (`open-source/router-evm/swap-routing`).
6. Every swap and whitelist change is emitted as an event for indexers
   (`open-source/router-evm/swap-routing`).

## Navigation

| Folder | Covers | Read it when |
|-|-|-|
| [swap-routing](swap-routing/) | Configuration and admin, entry points, native currency, output, minimum and fee, DEX families, funds safety, deployment; 34 rules | You build calls to the router, deploy it to a chain, or audit what it can move |
