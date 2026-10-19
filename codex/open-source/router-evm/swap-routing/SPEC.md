# Open-source — Router EVM — Swap routing

**Repo:** `trueoriginlabs/flow-router-evm`
**Owner:** aron
**Updated:** 2026-10-03 · verified against `flow-router-evm@7bd82f3`

## What it is

FlowRouterEvm is an immutable contract, deployed once per EVM chain, that runs one swap on a DEX
the caller names, measures what arrived, charges the protocol fee in the output token, splits it
with a whitelisted referrer, and pays the rest to the recipient, all in the caller's transaction.
It is the EVM sibling of the Solana router and the fee point for anything that builds calls to it:
the open-source EVM swap API and the managed EVM daemon.

## Business rules

### Configuration and admin

R1. The fee rate, referral split, treasury, wrapped-native token and admin are fixed in the
constructor and never change. There is no proxy, setter, pause, rescue or upgrade; changing any of
them means deploying a new contract.

R2. The constructor refuses a fee or a referral split above 10,000 bps (`FeeTooHigh`) and a zero
treasury, wrapped-native token or admin (`InvalidInput`). It whitelists every non-zero initial
integrator and emits `RouterInitialized` with the fixed configuration.

R3. The admin's only power is the integrator whitelist. Adding refuses the zero address
(`InvalidInput`) and an address already whitelisted (`AlreadyInitialized`); any other caller gets
`NotAdmin`. The admin role cannot be transferred.

R4. Removing an integrator takes effect at once: every later swap naming it as referrer reverts
(R18).

### Entry points

R5. The router exposes six swap entry points, each returning the net output and the fee and
emitting one `Swap` event: `swapV2` (V2-shape pair), `swapV3` (V3-shape pool with callback),
`swapV4` (V4 PoolManager), `swapCurve` (caller-encoded Curve exchange), `swapMulti` (one to five
hops) and `executeSwap` (one generic call).

R6. The swap entry points share one reentrancy lock per transaction; entering any of them while
one is running reverts `Reentrancy`.

R7. Every swap refuses a zero input amount, a zero recipient and a zero pool, PoolManager or target
(`InvalidInput`). `swapMulti` refuses zero or more than five hops (`TooManyHops`) and a hop with a
zero target or output token.

R8. The router pulls the declared input amount from `msg.sender` only, once per swap: `swapV2`
transfers it straight to the pair, every other entry point into the router for the DEX to pull or
be paid from.

### Native currency

R9. On `swapV2`, `swapV3` and `swapMulti` the sentinel `0xEeee…EEeE` as input means native: the
router requires `msg.value` equal to the input amount and wraps it. With an ERC-20 input it
requires `msg.value` of zero.

R10. `swapV4` takes V4's own native currency, `address(0)`, with `msg.value` equal to the input
amount for native input and zero otherwise.

R11. `swapCurve` is ERC-20 only: a sentinel input or output reverts `InvalidInput`, and it accepts
no ETH.

R12. `executeSwap` with a native input requires `msg.value` equal to the input amount and forwards
that amount to the target; with an ERC-20 input it requires `msg.value` equal to `dexCallValue` and
forwards that.

R13. A sentinel output is paid in native currency to the recipient, the treasury and the referrer,
on every entry point that accepts one, including `executeSwap`.

### Output, min-out and fee

R14. The router measures gross output as its own balance of the output token after the DEX call
minus before it, never what the DEX reports. A sentinel output is measured as wrapped native on
`swapV2`, `swapV3` and `swapMulti`, and as ETH on `swapV4` and `executeSwap`.

R15. A swap whose gross output is below the caller's `minAmountOut` reverts `SlippageExceeded`
before any fee is charged. The floor is on the gross, pre-fee amount, so the recipient can receive
as little as `minAmountOut` minus the fee, and callers set the floor knowing that.

R16. Every swap charges a fee of gross × `feeBps` / 10,000, rounded down, in the output token. The
recipient is paid gross minus fee.

R17. With no referrer (the zero address) or a fee of zero, including one rounded down to zero, the
router pays the whole fee to the treasury and does not check the referrer.

R18. With a whitelisted referrer, the router pays the referrer fee × `referralSplitBps` / 10,000,
rounded down, and the treasury the remainder. A non-zero referrer that is not whitelisted reverts
the whole swap with `IntegratorNotWhitelisted`.

R19. The recipient's payout and both fee shares leave the router in the same transaction; a zero
fee share is skipped, and a failed native send reverts `EthSendFailed`.

R20. `swapMulti` gives each hop the previous hop's measured output, requires every hop to raise
the router's balance of that hop's output token (else `SlippageExceeded`), and charges the fee once,
on the final hop's gross output.

R21. The `Swap` event records the caller, recipient, the DEX contract called (the last hop's target
for `swapMulti`, the PoolManager for `swapV4`), declared input and output tokens, input amount, net
output, fee, referrer and referrer amount.

### DEX families

R22. `swapV2` sends the input to the pair and asks it for exactly the caller's `expectedAmountOut`
on the side `zeroForOne` names, paid to the router. The router checks neither value against the
pair; the pair's own invariant rejects an expectation the input it received does not cover.

R23. `swapV3` swaps the full input exact-in at the caller's price limit with the router as
recipient. Its callback is accepted under the Uniswap V3, Pancake V3, Algebra and Kyber Elastic
names only from the pool stashed for the running swap (`CallbackUnexpected`,
`CallbackImpersonation`), and pays that pool the positive delta in the input token.

R24. Every DEX family the router claims to support executes against that family's real pool
interface on mainnet.

R25. `swapV4` runs an exact-in swap inside the PoolManager's unlock: swap, settle the input owed,
take the output to the router. Its callback is accepted only from the PoolManager stashed for the
running swap.

R26. Within R27, `swapCurve` approves the pool for exactly the input amount and calls it with the
caller's exchange calldata, and `executeSwap` approves `dexTarget` for an ERC-20 input amount and
calls it with `dexCalldata`. A DEX call that reverts, on these paths or a `swapMulti` hop, reverts
the swap with `CallReverted` and drops the DEX's reason.

### Funds safety

R27. No caller can use the router to move tokens, or spend an ERC-20 or Permit2 allowance, that
another account granted the router. The only allowance the router spends is `msg.sender`'s own, for
the declared input, once (R8).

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

R33. Each chain gets its own deployment, constructed with that chain's wrapped-native token. The
deploy script defaults the fee to 50 bps (`FEE_BPS`), the referral split to 7,000 bps
(`REFERRAL_SPLIT_BPS`) and the admin to the treasury (`ADMIN`), refuses values that do not fit, and
prints a verification command matching the six-argument constructor.

R34. No build of the router is deployed to any chain unless R27 holds for it, shown by tests that
attempt the allowance drain through every entry point that calls a caller-chosen target or
calldata. The router cannot be paused or fixed in place (R1), so this gate is the only protection
for accounts that approve it.

## Boundaries

| Direction | What | Other end |
|-|-|-|
| in | Swap calls with their parameters, input tokens by allowance, ETH by value | Wallets signing calls built by `open-source/trades-evm/quote-and-swap-api` or by the integrator |
| in | `executeSwap` calls run only as `eth_call` simulations; the daemon grants no allowance while R27 fails | `managed/evm-daemon/simulated-execution` |
| in | Integrator add and remove | The admin |
| out | Pair, pool, PoolManager, Curve and generic target calls; input payments and approvals | DEX contracts on the chain |
| out | Net output | The recipient named in the call |
| out | Fee shares in the output token | The treasury; the whitelisted referrer |
| out | `Swap`, `IntegratorAdded`, `IntegratorRemoved`, `RouterInitialized` events | Indexers |
| peer | The same fee and min-out model on Solana | `open-source/router-solana/swap-routing` |

## Edge cases

| Condition | Behaviour |
|-|-|
| Gross output exactly equals `minAmountOut` | Succeeds; recipient gets the floor minus the fee (R15, R16) |
| Fee rate zero | No fee, nothing to treasury or referrer, referrer not checked (R17) |
| Gross so small the fee rounds down to zero | No fee, and an unlisted referrer is not rejected (R17) |
| Fee rate 10,000 bps | Accepted at construction; recipient gets nothing (R2, R16) |
| Curve, generic or hop calldata sends the output straight to the recipient | Gross measures zero and no fee is charged; succeeds only with a zero floor (R14–R16) |
| Fee-on-transfer output token | Fee and payout are split from what arrived; each transfer out loses the token's own fee, so the event overstates what was received (R14, R21) |
| Referrer set but removed from the whitelist | Swap reverts (R4, R18) |
| Removing an address that was never whitelisted | Succeeds and emits `IntegratorRemoved` (R3) |
| `zeroForOne` disagrees with the pair | Not checked; the pair either reverts or pays out the input token, the declared output then measures zero, and a non-zero floor reverts (R15, R22) |
| A contract other than the stashed pool calls a V3 callback | Reverts `CallbackImpersonation`; outside a swap `CallbackUnexpected` (R23) |
| V3 or V4 swap stops at the caller's price limit with input unspent | The unspent input must go back to the caller (R28); today it stays in the router (open question 2) |
| ETH sent to the router outside a swap | Must not be left for others to take (R28); today it is accepted and sweepable (open question 2) |
| A signed swap is mined long after it was signed | No deadline: it fills at the later price whenever gross clears `minAmountOut` (R15) |
| Recipient is a contract that rejects ETH on a native payout | Swap reverts `EthSendFailed` (R19) |
| Treasury is a contract that rejects ETH | Every native-output swap with a treasury share reverts, for the router's life (R1, R19) |
| Fee-on-transfer input token | The router receives less than the input amount but gives the DEX the full amount, from stray balance or by reverting (R8, R28; open question 2) |
| Chain without EIP-1153 | Deployment succeeds but every swap reverts at the lock; such chains get no deployment (R32) |
| Admin key lost | The whitelist is frozen; swaps continue (R3) |

## Open questions

1. Critical: `executeSwap` (`src/FlowRouterEvm.sol:744`), `swapMulti` (`:666`) and `swapCurve`
   (`:587`) call any target with any calldata as the router, so anyone can send a token's or
   Permit2's `transferFrom(victim, attacker, amount)` and drain every account that approved the
   router, breaking R27 and so blocking R34. No test attempts it. A fix reshapes R26.
2. The router keeps unspent V3 or V4 input (`:261-276`, `:443-455`), input a Curve, generic or hop
   target pulls short of its approval, tokens a wrong-direction V2 pair pays out, native surplus when
   `dexCallValue` is below the input (`:732`) and ETH sent to `receive()` (`:175`); anyone can sweep
   it through question 1, breaking R28. Refunding unspent input to the caller makes R28 true.
3. The V3 callback pays whatever `amountOwed` the caller-chosen pool asks, as often as it calls
   back, from the router's balance (`:371`), and a caller-chosen PoolManager picks the token and
   amount of the V4 settle (`:511-519`), breaking R29. The loss is bounded by the router's stray
   balance (question 2) while R27 holds.
4. `executeSwap` with a sentinel output measures ETH but unwraps wrapped native it does not hold
   (`:826`), so it always reverts, breaking R13. The managed backend cites a fix as commit
   `e0c9534` and a test mock as `a2b4496`; neither exists in this repo. Which commit is the contract
   of record decides whether this spec is verified against the right code.
5. `swapV4` treats a positive `amountSpecified` as exact-in and a positive delta as owed
   (`:487-511`, `src/interfaces/IUniswapV4PoolManager.sol:23`), the reverse of mainnet V4, so it
   fails R24 and R25; its only fork test passes on failure (`test/FlowRouterEvm.fork.t.sol:499`),
   as do the Balancer (`:444`) and Sushi (`:600`) ones. Fix and prove it, or remove `swapV4`.
6. Kyber Elastic pools take `swap(address,int256,bool,uint160,bytes)`, not the Uniswap V3 signature
   `swapV3` calls (`:261`), and the mock that proves it (`test/mocks/MockV2Pool.sol:199`) uses the
   Uniswap one, so Kyber Elastic fails R24. Drop the claim and the `swapCallback` alias, or add a
   Kyber path.
7. `swapCurve`, `executeSwap` and `swapMulti` approve the target (`:584`, `:736`, `:662`) and never
   reset it, so a target that pulls less keeps a live allowance on the router, breaking R30.
   Resetting to zero after the call makes R30 true.
8. `executeSwap` forwards `dexCallValue` whatever the native input (`:744`), and `swapMulti`
   forwards each hop's `callValue` unchecked while wrapping or refusing all of `msg.value` (`:666`),
   so excess ETH comes from the router's own balance, breaking R31; a native `swapMulti` hop can
   only run on stray ETH. Bounding forwarded value by `msg.value` makes R31 true.
9. The deploy script narrows env values with `uint16(...)` (`script/Deploy.s.sol:35-36`), so
   `FEE_BPS=70000` deploys a 4,464 bps fee, and prints a three-argument verify command (`:63`),
   breaking R33. Who holds admin and treasury (a multisig?), and whether an audit gates the first
   deployment beyond R34, are unanswered.
10. The admin role is immutable and untransferable (R3), so a lost or compromised admin key freezes
    or poisons the integrator whitelist until a new router is deployed. Is that acceptable, or does
    the admin need a two-step transfer?
11. Owner to confirm that the floor binds the gross, pre-fee output (R15), as on Solana
    (open-source/router-solana/swap-routing). `SwapV2Params` and `SwapMultiParams` document
    `minAmountOut` as after the fee (`:188`, `:621`), so an integrator reading the ABI sets a floor
    one fee too low; a post-fee floor would change R15.
12. Owner to confirm R34, which review added without a dated source: no build is deployed until
    drain tests prove R27. Confirming it makes it a decision; rejecting it leaves R27 the only guard.
13. `SafeTransfer` treats a call to an address with no code as success
    (`src/libraries/SafeTransfer.sol:37-42`), so a swap naming such an address as input pulls
    nothing yet can run and emit a `Swap` event with the declared amount, breaking R8 and R21 for
    indexers. A code-size check makes both true.

## Decisions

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
