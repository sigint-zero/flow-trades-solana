# Open-source — Router EVM — Swap routing

**Repo:** `trueoriginlabs/flow-router-evm`
**Owner:** aron
**Updated:** 2026-11-02 · verified against `flow-router-evm@7bd82f3`

## What it is

FlowRouterEvm is an immutable contract, each version at one address on every EVM chain it is
deployed to, that runs a typed route of one to three hops over the DEX families it supports,
measures what arrived, charges the protocol fee in the output token, splits it with a whitelisted
referrer and pays the rest to the recipient, all in the caller's transaction. It encodes every
external call itself, so no caller can spend an allowance another account granted it. It is the
EVM sibling of the Solana router and the fee point for anything that builds calls to it: the
open-source EVM swap core and the managed EVM daemon.

## Business rules

### Configuration and admin

~~R1.~~ Retired 2026-11-02 — superseded by R55 and R56.

R2. The constructor refuses a fee or a referral split above 10,000 bps (`FeeTooHigh`) and a zero
treasury, wrapped-native token or admin (`InvalidInput`). It whitelists every non-zero initial
integrator and emits `RouterInitialized` with the fixed configuration.

~~R3.~~ Retired 2026-11-02 — superseded by R55.

R4. Removing an integrator takes effect at once: every later swap naming it as referrer reverts
(R18).

### Entry points

~~R5.~~ Retired 2026-11-02 — superseded by R35.

R6. Entering `swap` while a swap is running reverts `Reentrancy`.

R7. A swap with a zero input amount or a zero recipient reverts `InvalidInput`.

~~R8.~~ Retired 2026-11-02 — superseded by R42.

### Native currency

~~R9.~~ Retired 2026-11-02 — superseded by R42 and R52.

~~R10.~~ Retired 2026-11-02 — superseded by R42 and R52.

~~R11.~~ Retired 2026-11-02 — superseded by R35 and R37.

~~R12.~~ Retired 2026-11-02 — superseded by R36 and R42.

~~R13.~~ Retired 2026-11-02 — superseded by R52.

### Output, min-out and fee

R14. The router measures gross output as its own balance of the route's final output after the
last hop minus its balance before the swap, never what a pool reports.

~~R15.~~ Retired 2026-11-02 — superseded by R53.

R16. Every swap charges a fee of gross × `feeBps` / 10,000, rounded down, in the output token. The
recipient is paid gross minus fee.

R17. With no referrer (the zero address) or a fee of zero, including one rounded down to zero, the
router pays the whole fee to the treasury and does not check the referrer.

R18. With a whitelisted referrer, the router pays the referrer fee × `referralSplitBps` / 10,000,
rounded down, and the treasury the remainder. A non-zero referrer that is not whitelisted reverts
the whole swap with `IntegratorNotWhitelisted`.

R19. The recipient's payout and both fee shares leave the router in the same transaction; a zero
fee share is skipped, and a failed native send reverts `EthSendFailed`.

~~R20.~~ Retired 2026-11-02 — superseded by R39.

~~R21.~~ Retired 2026-11-02 — superseded by R54.

### DEX families

~~R22.~~ Retired 2026-11-02 — superseded by R37 and R38.

~~R23.~~ Retired 2026-11-02 — superseded by R45 and R49.

R24. Every DEX family the router claims to support executes against that family's real pool
interface on mainnet.

~~R25.~~ Retired 2026-11-02 — superseded by R50 and R51.

~~R26.~~ Retired 2026-11-02 — superseded by R36.

### Funds safety

R27. No caller can use the router to move tokens, or spend an ERC-20 or Permit2 allowance, that
another account granted the router. The only allowance the router spends is `msg.sender`'s own, for
the declared input, once (R42).

R28. The router holds no balance between transactions: every token and every wei that enters
during a swap leaves during it, to the DEX, the recipient, the treasury, the referrer or back to
the caller.

R29. All V3 callbacks and the V4 unlock of one swap together pay out at most the input that swap
brought in, and only in its input token.

R30. No allowance the router grants to a pool or target outlives the swap that granted it.

R31. The ETH a swap forwards to DEX contracts never exceeds the `msg.value` the caller sent with
it; the router never spends ETH it held before the swap.

### Deployment

R32. The router runs only on chains with transient storage (EIP-1153); it is built for the Cancun
EVM.

~~R33.~~ Retired 2026-11-02 — superseded by R58, R59, R60, R61 and R62.

R34. No build of the router is deployed to any chain unless R27 holds for it, shown by the drain
suite (R64) passing against that build. The router cannot be paused or fixed in place (R56), so
this gate is the only protection for accounts that approve it.

### The typed route

R35. The router has one function that moves tokens, `swap`, which takes a typed route of one to
three hops, and it has no fallback function; a route with no hops or more than three reverts
`TooManyHops`.

R36. Every external call the router makes is one it encodes itself from typed fields; no hop,
callback or settlement calls an address with caller-supplied calldata or a caller-chosen function
selector.

R37. Each hop names one family the deployment supports, a V2-shape pair, a Solidly pool, a V3-shape
pool or a V4 pool on the deployment's PoolManager, and a hop naming any other family reverts
`UnsupportedFamily`.

R38. The router derives each hop's direction from the hop's input and output tokens and reverts
`PoolMismatch` when the pool's two tokens, or the V4 pool key's two currencies, are not that pair.

R39. Each hop's input is the previous hop's measured output, the first hop's input is the amount
that arrived from the caller, and every hop must raise the router's balance of its output (else
`NoOutput`).

R40. A swap mined after its `deadline` reverts `Expired`.

R41. A route whose input and output are the same asset, counting native and wrapped native as one,
reverts `InvalidInput`; conversion between native and wrapped native happens only at the route's
two ends.

### Input, allowances and leftovers

R42. The router takes the input from `msg.sender` only, once: exactly `amountIn` of an ERC-20 with
`msg.value` zero, or for native input `msg.value` equal to `amountIn`.

R43. A token transfer by the router to or from a token address with no code reverts `NoCode`.

R44. The router grants no ERC-20 allowance to any address.

R45. A V3-shape or V4 hop that consumes less than its whole input reverts `PartialFill`; the router
passes no caller-chosen price limit.

R46. When a swap ends, any of its input the router still holds goes back to `msg.sender` in the
asset the caller paid with.

R47. The router accepts ETH only as the swap's own `msg.value`, from the wrapped-native contract
while unwrapping, and from the PoolManager while taking a native output; any other ETH transfer
reverts `UnexpectedEth`.

R48. A swap never lowers the router's balance of any token or of ETH below what it held when the
swap began.

### Callbacks

R49. A V3-shape callback, under the Uniswap V3, Pancake V3 or Algebra name, is honoured only from
the pool of the hop now running, only once per hop, and only when the amount owed is in that hop's
input token and at most that hop's input; any other callback reverts `CallbackUnexpected`,
`CallbackImpersonation` or `CallbackOverpay`.

R50. The PoolManager is fixed in the constructor, and the zero address disables V4;
`unlockCallback` is honoured only from it and only inside an unlock the router opened, runs the hop
exact-in under V4's own sign convention, settles at most the hop's input in the hop's input
currency, and takes the hop's output to the router.

R51. A V4 hop whose pool key names a non-zero hooks address reverts `UnsupportedFamily`.

### Native ends, floor and event

R52. A native input is wrapped to wrapped native, except into a first V4 hop whose input currency
is native, which is paid in ETH. A native output is paid in ETH to the recipient, the treasury and
the referrer: a wrapped-native final output is unwrapped by exactly the gross, and a V4 native
output is paid as taken.

R53. A swap whose net output, gross minus the fee, is below the caller's `minAmountOut` reverts
`SlippageExceeded` before anything is paid out.

R54. The `Swap` event records the caller, the recipient, the first hop's pool, the hop count, the
declared input and output, the input amount that arrived, the net output, the fee, the referrer and
the referrer's share.

### Admin and configuration

R55. The admin can add and remove integrators and name a pending admin; the admin role moves only
when the pending admin accepts it, and no other function is restricted to the admin. Adding refuses
the zero address (`InvalidInput`) and an address already whitelisted (`AlreadyInitialized`), and any
other caller of an admin function gets `NotAdmin`.

R56. The fee rate, referral split, treasury, wrapped-native token and PoolManager are fixed in the
constructor and never change. There is no proxy, pause, rescue or upgrade; changing any of them
means deploying a new router version.

R57. The router exposes its version and the set of families it supports, and the router's fee
terms, PoolManager and whitelist are readable by any caller.

### Deployment and release

R58. Every deployment of one router version is created with CREATE3 through CreateX with a salt
guarded by the deployer's address, so the version has one address on every chain it is deployed
to.

R59. The deploy script takes every constructor value from the chain's deployment file, and refuses
when the connected chain id differs from the file's, when the wrapped-native token, the PoolManager
or CreateX has no code, or when a value does not fit its type or bound. After deploying it reads
every immutable back, compares each with the file, and writes the chain's deployment record.

R60. The deploy script refuses to broadcast to any chain other than a local anvil unless
`FLOW_ROUTER_LIVE_CHAIN` names the connected chain id.

R61. A router version is deployed to a chain only after a rehearsal on an anvil fork of that chain
has deployed it with the production script and run, against the deployed address, one swap per
supported family on that chain's live pools and the drain suite.

R62. On every chain other than a local anvil the treasury and the admin are multisig contracts, and
the deploy script refuses a treasury or admin address without code.

R63. Each router version is published as a committed artifact with its ABI, creation bytecode,
compiler settings, version and commit, and a check proves the artifact equals a fresh build of
that commit.

R64. The drain suite attempts, through every external function and every selector a previous
version exposed, an ERC-20 `transferFrom` of a third party's allowance, a Permit2 transfer of a
third party's allowance, a callback asking for more than the hop's input or for another token, a
repeated callback, a sweep of a donated balance, ETH forwarded beyond `msg.value`, and a pool of
the wrong pair; every attempt leaves every third party's balances and allowances unchanged.

## Boundaries

| Direction | What | Other end |
|-|-|-|
| in | `swap` calls with their typed route, the input by exact allowance or as ETH value | Wallets signing calls built by `open-source/trades-evm/swap-core` or by the integrator |
| in | `swap` calls signed from custodial wallets | `managed/evm-daemon/swap-execution` |
| in | V3-shape callbacks and the V4 `unlockCallback` | The running hop's pool; the deployment's PoolManager |
| in | ETH while unwrapping or taking a native output | The wrapped-native contract; the PoolManager |
| in | Integrator add and remove, admin proposal; admin acceptance | The admin, a multisig on live chains; the pending admin |
| in | Constructor values per chain | The chain's deployment file, read by the deploy script |
| out | Router-encoded pair, pool and PoolManager calls; input paid by transfer or in the callback, never by approval | DEX contracts on the chain |
| out | Net output | The recipient named in the call |
| out | Leftover input | `msg.sender` |
| out | Fee shares in the output token | The treasury; the whitelisted referrer |
| out | `Swap`, `IntegratorAdded`, `IntegratorRemoved`, `AdminProposed`, `AdminTransferred`, `RouterInitialized` events | Indexers |
| out | Version, families, fee terms, PoolManager and whitelist reads | `open-source/trades-evm/swap-core`, `managed/evm-daemon/swap-execution` |
| out | The release artifact, vendored by commit; the chain's deployment record | `open-source/trades-evm/swap-core`, `managed/evm-daemon/swap-execution` |
| peer | The same fee model on Solana, with a gross floor | `open-source/router-solana/swap-routing` |

## Edge cases

| Condition | Behaviour |
|-|-|
| Net output exactly equals `minAmountOut` | Succeeds; the recipient is paid exactly the floor (R16, R53) |
| Fee rate zero | No fee, nothing to treasury or referrer, referrer not checked (R17) |
| Gross so small the fee rounds down to zero | No fee, and an unlisted referrer is not rejected (R17) |
| Fee rate 10,000 bps | Accepted at construction; the recipient is paid nothing, so any non-zero floor reverts (R2, R16, R53) |
| Route of no hops or of four | Reverts `TooManyHops` (R35) |
| Pool whose tokens, or V4 key whose currencies, are not the hop's pair | Reverts `PoolMismatch` (R38) |
| Pool address is a token, an EOA or a codeless address | Reverts at the pool check, `PoolMismatch` or `NoCode` (R38, R43) |
| V4 hop on a deployment whose PoolManager is zero | Reverts `UnsupportedFamily` (R37, R50) |
| V4 pool key names a hooks contract | Reverts `UnsupportedFamily` (R51) |
| V3 pool runs out of liquidity before consuming the input | Reverts `PartialFill` (R45) |
| A contract other than the running hop's pool calls a V3 callback | Reverts `CallbackImpersonation`; outside a swap `CallbackUnexpected` (R49) |
| A pool or the PoolManager asks for more than the hop input | Reverts `CallbackOverpay` (R49, R50) |
| Fee-on-transfer input token | The first hop gets what arrived, and the event records it (R39, R54) |
| Fee-on-transfer output token | Fee and payout are split from what arrived; each transfer out loses the token's own fee, so the recipient can be paid less than the floor and the event overstates what was received (R14, R53, R54) |
| Tokens or ETH donated to the router | Untouchable by any swap and never counted as output (R47, R48) |
| ETH sent to the router outside a swap | Reverts `UnexpectedEth` (R47) |
| Native in and native out | Reverts `InvalidInput` (R41) |
| Wrapped native into a native V4 pool as a middle hop | Reverts; conversion happens only at the route's ends (R41) |
| A signed swap is mined after its deadline | Reverts `Expired` (R40) |
| Referrer set but removed from the whitelist | Swap reverts (R4, R18) |
| Removing an address that was never whitelisted | Succeeds and emits `IntegratorRemoved` (R55) |
| Recipient is a contract that rejects ETH on a native payout | Swap reverts `EthSendFailed` (R19) |
| Treasury is a contract that rejects ETH | Every native-output swap with a treasury share reverts, for that version's life (R19, R56) |
| Admin proposes a successor, then a second one | The later proposal replaces the earlier; only the named address can accept (R55) |
| Admin key lost | The whitelist is frozen and the role cannot move; swaps continue (R55) |
| Chain without EIP-1153 or without CreateX | The rehearsal fails and the chain gets no deployment (R32, R59, R61) |
| Deploy script connected to a chain other than its deployment file's | Refuses (R59) |
| Live broadcast without `FLOW_ROUTER_LIVE_CHAIN` naming the chain | Refuses to broadcast (R60) |

## Open questions

1. `flow-router-evm@7bd82f3` is the first version: R35–R64 are not built there, its `executeSwap`,
   `swapMulti` and `swapCurve` (`src/FlowRouterEvm.sol:744`, `:666`, `:587`) let anyone spend an
   allowance granted to the router, and R24 and R27–R31 fail (research 2026-11-02). The typed
   router built on that commit closes this; until then R34 forbids any deployment.

## Decisions

- **2026-11-02** — The router accepts typed routes only and encodes every external call itself,
  because an ERC-20 allowance outlives the transaction and any caller-chosen call from the router
  spends every approver's allowance; this supersedes the 2026-05-22 decision to accept arbitrary
  target and calldata. → R35, R36
- **2026-11-02** — The floor is net: the router checks `minAmountOut` against what the recipient is
  paid after the fee, so a user's slippage bounds what they receive; this supersedes the
  2026-05-22 gross floor, and router-solana keeps its gross floor. → R53
- **2026-11-02** — Routes are capped at three hops, the core's maximum, instead of router-solana's
  five; this supersedes the 2026-05-22 five-hop limit. → R35
- **2026-11-02** — The typed router supports V2-shape, Solidly, V3-shape and hookless V4 pools.
  Curve and Balancer V2 come in router v2.1 with the core's quotes for them, Kyber Elastic is
  dropped because its swap ABI differs, and V4 pools with hooks are refused. → R37, R51
- **2026-11-02** — The admin keeps only the whitelist and hands the role over in two steps, so a
  key can be replaced without a redeploy; fee terms, treasury, wrapped native and PoolManager stay
  immutable. → R55, R56
- **2026-11-02** — Treasury and admin are multisig contracts on every live chain. → R62
- **2026-11-02** — Every router version has one address on every chain, created with CREATE3
  through CreateX, instead of a per-chain address. → R58
- **2026-11-02** — The owner confirms the deploy gate: no build is deployed until the drain suite
  proves R27 on it. → R34, R64
- **2026-11-02** — Permit2 is not in the typed router's first version; it comes with a later one.
- **2026-11-02** — The router of record is the typed router built on `flow-router-evm@7bd82f3`;
  commits `e0c9534` and `a2b4496`, cited by the managed backend, are not adopted.
- **2026-05-23** — The V3 callback is accepted under the Pancake V3, Algebra and Kyber Elastic
  names as well as Uniswap V3's, because those forks call back under their own names and swaps
  through them reverted. → R23
- **2026-05-22** — Min-out is checked on the gross, pre-fee output, matching the Solana router, so
  a caller builds the floor the same way on both chains. → R15
- **2026-05-22** — The fee cap is 10,000 bps, matching the Solana router, instead of 200; the
  deployed fee stays fixed at construction. → R2
- **2026-05-22** — Re-adding a whitelisted integrator reverts `AlreadyInitialized`, matching the
  Solana router. → R3
- **2026-05-22** — Referrals go only to admin-whitelisted integrators, a non-whitelisted referrer
  reverts the swap, and the admin's power is limited to that whitelist. → R3, R18
- **2026-05-22** — `swapMulti` chains up to five hops in one call and charges the fee once on the
  final output, matching the Solana router's hop limit. → R20
- **2026-05-22** — Arbitrary target and calldata are accepted for DEXes without a typed path,
  reasoning that the post-swap balance check is enough because the router holds no balance. → R26
- **2026-05-22** — The fee is taken from the output token, so the quoted price is the gross price
  the user signs. → R16
- **2026-05-22** — All economic parameters are immutable with no proxy, so an exploit cannot be
  amplified by changing the fee or treasury. → R1

## Research

- [2026-11-02 — A typed-path FlowRouterEvm](research/2026-11-02-typed-path-router.md) — aron (Claude) — adopted (R35–R52, R54–R64)
