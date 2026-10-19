# Open-source — Trades Solana — Swap stream

**Repo:** `sigint-zero/flow-trades-solana`
**Owner:** aron
**Updated:** 2026-10-03 · verified against `flow-trades-solana@de3e09c`

## What it is

`WS /swap-stream` broadcasts every confirmed swap on the venues the server tracks, as it parses
them off the ingested blocks, with both legs, a native price and, where a reference exists, a USD
value. It serves integrators who want a live trade feed (charts, alerts, copy logic) from their own
node instead of a third-party indexer. Blocks come from open-source/trades-solana/pool-state; the
SOL/USD price that values trades is kept here.

## Business rules

### Source and parsing

R1. The stream is on by default (`SWAP_STREAM_ENABLED`). When it is off, neither the parser nor
the SOL/USD refresh runs, no pool fee is observed (R6), and a connecting client receives
`{"type":"error","error":"swap stream is disabled on this server"}` and is closed.

R2. Every successful transaction in every block the ingest lane delivers (Geyser when configured,
else RPC `blockSubscribe`, both at confirmed commitment) is parsed; each recognised swap instruction
of a tracked venue, top-level or inner, yields at most one swap per signature and pool.

R3. A swap's legs come from the pool's own vault balance changes: token accounts owned by the pool,
or by an authority among the instruction's accounts, never the fee payer, with exactly one vault
gaining and one losing, on different mints. A bonding curve's native-SOL leg is the pool account's
lamport change. A routed transaction therefore yields one swap per pool, each with its real legs.

R4. When a pool's vaults cannot be identified, the legs are the fee payer's net change per mint
(most negative is the input, most positive the output, SOL net of the transaction fee), used at
most once per transaction. OnChain Labs DEX V2 trades are always streamed this way, under the
program id as the pool.

R5. A swap whose vault legs can be read is emitted whoever paid the transaction fee, including a
fee payer whose only balance change is the fee.

R6. Each constant-product swap whose vault legs are read records the fee the trader paid that
pool, rounded up and never understated, which the quoter prefers to its venue fee tables while it
is fresh (open-source/trades-solana/pool-state).

### Message

R7. A swap frame is `{"type":"swap"}` with `signature`, `slot`, `block_time` (null when the block
has none), `dex`, `pool`, `user` (the fee payer), `input` and `output`, and `price_native`,
`price_native_inverted`, `price_usd` and `amount_usd` (each null when not computable). `dex` is the
venue's label as `/program-id-to-label` gives it (open-source/trades-solana/quote-and-swap-api).

R8. `slot` is the slot the block was produced in.

R9. Each leg carries `mint`, `amount` (atomic units as a string), `decimals` and `ui_amount`.
`ui_amount`, the prices and `amount_usd` are decimal strings for display, computed in floating
point, never amounts to settle on.

R10. `price_native` is output units per input unit and `price_native_inverted` its inverse.

R11. The trade's USD value is the input when it is USDC, USDT or PYUSD ($1) or SOL (times the
SOL/USD price), else the output by the same rule; when neither side qualifies, both USD fields are
null. `amount_usd` is that value, and `price_usd` is `amount_usd` divided by the output amount:
USD per output unit.

### SOL/USD price

R12. The SOL/USD price is fetched from Binance, else DexScreener, at startup and every
`SOL_PRICE_REFRESH_SECS` (default 10), off the parsing path, and a value is accepted only strictly
between 1 and 100,000. No lookup happens per swap; a failed refresh keeps the last accepted value.

R13. A SOL/USD price not refreshed within a bound is not used, and the USD fields it would have
valued are null.

### Delivery

R14. A client may send one first frame
`{"type":"subscribe","filter":{"dex":[labels],"mint","pool","min_amount_usd"}}` within 5 s; with
none, it receives everything. A first text frame that is not a valid subscribe or pong, an unknown
filter field included, is an error that closes the connection. The filter is fixed for the
connection, its conditions all apply, `mint` matches either leg, and `min_amount_usd` drops swaps
with no USD value.

R15. The server sends `{"type":"subscribed"}` once, then only swaps parsed after that moment;
there is no history and no replay.

R16. Swaps go out in the order the server parses blocks, within a block in transaction order. Blocks are confirmed, not finalized: a swap is never retracted, and blocks the
ingest lane missed are never streamed.

R17. The parser never waits for a subscriber. Swaps pass through one broadcast buffer of
`SWAP_STREAM_BUFFER_SIZE` (default 8,192); a subscriber that falls behind loses the oldest swaps
and receives `{"type":"lagged","skipped":N}`, and its connection stays open.

R18. The server sends `{"type":"ping"}` every 30 s. Clients need not answer, and the server closes
a connection only when the client closes it or the socket fails.

## Boundaries

| Direction | What | Other end |
|-|-|-|
| in | Each ingested block (Geyser or RPC lane) | open-source/trades-solana/pool-state |
| in | SOL/USD ticker | Binance, then DexScreener |
| out | Observed per-pool fees | open-source/trades-solana/pool-state |
| in | Optional subscribe frame | stream clients, unauthenticated |
| out | `subscribed`, `swap`, `lagged`, `ping`, `error` frames | stream clients |
| out | Venue labels shared with `/program-id-to-label` | open-source/trades-solana/quote-and-swap-api |

## Edge cases

| Condition | Behaviour |
|-|-|
| Stream disabled | Error frame, then close; quotes lose observed fees (R1) |
| No Geyser and `BLOCK_SCAN_ENABLED=false` | No ingest lane: clients subscribe and receive only pings (R2) |
| No subscribe frame within 5 s | Everything streamed (R14) |
| First frame is a WebSocket ping or binary | Window ends; everything streamed, no later filter (R14) |
| Filter with an unknown field | Error frame, then close (R14) |
| Failed transaction | Skipped (R2) |
| Aggregator route through two pools | Two swaps, each with its own legs (R3) |
| Route where one pool's vaults are unreadable | That pool streams the fee payer's whole-route legs (R4) |
| Routed swap through a pool whose venue takes fees outside the vault | Must not understate its fee; today records only what reached the vault (R6) |
| Relayer or sponsor pays only the fee, trader signs | Must still stream from vault legs; today skipped (R5) |
| Token to token, no SOL or stable leg | USD fields null; `min_amount_usd` filters drop it (R11, R14) |
| Token sold into SOL | `price_usd` is SOL's price, not the token's (R11) |
| No SOL/USD price yet | Null USD fields on every swap with a SOL leg, SOL to stable included, unless the input is a stable (R11) |
| Both price sources down for hours | The last price must stop being used; today it values swaps indefinitely (R13) |
| Block after a skipped slot, RPC lane | `slot` must be the block's own slot; today off by the skipped slots (R8) |
| Slow client | `lagged` frame with the count lost; connection kept (R17) |
| Ingest lane reconnects | Swaps in the gap never appear (R16) |

## Open questions

1. Both parsers drop a transaction whose fee payer has no net balance change besides the fee
   before looking at vault legs (`src/stream/swap_stream.rs:256`, `:379`), so a swap a relayer
   sponsored with nothing but the fee is never streamed, nor its pool fee observed. Moving the
   check after the vault path makes R5 true.
2. The RPC lane stamps swaps with the block's parent slot plus one (`src/stream/swap_stream.rs:194`)
   though the notification's own slot is at hand (`src/stream/block_scanner.rs:593`); after a
   skipped slot every swap in the block carries the wrong slot. Passing that slot makes R8 true.
3. `get_sol_usd_price` has no age check (`src/enrichment/price.rs:43`), and the age the oracle
   tracks (`age_ms`, `:157`) is never read, so a price from hours ago values the stream. What bound
   makes R13 true, and should the server report the price's age?
4. `price_usd` is USD per output unit, so it means the token's price on buys and SOL's or the
   stable's price on sells (`src/stream/swap_stream.rs:941`). Should it always be the
   non-reference token's USD price? Every consumer charting `price_usd` depends on the answer.
5. Labels drift from R7: Pumpup bonding swaps are labelled "Pumpup Bonding", which
   `/program-id-to-label` lacks, and OnChain Labs swaps "OnChain Labs DEX V2" against its
   "(discovery only)" label (`src/stream/swap_stream.rs:455`, `src/constants.rs:100`). The README
   examples use "Pumpup Bonding" (`README.md:213`, `:233`), a venue it calls stale (`:105`).
6. The stream is confirmed-only with no retraction and no replay across lane reconnects (R16).
   Should it offer finalized delivery, or a resume point by slot?
7. Connections are unauthenticated and unlimited, and silent clients are never dropped (R18). Does
   an exposed server need a connection cap or idle timeout?
8. The latest fee observation replaces the last, however noisy (`src/stream/observed_fees.rs:28`). A
   routed swap counts only what reached the vault (`src/stream/swap_stream.rs:482-492`), understating
   fees skimmed outside it, against R6; a lone swap counts the payer's whole SOL spend, tips and rent
   included. Should the quoter use a robust estimate, and drop routed samples?
9. `ui_amount` passes through f64 (`src/stream/swap_stream.rs:59`), so legs past 2^53 atomic units
   (large trades in 9-decimal, billion-supply tokens) print wrong trailing digits, while
   open-source/trades-evm/swap-stream keeps exact decimals. Should `ui_amount` be exact?

## Decisions

- **2026-09-18** — Swap legs come from the pool's vault balance changes, with discovery keyed on
  program and instruction discriminator including inner instructions, so a routed swap yields its
  real legs per pool. → R3
- **2026-09-18** — Per-pool fees observed from streamed swaps are the quoter's fallback where no
  config states the fee. → R6

## Research
