# Open-source — Trades EVM — Swap stream

**Repo:** `trueoriginlabs/flow-trades-evm`
**Owner:** aron
**Updated:** 2026-11-02

## What it is

The live swap feed of the self-hosted EVM binary: for each enabled chain it follows new blocks,
finds every DEX swap in them, prices it in native and US dollars where it can, and broadcasts it
to websocket subscribers at `/v1/{chain}/swap-stream`. It serves integrators who want a confirmed
swap tape from their own RPC. It runs in the same process as
open-source/trades-evm/quote-and-swap-api and decodes and labels with
open-source/trades-evm/swap-core.

## Business rules

### Following the chain

R1. The stream runs for every enabled chain while `SWAP_STREAM_ENABLED` is true (the default), and
publishes every DEX swap in every block it follows.

R2. `STREAMING_MODE` picks one of three modes: `ws-heads` (the default: new heads over websocket,
polling instead when the chain has no websocket endpoint or the websocket fails), `polling` and
`logs`. A value that names no mode refuses startup.

R3. In the two trace modes every block is traced with `debug_traceBlockByNumber` and the call
tracer, so the endpoint must be a tracing node; up to `BLOCK_TRACE_CONCURRENCY` (default 8) blocks
are traced at once, and polling checks the head every `BLOCK_READ_DELAY_MS` (default 200).

R4. No block from the first one followed onward is skipped: a failed trace is retried until it
succeeds, and a tracer that falls behind holds blocks back rather than dropping them.

R5. `logs` mode subscribes over websocket to the V2 and V3 swap events of any address; on a chain
with no websocket endpoint it falls back to polling with tracing.

### What is a swap

R6. A swap is a V2, V3 or V4 swap call, a Curve stable or crypto exchange, or a Balancer V2 Vault
swap found in the block's call traces; in `logs` mode, a V2 or V3 swap event.

R7. Each swap frame carries chain, transaction hash (`signature`), block number, position, the
user (the transaction's sender in trace modes), DEX label, pool, and input and output as address,
raw amount, decimals and UI amount as an exact decimal string, plus the rate both ways (output per input and its
inverse) and, when known, the output token's USD price and the trade's USD amount.

R8. Every token's UI amount uses that token's real decimals: a bridge token's come from the core's
chain table (open-source/trades-evm/swap-core.R1), and any other token's `decimals()` is read on
chain before its first use and cached.

R9. No token's amount is scaled by a default number of decimals.

R10. USD value comes from a stablecoin side valued at exactly 1 dollar, else from a wrapped-native
side valued at the native price from Binance, else DexScreener, refreshed every `NATIVE_PRICE_REFRESH_SECS` (default
10). A swap with neither has no USD value.

### Subscribers

R11. A subscriber may send one subscribe frame within 3 s with a filter on DEX labels, token
(`mint`, matching either side), pool and minimum USD amount; after that the filter matches
everything. A frame with unknown fields or the wrong type gets an error frame and the socket closes.

R12. A minimum-USD filter drops swaps that have no USD value.

R13. Swaps reach subscribers through a broadcast buffer of `SWAP_STREAM_BUFFER_SIZE` (default
8,192). A subscriber that falls behind is told how many swaps it missed in a `lagged` frame and
never slows the chain follower. Every subscriber gets a ping every 30 s.

R14. On a chain with the stream disabled, a subscriber gets an error frame and the socket closes.

R15. Health reports, per chain, the last block the stream processed and the swaps it published.

### Labels

R16. The stream decodes pool events with the core's decoders (open-source/trades-evm/swap-core.R7)
and labels each swap with the venue the core's chain table attributes its pool's factory to, else
`unknown:<factory>`.

## Boundaries

| Direction | What | Other end |
|-|-|-|
| in | New heads, block traces, swap logs, `decimals()`, `token0()` and `token1()` reads | The operator's HTTP and websocket RPC |
| uses | Decoders, venue attribution and bridge-token decimals (R8, R16) | open-source/trades-evm/swap-core |
| out | Decoded pool events, which fill the quote state | open-source/trades-evm/quote-and-swap-api (R9 there) |
| in | Native token USD price | Binance public ticker; DexScreener as fallback |
| out | `subscribed`, `swap`, `lagged`, `ping` and `error` frames | Websocket subscribers |
| peer | The same stream on Solana | open-source/trades-solana/swap-stream |

## Edge cases

| Condition | Behaviour |
|-|-|
| Websocket heads fail in `ws-heads` mode | Polling takes over for the rest of the process life (R2) |
| `ws-heads` on a chain with no websocket endpoint | Polls from the start (R2) |
| A reorg re-announces a height in `ws-heads` mode | The new block is traced too, so both branches' swaps publish (R1) |
| Binance unreachable | DexScreener supplies the native price (R10); how long a last price may be kept is open |
| A chain's HTTP endpoint is not a valid URL | Its stream is disabled with a warning; subscribers get pings and nothing else (R1) |
| First swap event from an unseen pool in `logs` mode | Dropped while the pool's tokens are read; later events publish (R5) |
| Blocks traced concurrently finish out of order | Swaps may be published out of block order (R3) |
| A followed block is later reorged out | Its swaps are not retracted (R1) |
| A swap with no stablecoin or wrapped-native side | Published with no USD value (R10) |
| A contract that is not a real DEX pool but has a swap selector or event | Published as a swap of that family, labelled `unknown:<factory>` (R6, R16) |
| A token whose `decimals()` read fails | Not scaled by a default (R9) |
| Trace mode | Block time and position are 0 (R7) |
| `logs` mode | User is the zero address; position is the log index (R7) |

## Open questions

1. `flow-trades-evm@e5ff405` predates R8, R9 and R16 as written on 2026-11-02: `lookup_decimals`
   caches 18 before reading (`src/stream/mod.rs:298`), so no token past the seeds is ever read; BSC
   USDT and USDC are seeded as 6 though they have 18 decimals; and every fork is labelled
   `UNISWAP_V2` or `UNISWAP_V3`. The trades-evm build order moves the stream onto the core.
2. A failed trace is logged and the block dropped (`src/stream/block_tracer.rs:173`), a full block
   queue drops heads (`src/stream/block_subscriber.rs:130`, `:160-162`), and polling, including
   after a websocket failure, starts at the current head (`:158`), breaking R1 and R4.
3. An unknown `STREAMING_MODE` silently becomes the default (`src/main.rs:92`); `logs` mode without
   a websocket logs a fallback but starts no task (`src/stream/mod.rs:403-409`), and a logs
   subscription that ends is never restarted (`:410-419`), so the chain's stream is silently dead,
   breaking R1, R2 and R5.
4. Stream statistics never reach health (`src/main.rs:140-153`), breaking R15, and the swap count
   adds the number of subscribers each swap reached, not swaps (`src/stream/mod.rs:98`, `:392-394`).
5. Polygon's native price uses the `MATICUSDT` ticker (`src/enrichment/price.rs:28`), which Binance
   may have retired for POL; not checked live. If dead, Polygon swaps have no native USD value.
6. Only Binance is ever called (`src/enrichment/price.rs:103`), breaking R10's fallback, and the
   native price has no age limit or sanity range though its refresh time is recorded (`:51`); the
   Solana sibling requires both. Whether a stale price nulls the USD fields adds a rule beside R10.

## Decisions

- **2026-11-02** — The stream decodes and labels with the swap core's decoders and chain table, so
  quotes and the stream share one venue vocabulary and bridge-token decimals come from verified
  rows. → R8, R9, R16

- **2026-05-23** — UI amounts are decimal strings, not floats, matching the Solana sibling, so
  large-supply tokens keep full precision. → R7
- **2026-05-23** — The subscribe filter rejects unknown fields, matching the Solana sibling, so a
  mistyped key fails loudly instead of disabling the filter. → R11
- **2026-05-22** — New heads arrive over websocket by default instead of polling, to cut latency,
  with a logs-only mode that needs no tracing; polling remains the fallback. → R2, R5

## Research
