# Open-source — Router Solana — Swap routing

**Repo:** `sigint-zero/flow-router-solana`
**Owner:** aron
**Updated:** 2026-10-03 · verified against `flow-router-solana@581aa70`

## What it is

The on-chain Solana program every swap the open-source Solana server builds passes through. One
swap instruction runs a
route of one to five DEX legs as sequential CPIs, enforces one minimum on the route's final output,
and charges the protocol fee in the output token, sharing it with a whitelisted integrator. The
self-hosted swap server (open-source/trades-solana/quote-and-swap-api) is the reference client; any
client can build the instruction, and the fee binds only what that instruction routes through it.

## Business rules

### Deployment and config

R1. The program has no compiled-in id: a deployment's id is the program keypair it was deployed
with, not the deployer's, and every client names the deployment it uses (the swap server through
`ROUTER_PROGRAM_ID`).

R2. Each deployment has one config account, the PDA `["config"]` of 76 bytes holding the
`flowconf` discriminator, admin, `fee_bps`, treasury wallet and `referral_split_bps`. It is
write-once: no instruction changes or closes it.

R3. `initialize_config` refuses a `fee_bps` or `referral_split_bps` above 10,000, a signer that is
not the admin named in the data, a wrong config address, a config that already exists and a wrong
system program; the admin pays the rent. Any `fee_bps` from 0 to 10,000 is accepted, and 10,000
charges the whole output.

R4. Only the deploying authority can initialise a deployment's config; no other signer can become
its admin or set its treasury and fee.

R5. No third party can stop the config being initialised or a wallet being whitelisted (R7), for
example by sending lamports to the PDA address first.

R6. The second-generation program, built from this source, stays upgradeable, its upgrade
authority on a deployer or cold key; a config-format change needs a new program id. The
first-generation deployment is immutable, uses the legacy account layout without an output-mint
account and plain `Transfer`, and its source is not in this repository.

R7. The admin's only powers are `add_integrator`, which creates the 40-byte PDA
`["integrator", wallet]` (admin pays, a second add is refused), and `remove_integrator`, which
zeroes it and returns its rent to the admin.

### Swap instruction

R8. Swap data is the discriminator, a hop count from 1 to 5, each hop's program id, instruction
data and account count, then `amount_in` and `min_amount_out`; data too short for that layout, or a
hop count outside 1 to 5, is `InvalidInstructionData`.

R9. Accounts are the payer (signer), N+1 token accounts (input, each intermediate, output), the
config, the protocol fee account, the referral account or the program id for none, the token
program, the output mint, then every hop's accounts in order, then anything the CPIs need (DEX
program ids, the integrator PDA). Fewer than N+7 accounts, or fewer than the hops' account counts
add up to, is `NotEnoughAccounts`.

R10. Before any hop the program requires that the payer signs, the token program is SPL Token or
Token-2022, the output mint is owned by that token program and is the output account's mint, and
the config is owned by the program, at least 76 bytes, with the `flowconf` discriminator.

R11. With a referral account, the integrator PDA for the referral account's owner, owned by the
program, must be among the accounts, else the swap fails `Unauthorized`. This holds whatever the
fee rate, zero included.

R12. Hops run in order, each a CPI to its own program id with its data and its slice of accounts,
signer and writable flags taken from the outer transaction. Any program id is accepted, the system
and token programs included; the program signs for nothing, so a hop can do only what the user's
own signature allows. A failing hop reverts the whole transaction with its own error.

R13. After the last hop the program checks once that the output account's balance rose by at least
`min_amount_out`, measured gross, before the fee; else `SlippageExceeded`.

R14. The router guarantees nothing beyond the output account: it never reads the input or
intermediate accounts, gives intermediate hops no floor, logs `amount_in` without enforcing it, and
does not tie the hops to the output account it is given.

R15. The token program passed must own the output account.

### Fee

R16. With `fee_bps` zero the program charges nothing and never reads the protocol fee account.

R17. Otherwise the program charges `floor(received × fee_bps / 10000)` of the output token, where
`received` is the output account's gross increase, moved out of that account with
`TransferChecked` under the payer's authority: the referral share
`floor(fee × referral_split_bps / 10000)` to the referral account, the rest to the protocol fee
account, whose owner must be the treasury wallet when that rest is above zero.

R18. No product overflow ever zeroes the fee or the referral share; both hold for every received
amount.

R19. Each fee destination must already be a token account of the output mint; the program creates
none, and a missing or wrong-mint destination reverts the swap.

R20. A transfer-fee mint's shares arrive net of the mint's own transfer fee; a mint whose transfer
hook names a program reverts whenever a share is transferred, because the hook's accounts are not
forwarded.

R21. The user keeps `received` less the fee, which can be below `min_amount_out`; the output
account must be owned by, or delegated to, the payer for the fee transfer to succeed.

R22. Errors are custom codes 0 `InvalidInstructionData`, 1 `SlippageExceeded`, 2 `InvalidFeeBps`,
3 `BalanceReadFailed`, 4 `CpiFailed` (unused), 5 `NotEnoughAccounts`, 6 `InvalidAccount`,
7 `AlreadyInitialized`, 8 `Unauthorized`; a missing signature is `MissingRequiredSignature`, and a
CPI's error passes through unchanged.

## Boundaries

| Direction | What | Other end |
|-|-|-|
| in | Swap instructions built around DEX instructions | open-source/trades-solana/quote-and-swap-api, any client |
| in | Router-wrapped swaps (required there, not yet built) | managed/sol-daemon/swap-execution |
| out | CPIs to each hop's program | DEX programs, system and token programs |
| out | Fee shares in the output token | the treasury's and the integrator's token accounts, created by the client |
| in | `initialize_config`, `add_integrator`, `remove_integrator` | the deployer and the admin |
| out | Config account, read once at startup | open-source/trades-solana/quote-and-swap-api |
| peer | The same fee and min-out model on EVM | open-source/router-evm/swap-routing |

## Edge cases

| Condition | Behaviour |
|-|-|
| Stranger calls `initialize_config` first on a new deployment | Must be refused; today the stranger becomes admin for good (R4) |
| Stranger sends lamports to the config or an integrator PDA address first | Must not block; today that init or add fails for good (R5) |
| `fee_bps` 10,000 | The user receives nothing; the check on gross still passes (R3, R13) |
| `received × fee_bps` overflows u64 | Must still charge the fee; today it charges zero (R18) |
| `referral_split_bps` 10,000, referral account named | The protocol fee account is not checked or paid (R17) |
| `min_amount_out` 0 | Any outcome passes the check, a fall in the output balance included (R13) |
| Output account is also the input account (a circular route) | The minimum and the fee apply to the net gain only (R13, R17) |
| Referral account whose owner is not whitelisted | `Unauthorized`, even on a zero-fee deployment (R11) |
| Integrator removed | Later swaps naming it fail `Unauthorized` (R7, R11) |
| Six hops | `InvalidInstructionData` (R8) |
| Hop leaves the intermediate short and the user already holds that token | Not detected by the router (R14) |
| Client names an output account the hops do not pay into | Fee and minimum apply to that account only; nothing is charged (R14) |
| Treasury has no token account for the output mint, fee above zero | The swap reverts (R19) |
| Output account not owned by or delegated to the payer | The fee transfer fails and the swap reverts (R21) |
| Transfer-hook output mint, a share above zero | Reverts (R20) |
| Fee rounds to zero on a tiny output | Nothing charged; the protocol fee account is not checked (R17) |
| Another program-owned account passed as config | Refused unless it carries the config discriminator and size (R10) |

## Open questions

1. Owner to confirm R4, which is inferred from the README's security model. Today anyone can call
   `initialize_config` first and name themselves admin, treasury and fee (`src/processor.rs:96-117`),
   and a hijacked config needs a new program id. Gating on the upgrade authority, or deploying and
   initialising in one transaction, makes R4 true; the README's deploy steps say neither.
2. Owner to confirm R5, also inferred. Both PDAs are made only with `create_account`
   (`src/processor.rs:128`, `:208`), which fails on an address already holding lamports, so anyone
   can brick a new deployment's init, or block one wallet's whitelisting, for the rent-exempt
   minimum. Allocate-assign-fund creation makes R5 true.
3. Owner to confirm that the minimum binds the gross output before the fee (R13), so the user can
   keep less than `min_amount_out` (R21; `src/processor.rs:427`). A post-fee check changes R13, R21
   and the minimum the swap server builds (open-source/trades-solana/quote-and-swap-api); the EVM
   router makes the same choice (open-source/router-evm/swap-routing).
4. Fee overflow charges nothing (`src/processor.rs:466-469`) and referral-share overflow pays the
   protocol everything (`:475`); with 50 bps only outputs above about 3.7 × 10^17 atomic units
   reach it. 128-bit arithmetic makes R18 true.
5. Is a 100% fee (`src/processor.rs:80`) allowed on purpose? A lower compiled cap changes R3.
6. Any output account not owned by Token-2022 is taken as SPL Token's (`src/processor.rs:541-543`),
   so with SPL Token named, an account owned by another program passes, and on a zero-fee
   deployment nothing later rejects it. Comparing the owner exactly makes R15 true.
7. Should the router enforce `amount_in` and intermediate balance changes, bind the hops to the
   output account, or whitelist hop programs (`src/processor.rs:336`, `:410`)? Any of them narrows
   R14; today a self-built client chooses what it is charged.
8. No second-generation program id is published in any repository or the docs, and nobody records
   whether it is deployed, initialised or who holds its admin. The first-generation and staging
   sources are absent; a swap-server test sends the dropped `update_config` (discriminator 3) to the
   staging deployment (`flow-trades-solana/tests/update_config_zero_fee.rs:43`). Where is that source?
9. Whoever holds a second-generation upgrade authority can ship code that moves any token account a
   later swap passes, under the payer's signature (R12); R6 names only "a deployer or cold key". A
   rule on who holds it (multisig, timelock) would tighten R6.
10. The landing page says the first-generation router was "audited by SigIntZero" (`index.html:373`),
    the publishing org, with no report; no test covers init front-running, PDA pre-funding,
    integrator removal, multi-hop or overflow. A report or such tests would show what the code meets.

## Decisions

- **2026-09-20** — The config has no update instruction (discriminator 3 retired for
  immutability); changing the fee means an upgrade or a new deployment. → R2
- **2026-09-20** — The program stays upgradeable and is never finalised; a retired deployment is
  closed to reclaim its rent. → R6
- **2026-09-20** — The second generation charges its fee with `TransferChecked` and an output-mint
  account, so Token-2022 mints with extensions can pay it. → R10, R17, R20
- **2026-09-20** — A zero fee is a valid configuration: nothing computed, protocol fee account
  unread. → R3, R16
- **2026-09-20** — One generic N-hop swap replaces the former multi-swap instruction
  (discriminator 1 retired). → R8

## Research
