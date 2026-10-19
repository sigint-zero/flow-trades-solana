# Open-source — Router Solana — Swap routing — Architecture

One swap instruction inside the program: the checks before any hop, the sequential CPIs, the single
minimum on the final output, and the fee split to treasury and integrator; beside it, the admin path
that writes the config once and manages the integrator whitelist. Behaviour is bound by SPEC.md;
this file only draws it.

## The picture

```text
 ┌──────────────────────────────┐       ┌──────────────────────────────────────────┐
 │ client tx (user signs)       │       │ deployer / admin                         │
 │ e.g. trades-solana /swap     │       └─────┬────────────────────────────┬───────┘
 └──────────────┬───────────────┘             │ (6) init once              │ (7) add /
                │ (1) swap: 1–5 hops,         ▼                            ▼ remove
                │     min_amount_out   ┌────────────────────┐  ┌──────────────────────┐
                ▼                      │ config PDA         │  │ integrator PDAs      │
 ┌────────────────────────────────┐(2) │ write-once: admin, │  │ ["integrator", w]    │
 │ (2) checks: signer, token      │◄───┤ fee, treasury,     │  └───────────┬──────────┘
 │ program, output mint,          │    │ split              │              │
 │ config, the referral's         │    └────────────────────┘              │
 │ integrator PDA                 │◄───────────────────────────────────────┘
 └──────────────┬─────────────────┘                            (2) whitelist
                │ (3) CPI per hop, in order, any program
                ▼
 ┌────────────────────────────────┐  (3)   ┌──────────────────────────────────┐
 │ hop programs: DEX, system,     ├───────►│ user token accounts              │
 │ token; user's signature only   │        │ input · intermediates ·          │
 └────────────────────────────────┘        │ output (only output read)        │
                                           └────────────────┬─────────────────┘
                                                            │
 ┌────────────────────────────────┐                         │
 │ (4) output rose by at least    │◄────────────────────────┘
 │ min_amount_out, gross, once    │     (4) output balance
 └──────────────┬─────────────────┘
                │ (5) fee_bps > 0: TransferChecked out of the output account
                ├───────────────────────► treasury token account (rest of the fee)
                └───────────────────────► integrator token account (referral share)
```

## The flows

1. A client submits one swap instruction with its hops, accounts and route minimum (R8, R9).
2. Before any hop the program checks the signer, token program and output mint, reads the config,
   and with a referral requires the referral owner's integrator PDA (R10, R11).
3. Each hop runs as a CPI with the user's own authority; input and intermediates are never read
   and the hops are not tied to the output account (R12, R14).
4. After the last hop the output's gross increase must meet the minimum (R13, R15).
5. A non-zero fee is charged from the output and split between integrator and treasury, into
   token accounts the client already created (R16–R21).
6. The config is written once, by the deploying authority, within its bounds (R1–R5).
7. The admin creates and removes integrator PDAs, and no third party can block either PDA's
   creation (R5, R7).
