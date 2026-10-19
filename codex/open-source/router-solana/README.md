# Open-source — Router Solana

The on-chain Solana program every swap trades-solana builds passes through. One instruction runs a
route of one to five DEX hops, enforces one minimum on the final output and charges the protocol fee
in the output token, sharing it with a whitelisted integrator. trades-solana is its reference
client; any client can build the instruction.

## The picture

```text
 ┌──────────────────────────────────┐               ┌────────────────────┐
 │ trades-solana quote-and-swap-api │               │ deployer and admin │
 │ or any other client              │               └───────┬────────────┘
 └────┬─────────────────────────▲───┘                       │
      │ (1) unsigned tx         │                           │
      │                         │                           │ (5) init config once,
 ┌────▼─────────────────┐       │ (6) config,               │ add or remove
 │ user's wallet        │       │ read at startup           │ integrators
 └────┬─────────────────┘       │                           │
      │ (2) signed swap,        │                           │
      │ 1–5 hops                │                           │
 ┌────▼─────────────────────────┴───────────────────────────▼───────────────────┐
 │ swap-routing                                                                 │
 │ checks, a CPI per hop, one minimum on the gross output, fee split            │
 │ config PDA, write-once; integrator PDAs, the whitelist                       │
 └────────┬─────────────────────────────┬─────────────────────────┬─────────────┘
          │                             │                         │
          │ (3) CPI per hop             │ (4) fee                 │ (4) referral share
          │                             │                         │
 ┌────────▼───────────────┐   ┌─────────▼────────────┐   ┌────────▼─────────────┐
 │ DEX programs           │   │ treasury's account   │   │ integrator's account │
 └────────────────────────┘   └──────────────────────┘   └──────────────────────┘
```

## The flows

1. trades-solana, or any other client, builds one router swap instruction around the DEX
   instructions, in the account layout of the deployment it names
   (`open-source/trades-solana/quote-and-swap-api`).
2. The user's wallet signs and submits it with its hops, accounts and route minimum
   (`open-source/router-solana/swap-routing`).
3. The program checks the signer, token program, output mint, config and any integrator PDA, then
   runs each hop as a CPI with the user's own authority (`open-source/router-solana/swap-routing`).
4. After the last hop the output's gross increase must meet the minimum, and a non-zero fee is split
   between the treasury's and the integrator's token accounts (`open-source/router-solana/swap-routing`).
5. The deploying authority writes the config once, and the admin creates and removes integrator
   PDAs (`open-source/router-solana/swap-routing`).
6. trades-solana reads the fee rate and treasury from the config once at startup
   (`open-source/trades-solana/quote-and-swap-api`).

## Navigation

| Folder | Covers | Read it when |
|-|-|-|
| [swap-routing](swap-routing/) | Deployment and config, the swap instruction, the fee; 22 rules | You build router instructions, deploy or administer a deployment, or check what a swap is charged |
