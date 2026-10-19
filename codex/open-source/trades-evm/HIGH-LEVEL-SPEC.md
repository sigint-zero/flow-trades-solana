# Open-source — Trades EVM — High-Level Spec

**Repo:** `trueoriginlabs/flow-trades-evm`
**Owner:** aron
**Updated:** 2026-10-03 · verified against `flow-trades-evm@e5ff405`

## Role and boundary

trades-evm is the self-hosted EVM swap binary: one process that serves up to six chains against the
operator's own RPC, quotes exact-input swaps from in-memory pool state, builds unsigned EIP-1559
transactions to a DEX router or, on the fee path, to router-evm, and streams the swaps in every
block it follows. It owns its per-chain pool registry and state, fee history, token decimals and
native price, all in process memory. It never signs, submits, approves on a user's behalf or
authenticates a caller (`open-source.H1`, `open-source.H13`). Every open-source principle binds it;
it is a product but not a priority. The picture is in [README.md](README.md).

## Parts

| Spec | Owns | Rules |
|-|-|-|
| [quote-and-swap-api](quote-and-swap-api/SPEC.md) | Chains and configuration, quoting, building swaps on the fee and direct paths, approvals, errors, health and metrics | 29 |
| [swap-stream](swap-stream/SPEC.md) | Following each chain in trace or logs mode, what counts as a swap, decimals and USD value, subscribers | 15 |

## Data ownership

| Store | Data | Single writer | Readers |
|-|-|-|-|
| Process memory, per chain | Pool registry and pool state | none today (question 1); quote-and-swap-api's fetcher by `open-source/trades-evm/quote-and-swap-api.R9` | quote-and-swap-api |
| Process memory, per chain | Fee history | quote-and-swap-api (`open-source/trades-evm/quote-and-swap-api.R24`) | quote-and-swap-api |
| Process memory | Token decimals | swap-stream (`open-source/trades-evm/swap-stream.R8`) | swap-stream |
| Process memory | Native USD price | swap-stream (`open-source/trades-evm/swap-stream.R10`) | swap-stream |
| Process memory, per chain | Last block processed, swaps published | swap-stream (`open-source/trades-evm/swap-stream.R15`) | health, once wired (question 5) |
| CLI, environment, `config.toml` | Chains, endpoints, routers, modes | the operator | both specs |

Nothing is persisted and nothing is written on chain; the user's wallet submits every transaction.

## Principles

H1. One process serves every enabled chain, each addressed by its slug and served from its own
endpoints, router address and stream (`open-source/trades-evm/quote-and-swap-api.R1`, `R2`, `R3`,
`open-source/trades-evm/swap-stream.R1`).

H2. Chain data comes only from the operator's RPC for that chain; the native USD price is the one
outside source (`open-source/trades-evm/quote-and-swap-api.R8`, `R9`, `R24`,
`open-source/trades-evm/swap-stream.R3`, `R5`, `R10`).

H3. Chain state is followed, never guessed: a pool's state older than 2 s is absent, and no block
from the first one followed onward is skipped (`open-source/trades-evm/quote-and-swap-api.R8`,
`open-source/trades-evm/swap-stream.R4`).

H4. Native currency and its wrapped token are one asset for pricing and two for settlement: a native
alias prices as the wrapped token, the quote carries which sides are native, and a swap sends value
or unwraps by those flags (`open-source/trades-evm/quote-and-swap-api.R6`, `R17`,
`open-source/trades-evm/swap-stream.R10`).

H5. Every amount is exact and uses the token's real decimals: raw units in requests and
transactions, exact decimal strings in stream frames
(`open-source/trades-evm/quote-and-swap-api.R5`, `open-source/trades-evm/swap-stream.R7`, `R8`,
`R9`).

H6. Configuration the binary cannot honour refuses startup: an unknown or endpoint-less listed
chain, an unparseable router address, an unknown streaming mode
(`open-source/trades-evm/quote-and-swap-api.R2`, `R3`, `open-source/trades-evm/swap-stream.R2`).

H7. Health tells the truth per chain: whether it can quote, and how far its stream has followed
(`open-source/trades-evm/quote-and-swap-api.R28`, `open-source/trades-evm/swap-stream.R15`).

## Build order and status

Built at `e5ff405`: the binary starts, serves the API and stream shapes, and streams swaps in trace
and logs modes. Every quote answers 404 because nothing fills the registry, so `/swap` builds only
from quotes made elsewhere. The owner ranks it below every other component (2026-10-03). Next, in
order, when it is picked up:

| Step | What | Checkpoint |
|-|-|-|
| 1 | Fill the registry and pool state from the chain (`open-source/trades-evm/quote-and-swap-api.R9`, `R10`) | a quote for a pair with live liquidity on `eth` returns a route whose output matches an on-chain quote of the same pool |
| 2 | Correct the fee and direct paths: token order, native flags, the quoted pool and fee tier, real router ABIs (`open-source/trades-evm/quote-and-swap-api.R6`, `R17`, `R19`, `R21`, `R22`) | a token1-input fee-path swap and a wrapped-input direct swap both succeed on a mainnet fork; the fee path also waits on `open-source` step 1 |
| 3 | Stream correctness: decimals read on a miss, BSC seeds, no dropped block (`open-source/trades-evm/swap-stream.R4`, `R8`, `R9`) | WBTC and BSC USDT swaps scale correctly, and an hour of streaming with injected trace failures has no gap |
| 4 | Honest startup and health (`open-source/trades-evm/quote-and-swap-api.R3`, `R28`, `open-source/trades-evm/swap-stream.R2`, `R15`) | a bad router address or mode refuses startup; health shows quote readiness and the stream's last block |

## Open questions

1. H3: nothing fills the registry, so every quote is a 404, and the stream drops failed traces and
   full-queue heads (`open-source/trades-evm/quote-and-swap-api` OQ 1, `swap-stream` OQ 3). Feeding
   the registry from the stream would make swap-stream a second writer of quoting state.
2. H4: the quote drops its native flags, so the direct path treats wrapped input as ETH and the fee
   path never sees the sentinel (`open-source/trades-evm/quote-and-swap-api` OQ 5).
3. H5: no decimals are read past the seed list and BSC stables are seeded as 6
   (`open-source/trades-evm/swap-stream` OQ 1, 2).
4. H6: an unparseable router address and an unknown mode are silently accepted, and a logs
   subscription that ends is never restarted (`open-source/trades-evm/quote-and-swap-api` OQ 7,
   `open-source/trades-evm/swap-stream` OQ 4).
5. H7: health is always `ok`, and stream statistics never reach it
   (`open-source/trades-evm/quote-and-swap-api` OQ 10, `open-source/trades-evm/swap-stream` OQ 6).
6. Quote labels are `<slug>:<Label>` (`open-source/trades-evm/quote-and-swap-api.R29`) while the
   stream labels every fork `UNISWAP_V2` or `UNISWAP_V3` (`open-source/trades-evm/swap-stream` OQ
   5). One vocabulary, as trades-solana has, would add a principle here.

## Decisions

- **2026-05-23** — UI amounts are decimal strings, not floats, so large-supply tokens keep full
  precision. → H5
- **2026-05-21** — Routes are scoped by chain in the path, one process serving every enabled chain.
  → H1
