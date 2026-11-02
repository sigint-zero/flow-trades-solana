# Open-source

Self-hosted swap APIs and swap streamers for Solana and EVM chains, and the on-chain routers their
swaps pass through. An integrator runs one binary against their own RPC, gets quotes and unsigned
transactions, and has their users sign and submit them; nothing here holds a user's key. On Solana
every swap the server builds is wrapped in router-solana; on EVM chains every swap goes through
router-evm. Each server is built on its chain family's swap core library.

## The picture

```text
                  ┌────────────────────────────────────────────────────────────────────────────┐
                  │ integrators' apps and bots, whose users' wallets sign and submit           │
                  └──▲───────────▲────────────┬────────────────▲─────────▲──────────────┬──────┘
                     │           │            │ (4)            │         │              │ (10)
                     │(1)        │(2)         │ signed         │(7)      │(8)           │ signed
                     │           │            │                │         │              │
 ┌───────────┐(6) ┌──▼───────────┴───┐        │             ┌──▼─────────┴───┐          │
 │ docs-site ├───►│ trades-solana    │        │             │ trades-evm     │          │
 │ describes │    │ API and stream   │        │             │ API and stream │          │
 └───────────┘    └────────▲─────────┘        │             └────────▲───────┘          │
                           │(3)               │                      │(9)               │
                           │                  │                      │                  │
                  ┌────────┴─────────┐        │             ┌────────┴───────┐          │
                  │ integrator's     │        │             │ integrator's   │          │
                  │ Geyser or RPC    │        │             │ RPC per chain  │          │
                  └────────▲─────────┘        │             └────────▲───────┘          │
                           │(3)               │                      │(9)               │
                           │                  │                      │                  │
                  ┌────────┴─────────┐(5)┌────▼──────────┐  ┌────────┴───────┐(11)┌─────▼──────┐
                  │ Solana chain:    │◄──┤ router-solana │  │ EVM chains:    │◄───┤ router-evm │
                  │ DEX programs     │   │ fee, min-out  │  │ DEX contracts  │    │ fee, typed │
                  └──────────────────┘   └───────────────┘  └────────────────┘    └────────────┘
```

## The flows

1. Integrators call `/quote`, `/quote-ws` and `/swap` on trades-solana and get quotes and unsigned
   transactions back (`open-source/trades-solana/quote-and-swap-api`).
2. Integrators subscribe to `/swap-stream` for every confirmed swap on the venues trades-solana
   tracks (`open-source/trades-solana/swap-stream`).
3. trades-solana follows Solana at confirmed commitment on the integrator's Yellowstone Geyser or
   RPC block subscription (`open-source/trades-solana/pool-state`).
4. The user's wallet signs and submits each transaction, one router-solana swap instruction around
   the DEX instructions (`open-source/trades-solana/quote-and-swap-api`).
5. router-solana runs each hop as a CPI, checks one minimum on the gross output, which the server
   raised by the fee, and charges the fee to the treasury and a whitelisted integrator
   (`open-source/router-solana/swap-routing`).
6. The docs site describes trades-solana and defines none of its behaviour
   (`open-source/trades-solana/quote-and-swap-api`).
7. Integrators call `/v1/{chain}/quote`, `quote-ws` and `swap` on trades-evm for every chain its
   swap core carries and get quotes and unsigned EIP-1559 transactions back
   (`open-source/trades-evm/quote-and-swap-api`).
8. Integrators subscribe to `/v1/{chain}/swap-stream` for the swaps in every block trades-evm
   follows (`open-source/trades-evm/swap-stream`).
9. trades-evm follows each enabled chain on the integrator's RPC, for pool state and fee history
   (`open-source/trades-evm/quote-and-swap-api`) and for blocks, traces and swap logs
   (`open-source/trades-evm/swap-stream`).
10. The user's wallet signs and submits the transaction, through router-evm
    (`open-source/trades-evm/quote-and-swap-api`).
11. router-evm runs the typed route with calls it encodes itself, measures the output by balance
    difference, checks the net minimum after its fee and pays the recipient, the treasury and any
    whitelisted referrer in the same transaction (`open-source/router-evm/swap-routing`).

## Navigation

| Folder | Covers | Read it when |
|-|-|-|
| [HIGH-LEVEL-SPEC.md](HIGH-LEVEL-SPEC.md) | What binds every open-source component: parts, data ownership, 13 principles, build order | Before writing or changing any open-source spec |
| [trades-solana](trades-solana/) | The Solana swap server: pool state, the quote and swap API, the swap stream; 3 specs, 80 rules | You run or change the Solana server, or build a client of its quote, swap or stream interfaces |
| [router-solana](router-solana/) | The on-chain Solana router program: config, the swap instruction, the fee; 1 spec, 22 rules | You build router instructions, deploy or administer a router, or check what a Solana swap is charged |
| [trades-evm](trades-evm/) | The EVM swap core library and the server on it: swap core, quote and swap API, swap stream; 3 specs, 84 rules | You run or change the EVM binary, link the core, or build a client of its quote, swap or stream interfaces |
| [router-evm](router-evm/) | FlowRouterEvm, the immutable typed-route router contract, one address per version; 1 spec, 47 rules | You build calls to the EVM router, deploy it to a chain, or audit what it can move |
