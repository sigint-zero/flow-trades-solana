# Open-source — Trades EVM — High-Level Spec

**Repo:** `trueoriginlabs/flow-trades-evm`
**Owner:** aron
**Updated:** 2026-11-02

## Role and boundary

trades-evm is the self-hosted EVM swap binary and the swap core library it is built on: one process
serves every chain the core's chain table carries against the operator's own RPC, quotes
exact-input swaps from in-memory pool state, builds unsigned EIP-1559 transactions through
FlowRouterEvm, and streams the swaps in every block it follows. The core, `flow-trades-evm-core`,
is released by tag so that any program, managed's EVM daemon included, builds the same swaps. It
owns its chain table, per-chain pool registry and state, fee history, token decimals and native
price, all in the release or in process memory. It never signs, submits, approves on a user's behalf
or authenticates a caller (`open-source.H1`, `open-source.H13`). The picture is in
[README.md](README.md).

## Parts

| Spec | Owns | Rules |
|-|-|-|
| [swap-core](swap-core/SPEC.md) | The library: chain and venue tables with provenance, taxonomy, decoders, block-stamped pool state, exact quoting, the FlowRouterEvm builder, hot-path budgets | 35 |
| [quote-and-swap-api](quote-and-swap-api/SPEC.md) | Chains and configuration, quoting, building swaps through FlowRouterEvm, approvals, deadline, errors, health and metrics; what the core crate is and how it is released | 33 |
| [swap-stream](swap-stream/SPEC.md) | Following each chain in trace or logs mode, what counts as a swap, venue labels, decimals and USD value, subscribers | 16 |

## Data ownership

| Store | Data | Single writer | Readers |
|-|-|-|-|
| The core's release | Chain and venue rows with provenance | the verify tool, through a reviewed commit (`open-source/trades-evm/swap-core.R3`, `R4`) | every spec; any program that links the core |
| Process memory, per chain | Pool registry and pool state | the server's quote feed, from the stream's decoded events and one startup read (`open-source/trades-evm/quote-and-swap-api.R9`) | quote-and-swap-api |
| Process memory, per chain | Router config and fee history | quote-and-swap-api (`open-source/trades-evm/quote-and-swap-api.R24`, `R33`) | quote-and-swap-api |
| Process memory | Token decimals outside the chain table | swap-stream (`open-source/trades-evm/swap-stream.R8`) | swap-stream |
| Process memory | Native USD price | swap-stream (`open-source/trades-evm/swap-stream.R10`) | swap-stream |
| Process memory, per chain | Last block processed, swaps published | swap-stream (`open-source/trades-evm/swap-stream.R15`) | health, once wired (question 2) |
| CLI, environment, `config.toml` | Chains, endpoints, router overrides, modes | the operator | both server specs |

Nothing is persisted and nothing is written on chain; the user's wallet submits every transaction.

## Principles

H1. One process serves every enabled chain, each addressed by its slug and served from its own
endpoints, router address and stream; a chain is a row of the core's chain table, never code
(`open-source/trades-evm/quote-and-swap-api.R1`, `R2`, `R3`,
`open-source/trades-evm/swap-core.R1`, `open-source/trades-evm/swap-stream.R1`).

H2. Chain data comes only from the operator's RPC for that chain and from the core's verified
chain rows; the native USD price is the one outside source
(`open-source/trades-evm/quote-and-swap-api.R8`, `R9`, `R24`,
`open-source/trades-evm/swap-core.R3`, `open-source/trades-evm/swap-stream.R3`, `R5`, `R10`).

H3. Chain state is followed, never guessed: every pool state carries its block, a state past the
chain's state-age bound is absent, and no block from the first one followed onward is skipped
(`open-source/trades-evm/quote-and-swap-api.R8`, `open-source/trades-evm/swap-core.R10`, `R13`,
`open-source/trades-evm/swap-stream.R4`).

H4. Native currency and its wrapped token are one asset for pricing and two for settlement: a native
alias prices as the wrapped token, the quote carries which sides are native, and a swap sends value
or unwraps by those flags (`open-source/trades-evm/quote-and-swap-api.R6`, `R17`,
`open-source/trades-evm/swap-core.R19`, `R25`, `open-source/trades-evm/swap-stream.R10`).

H5. Every amount is exact and uses the token's real decimals: raw units in requests and
transactions, exact decimal strings in stream frames, exact integer maths in quotes
(`open-source/trades-evm/quote-and-swap-api.R5`, `open-source/trades-evm/swap-core.R14`,
`open-source/trades-evm/swap-stream.R7`, `R8`, `R9`).

H6. Configuration the binary cannot honour refuses startup: an unknown or endpoint-less listed
chain, an unparseable router address, an unknown streaming mode, a chain row without provenance
(`open-source/trades-evm/quote-and-swap-api.R2`, `R3`, `open-source/trades-evm/swap-core.R2`,
`R3`, `open-source/trades-evm/swap-stream.R2`).

H7. Health tells the truth per chain: whether it can quote, how far its quote state and its stream
have followed (`open-source/trades-evm/quote-and-swap-api.R28`,
`open-source/trades-evm/swap-stream.R15`).

H8. Every swap is built by the core's one builder as a FlowRouterEvm `swap`, and no path builds a
swap to a DEX router (`open-source/trades-evm/quote-and-swap-api.R18`, `R31`,
`open-source/trades-evm/swap-core.R25`, `R30`).

H9. One taxonomy names pools everywhere: quotes, venue labels and stream frames use the core's
families and venues, and a pool from an unlisted factory is `unknown:<factory>`
(`open-source/trades-evm/swap-core.R6`, `open-source/trades-evm/quote-and-swap-api.R29`,
`open-source/trades-evm/swap-stream.R16`).

## Build order and status

Built at `e5ff405`: the binary starts, serves the API and stream shapes, and streams swaps in trace
and logs modes. Every quote answers 404 because nothing fills the registry, and no core crate
exists. Release 0.1.0 carries eth, base, bsc, robinhood and arb; OP and Polygon follow in tier 2.
The builder and goldens wait on router-evm's typed router ABI, and the fork proof on its release
(`open-source` step 1). Next, in order:

| Step | What | Checkpoint |
|-|-|-|
| 1 | Split the core crate out of the server (`open-source/trades-evm/quote-and-swap-api.R30`, `R36`) | `crates/core` builds when copied alone with no HTTP, database, metrics or stream crate, and every server test passes unchanged |
| 2 | Chain tables for the five 0.1.0 chains, every address verified on chain, with detect-only Pancake Infinity decoders before bsc (`open-source/trades-evm/swap-core.R1`–`R5`) | each row loads with every address EIP-55 and its provenance, and the verify tool passes at a recorded block |
| 3 | Decoders and block-stamped pool state (`open-source/trades-evm/swap-core.R6`–`R13`) | a fake pair is refused, every layout decodes a recorded log, and a rewind restores the fork block's state |
| 4 | Exact quotes for every quoted family (`open-source/trades-evm/swap-core.R14`–`R24`) | each family's quote equals its recorded on-chain quoter at a pinned block, and the single-tick over-quote fails |
| 5 | The builder for FlowRouterEvm `swap`, approvals and router config (`open-source/trades-evm/swap-core.R25`–`R31`, `open-source/trades-evm/quote-and-swap-api.R33`) | calldata decodes with the router release's ABI; nonces, deadline, referrer and exact approvals are right |
| 6 | Goldens and the fork proof (`open-source/trades-evm/quote-and-swap-api.R35`) | goldens on all five chains pass byte for byte, and each golden's gross output on an anvil fork equals `amount_out` |
| 7 | The server on the core: `/quote` from fed state, `/swap` through the builder only, the direct path deleted, the stream on the core's decoders and table (`open-source/trades-evm/quote-and-swap-api.R9`, `R18`, `R28`, `open-source/trades-evm/swap-stream.R8`, `R16`) | a quote for a live pair on each chain returns a route; health shows quote readiness; WBTC and bsc USDT swaps scale correctly |
| 8 | Release 0.1.0, with criterion results (`open-source/trades-evm/quote-and-swap-api.R34`, `open-source/trades-evm/swap-core.R32`–`R35`) | the tag, changelog and goldens manifest exist, and every hot path is within its ceiling |
| 9 | Tier 2: op and polygon rows | each row verified and its goldens recorded, as steps 2 and 6 |

## Open questions

1. H3: the stream drops failed traces and full-queue heads (`open-source/trades-evm/swap-stream` OQ
   2), so the quote state fed from it can miss a block's events.
2. H6, H7: an unknown streaming mode is silently accepted, a logs subscription that ends is never
   restarted, and stream statistics never reach health (`open-source/trades-evm/swap-stream` OQ 3,
   4).

## Decisions

- **2026-11-02** — The owner adopted the EVM swap core: trades-evm becomes a library and a server,
  chains are verified rows, every swap goes through FlowRouterEvm, and quotes and the stream share
  one taxonomy. → H1, H2, H3, H6, H8, H9
- **2026-05-23** — UI amounts are decimal strings, not floats, so large-supply tokens keep full
  precision. → H5
- **2026-05-21** — Routes are scoped by chain in the path, one process serving every enabled chain.
  → H1
