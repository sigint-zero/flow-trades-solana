# Flow — High-Level Spec

**Repo:** `trueoriginlabs/flow-backend-v2-solana`, `trueoriginlabs/flow-trading-fe-v2`, `trueoriginlabs/solana-lite-client`, `sigint-zero/flow-trades-solana`, `sigint-zero/flow-router-solana`, `trueoriginlabs/flow-trades-evm`, `trueoriginlabs/flow-router-evm`, `sigint-zero/flow-trades.github.io`
**Owner:** aron
**Updated:** 2026-11-02 · verified against the commits each product's high-level spec names

## Role and boundary

Flow is DEX trading on Solana and EVM chains: it follows every swap on chain, quotes and prices
tokens, and builds swaps that a Flow router wraps, charging the protocol fee and enforcing the
user's floor. It ships as two products that share a purpose, the on-chain routers, one Solana swap
core library and one EVM swap core library, but no running service and no data. Managed holds its
users' keys and signs for them; open-source holds no key and hands unsigned transactions to an
integrator's users. This file binds what both must hold; each product's high-level spec binds the
rest. The picture is in [README.md](README.md).

## Parts

| Part | Owns | Code | Rules |
|-|-|-|-|
| [managed](managed/) | The custodial service: the gateway, the Solana and EVM daemons, the shared order model, the Telegram bot, the web app, the data plane and observability | `flow-backend-v2-solana`, `flow-trading-fe-v2`, `solana-lite-client` | 770 in force across 33 specs (2 more retired) |
| [open-source](open-source/) | The self-hosted Solana and EVM swap servers, the EVM swap core library, and the two on-chain routers every product's swaps pass through | `flow-trades-solana`, `flow-router-solana`, `flow-trades-evm`, `flow-router-evm` | 240 in force across 8 specs |

The routers are open-source components (`open-source/router-solana/swap-routing`,
`open-source/router-evm/swap-routing`); managed builds swaps for them and cites them, and owns no
router state. So is the EVM swap core (`open-source/trades-evm/swap-core`); managed carries a copy of
its release (H11).

## Data ownership

| Store | Single writer | Readers |
|-|-|-|
| router-solana config account, per deployment | its deploying authority, once (`open-source/router-solana/swap-routing.R2`, `R4`); today any signer can write it first (question 5) | the program; every client that builds for it |
| router-solana integrator accounts | the deployment's admin (`open-source/router-solana/swap-routing.R7`) | the program |
| router-evm fee terms, treasury, wrapped native and PoolManager | the constructor, once (`open-source/router-evm/swap-routing.R56`) | the contract |
| router-evm integrator whitelist and admin | the admin; the admin role moves only by a two-step handover (`open-source/router-evm/swap-routing.R55`) | the contract |
| Fee shares in treasury and integrator accounts | the router, inside the swap's own transaction | the treasury and integrators |
| Custodial keys and every managed store | managed components (`managed/HIGH-LEVEL-SPEC.md`) | managed components |
| Self-hosted pool state, SQLite and files | the integrator's binary (`open-source/HIGH-LEVEL-SPEC.md`) | that binary |

No store is written by both products, and no data passes between them except through the chain.

## Principles

H1. The protocol fee is charged on chain by the Flow router of the swap's chain, at the rate, split
and treasury held in that router's own state. No off-chain component sets, adds to or deducts it
(`open-source/router-solana/swap-routing.R2`, `R17`, `open-source/router-evm/swap-routing.R56`,
`R16`, `managed/sol-daemon/swap-execution.R10`, `managed/evm-daemon/swap-execution.R18`,
`open-source/trades-solana/quote-and-swap-api.R24`).

H2. Every swap either product builds passes through its chain's Flow router: router-solana on
Solana, router-evm on EVM chains (`managed/sol-daemon/swap-execution.R10`,
`open-source/trades-solana/quote-and-swap-api.R22`, `managed/evm-daemon/swap-execution.R18`,
`open-source/trades-evm/quote-and-swap-api.R18`).

H3. A quote's floor is enforced on chain and bounds what the user receives after the router's fee.
Every swap a product signs or builds carries a non-zero minimum on its final output, which the
router enforces: router-evm against the net output after its fee, router-solana against the gross
output before its fee, to which the product adds the fee so the user's slippage bounds what they
receive after it. An off-chain check is defence in depth, never the protection
(`open-source/router-solana/swap-routing.R13`, `open-source/router-evm/swap-routing.R53`,
`managed/sol-daemon/swap-execution.R8`, `R34`, `managed/evm-daemon/swap-execution.R20`,
`open-source/trades-solana/quote-and-swap-api.R9`, `R20`, `open-source/trades-evm/swap-core.R20`,
`R31`).

H4. Every swap is exact-input: the user names what they spend in the input token's atomic units, and
the floor bounds what they receive (`open-source/trades-solana/quote-and-swap-api.R7`,
`open-source/trades-evm/quote-and-swap-api.R12`, `managed/sol-daemon/orders-and-triggers.R4`,
`managed/trading-core/order-model.R35`).

H5. A key stays with whoever owns the funds. Open-source never holds, requests or uses a private key
and returns unsigned transactions; managed decrypts a custodial key only to sign a swap its user
asked for (`open-source/trades-solana/quote-and-swap-api.R4`,
`open-source/trades-evm/quote-and-swap-api.R14`, `managed/sol-daemon/wallets-and-auth.R4`, `R5`,
`managed/evm-daemon/swap-execution.R62`).

H6. A router holds nothing and moves only the signer's own funds in the swap it is routing: it signs
for nothing, spends no allowance another account granted it, and keeps no balance between
transactions (`open-source/router-solana/swap-routing.R12`,
`open-source/router-evm/swap-routing.R42`, `R27`, `R28`, `managed/evm-daemon/swap-execution.R30`,
`R32`, `R33`).

H7. Defects fail loud. A value a product cannot compute, read or trust is refused or reported, never
sent or recorded as zero, empty, a default or a success (`managed/sol-daemon/swap-execution.R8`,
`R20`, `R23`, `managed/evm-daemon/swap-execution.R26`, `R29`, `R56`,
`managed/data-plane/serving.R22`, `R24`, `open-source/trades-evm/quote-and-swap-api.R3`,
`open-source/trades-evm/swap-stream.R4`, `open-source/trades-solana/swap-stream.R13`).

H8. No product assumes the other runs. They meet only on chain, at the routers and in public chain
data, and in the swap core libraries one carries as copies of the other's releases; neither's
running code calls the other's, and where both touch one thing each cites the other
(`managed/data-plane/serving.R27`, `R29`, README rule 42).

H9. Amounts that settle are exact integers in atomic units, scaled by each token's real decimals;
floating-point values are for display and never settle anything
(`managed/sol-daemon/swap-execution.R23`, `R34`, `managed/evm-daemon/swap-execution.R56`, `R58`,
`open-source/trades-solana/swap-stream.R9`, `open-source/trades-evm/swap-stream.R7`, `R8`).

H10. Both products quote, route and build Solana swaps with one swap core,
open-source/trades-solana's library: the same venues, decoders, curve maths, route search, executors
and router wrap. Managed carries an unmodified copy of a tagged release, and neither runs the
other's binaries (`managed/sol-daemon/swap-execution.R29`, `R31`,
`open-source/trades-solana/quote-and-swap-api.R42`, `R43`, `R47`).

H11. Both products quote, route and build EVM swaps with one swap core, open-source/trades-evm's
library: the same chain and venue tables, decoders, swap maths, route search and router encoding.
Managed carries an unmodified copy of a tagged release, and neither runs the other's binaries
(`managed/evm-daemon/swap-execution.R6`, `R8`, `open-source/trades-evm/quote-and-swap-api.R30`,
`R31`, `R35`, `open-source/trades-evm/swap-core.R1`, `R7`, `R14`, `R25`).

## Build order and status

Built: the Solana daemon, EVM daemon and web app, verified at `flow-backend-v2-solana@a0561fe`;
nothing managed runs with real funds, and the EVM daemon only simulates. The data plane replays on
agave 4.1.2 crates and is being moved to the 4.3.0 that mainnet runs. trades-solana builds and
quotes router-wrapped swaps; trades-evm builds but cannot quote. router-solana's first generation is
deployed and immutable; router-evm's first version, `7bd82f3`, is the base of the typed router, its
version of record, which no chain runs yet. The EVM parity program runs waves 1 and 2 first (steps
1, 6, 8 to 11), then wave 3; every first live swap waits on the owner's go.

| Step | What | State | Checkpoint |
|-|-|-|-|
| 1 | router-evm v2: the typed router built on `7bd82f3`, the drain closed, rehearsed on each chain, released | wave 1; blocks every router-evm deployment and every managed EVM allowance | the drain suite passes against the typed router's release build, and each chain's anvil-fork rehearsal passes before its deployment (`open-source/router-evm/swap-routing.R34`, `R61`, `R64`) |
| 2 | Second-generation router-solana: gated init, deployment recorded | open | a non-authority `initialize_config` is refused on a test deployment, and the program id and admin are in `open-source/router-solana/swap-routing` |
| 3 | trades-solana refuses floors and outputs the router cannot honour, and floors net of the fee | next | `/swap` answers 400 for a zero `minimum_out`, a mismatched `output_token` and a transfer-fee output on the legacy router (`open-source/trades-solana/quote-and-swap-api.R9`, `R20`, `R28`) |
| 4 | Managed Solana money path made safe for real funds | wave 1 | `managed/HIGH-LEVEL-SPEC.md` steps 1 to 4; gates, net floor, router wrap and settle-by-signature hold (`managed/sol-daemon/swap-execution.R1`, `R2`, `R8`, `R10`, `R17`, `R34`) |
| 5 | Data plane on agave 4.3.0, then epoch rewards | in progress | replay on 4.3.0 matches mainnet bank hashes, then a run crosses an epoch boundary with no miss (`managed/data-plane/replay-and-verification`, research 2026-10-03, open) |
| 6 | The EVM swap core: trades-evm becomes a library and a server, 0.1.0 on eth, base, bsc, robinhood and arb | wave 1 | trades-evm build order steps 1 to 8; goldens on five chains equal their fork output (`open-source/trades-evm/quote-and-swap-api.R35`) |
| 7 | One Solana swap core: trades-solana's quoter, route search, executors and router wrap become a library, and the Solana daemon builds every swap with it | built: `flow-trades-solana` v0.5.0, `flow-backend-v2-solana@c6f7e52` | the daemon's build of a recorded quote is byte-identical to trades-solana's `/swap` for it, and the daemon has no swap builder of its own (`managed/sol-daemon/swap-execution` research 2026-10-19-shared-swap-core, `open-source/trades-solana/quote-and-swap-api` research 2026-10-19-swap-core-library) |
| 8 | Managed EVM at parity on Tier 1: the vendored EVM core, chains as data, execution on forks behind the gate (`managed/HIGH-LEVEL-SPEC.md` step 6) | wave 2; Tier 2 in wave 3 | an order created through the gateway on an anvil fork of each Tier 1 chain is signed, sent, settled by nonce and booked (`managed/evm-daemon/swap-execution.R1`, `R6`, `R52`, `R57`) |
| 9 | The gateway and the one Telegram bot in front of both daemons (`managed/HIGH-LEVEL-SPEC.md` steps 8, 9) | waves 1 to 3 | the web app's recorded calls replay through the gateway, and the bot's flow map passes on Solana and two EVM chains (`managed/gateway/http-api.R1`, `managed/telegram-bot/trading-flows.R1`) |
| 10 | One copy of the order maths in trading-core (`managed/HIGH-LEVEL-SPEC.md` step 7) | wave 1 | both daemons' status writes use the one transition table (`managed/trading-core/order-model.R22`) |
| 11 | Every managed process measured and held to budget (`managed/HIGH-LEVEL-SPEC.md` step 10) | waves 1 to 3 | the merge tier fails a change that pushes a route past its latency, CPU or memory budget (`managed/observability/runtime-metrics.R19`) |

## Open questions

1. H1, H2: router-evm's version of record is the typed router built on `flow-router-evm@7bd82f3`,
   which neither exists nor is deployed yet (`open-source/router-evm/swap-routing` OQ 1); the Solana
   daemon's deployment of record is a configuration the owner has not named
   (`managed/sol-daemon/swap-execution` OQ 1).
2. H6: the router-evm drain is closed by the typed router's rules
   (`open-source/router-evm/swap-routing.R27`, `R35`–`R48`), and the gap stays until that router is
   built (`open-source/router-evm/swap-routing` OQ 1); router-solana's config can be seized or
   bricked by the first caller (`open-source/router-solana/swap-routing` OQ 1, 2).
3. H3: neither Solana builder yet adds the router fee to the floor it hands router-solana
   (`managed/sol-daemon/swap-execution` OQ 13, `open-source/trades-solana/quote-and-swap-api` OQ
   13).
4. H7: both open-source servers report healthy whatever their state, and trades-evm ignores a bad
   streaming mode (`open-source/trades-solana/quote-and-swap-api` OQ 11,
   `open-source/trades-evm/quote-and-swap-api` OQ 1, `open-source/trades-evm/swap-stream` OQ 3, 4).
5. H9: Solana fills default to 9 decimals and the EVM stream reads no decimals past its seed list
   (`managed/sol-daemon/swap-execution` OQ 7, `open-source/trades-evm/swap-stream` OQ 1).
6. H8: the router specs' boundaries state what managed does (`open-source/router-evm/swap-routing`,
   `open-source/router-solana/swap-routing`), and `managed/data-plane/serving.R29` states what
   trades-solana assumes. Each should cite the other's rule instead of describing it.

## Decisions

- **2026-11-02** — Owner: the floor bounds what the user receives after the router's fee on both
  chains; router-evm v2 checks it after its fee, and a Solana builder adds the fee to the minimum it
  hands the gross-checking router-solana. → H3
- **2026-11-02** — Every EVM swap either product builds passes through router-evm, as on Solana;
  trades-evm's direct path is deleted. → H2
- **2026-11-02** — The owner adopted one EVM swap core for both products, open-source/trades-evm's
  library, carried by managed as an unmodified copy of a tagged release. → H8, H11
- **2026-11-02** — The router-evm drain fix is built on `flow-router-evm@7bd82f3` as a typed-route
  router, v2, which becomes the router of record. → H1, H6
- **2026-10-19** — The owner adopted one Solana swap core for both products: the role now says they
  share it, and H10 binds both to its venues, executors, route search and router wrap. → H10
- **2026-10-19** — Owner direction: managed and open-source quote, route and build Solana swaps
  with one swap core, trades-solana's library, synced to the same routers, executors and route
  search; managed links it and never runs an open-source binary. Rules wait on the two research
  files of step 7.
- **2026-10-03** — The codex specifies the two products side by side and never mixed: neither spec
  describes the other's behaviour and neither assumes the other runs. → H8
- **2026-07-22** — Every managed EVM swap goes through FlowRouterEvm, so both chains' managed swaps
  meet the routers open-source builds for. → H2
- **2026-07-21** — Managed Solana swaps route through the Flow router, which checks one floor on the
  final output, and the floor is never zero. → H2, H3
- **2026-05-22** — The EVM router checks the floor on the gross, pre-fee output, matching the Solana
  router, so a caller builds the floor the same way on both chains. → H3
- **2026-05-22** — An open-source EVM swap takes the fee router only when its caller asks. → H2
- **2026-05-21** — The open-source EVM server returns unsigned transactions only and never holds a
  key, like its Solana sibling. → H5
