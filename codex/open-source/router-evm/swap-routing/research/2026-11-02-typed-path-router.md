# Research — A typed-path FlowRouterEvm

**Date:** 2026-11-02
**By:** aron (Claude)
**Status:** adopted (R35–R52, R54–R64)
**Question:** What shape does FlowRouterEvm take so that no caller can spend an allowance another account granted it, native output works, and every chain gets a rehearsed deployment?

## TL;DR

At `flow-router-evm@7bd82f3`, `swapCurve`, `swapMulti` and `executeSwap` call any address with any
calldata as the router (`src/FlowRouterEvm.sol:587`, `:666`, `:744`), so anyone can call a token's or
Permit2's `transferFrom(victim, attacker, amount)` and drain every account that approved the router.
The V3 callback pays whatever a caller-chosen pool asks (`:336-372`), the V4 callback trusts a
caller-chosen PoolManager and reverses V4's sign convention (`:469-527`), and native output on
`executeSwap` always reverts (`:826`). No deployment exists, so nothing needs backward compatibility.

The proposal:

1. One entry point, `swap`, takes a typed route of one to three hops. Each hop names a family: V2
   pair, Solidly pool, V3-shape pool (Uniswap, Pancake, Sushi, Slipstream, Algebra) or a V4 pool on
   the PoolManager fixed at deploy. The router encodes every call it makes.
2. It pulls exactly `amountIn` from the caller, derives each hop's direction, checks the pool's
   tokens and grants no allowance. V3 and V4 hops must consume their whole input, anything left is
   refunded, and ETH is accepted only from wrapped native and the PoolManager.
3. Callbacks are honoured only from the running hop's pool, once, for at most that hop's input in
   its input token.
4. Native input is wrapped, or paid as ETH to a native V4 pool; native output is unwrapped by
   exactly the gross, or paid as V4 ETH. The fee is taken once, on the final output.
5. Fee, split, treasury, wrapped native and PoolManager stay immutable. The admin keeps only the
   whitelist and hands the role over in two steps.
6. Every version deploys through CreateX CREATE3 with a guarded salt, refuses the wrong chain id
   and any live broadcast the operator did not name, and is rehearsed on an anvil fork of each chain
   with real pools and the drain suite.

The owner answered every question on adoption, 2026-11-02. Curve and Balancer V2 wait for router
v2.1. One address on every chain (CREATE3). Treasury and admin are multisigs on live chains, added
to P27. Hop cap 3. V4 pools with hooks are refused, so P17 becomes a refusal rather than empty hook
data. Permit2 waits. The floor is net: the router checks `minAmountOut` against what the recipient
receives after the fee, which no proposal here states, so it lands as R53 from the decision. The
drain-test deploy gate (R34) stays, with P29 as its suite. Nothing is undecided.

## Findings

### The drain and its neighbours (read from source at 7bd82f3)

The arbitrary calls are at `:587`, `:666` and `:744`. The V3 callback checks only that the caller
equals a caller-supplied pool (`:350`) and pays `amountOwed` from the router's balance (`:371`). V4
takes `poolManager` from the caller (`:379`), decodes the input currency and amount from data the
PoolManager hands back (`:483`), and treats a positive `amountSpecified` as exact-in (`:489`), which
is the reverse of mainnet V4. Its fork test passes on failure (`test/FlowRouterEvm.fork.t.sol:499`).
`zeroForOne` is caller-supplied (`:185`, `:231`, `:381`). Approvals are never reset (`:584`, `:662`,
`:736`), `receive()` accepts any ETH (`:175`), and `SafeTransfer` treats a codeless token as success.
`forge test` gives 41 passed and 1 skipped suite. No test attempts a drain.

### Why typed, not filtered

An allowlist of targets adds a setter (against R1) and trusts the admin key and every listed target.
A Universal Router or aggregator on the list reopens the drain. A selector blocklist cannot be
complete: DAI has `pull` and `move`, and ERC-777 has `operatorSend`. Only removing caller-chosen
calls makes R27 a property of the code. It also removes approvals entirely for the four v2 families,
because V2 and Solidly are paid by transfer and V3 and V4 in their callbacks.

### Solana comparison (read from `flow-router-solana` `processor.rs:285-414`)

router-solana is generic: up to 5 hops of `(program, data, account count)`. It is safe there because
a signer's privilege ends with the transaction. On EVM, allowances persist, so typing must live in
the contract. The fee model is unchanged.

### Deployment

`new FlowRouterEvm{salt}` (`script/Deploy.s.sol:53`) hashes the per-chain constructor arguments, so
each chain gets a different address. CREATE3 keeps the immutables and gives one address per deployer
and salt. The script also narrows values with `uint16(...)` and prints a three-argument verify command
(OQ9).

## Proposed rules

P1. The router has one function that moves tokens, `swap`, which takes a typed route of one to three
hops, and it has no fallback function; a route with no hops or more than three reverts `TooManyHops`.

P2. Every external call the router makes is one it encodes itself from typed fields; no hop, callback
or settlement calls an address with caller-supplied calldata or a caller-chosen function selector.

P3. Each hop names one family the deployment supports, a V2-shape pair, a Solidly pool, a V3-shape
pool or a V4 pool on the deployment's PoolManager, and a hop naming any other family reverts
`UnsupportedFamily`.

P4. The router derives each hop's direction from the hop's input and output tokens and reverts
`PoolMismatch` when the pool's two tokens, or the V4 pool key's two currencies, are not that pair.

P5. Each hop's input is the previous hop's measured output, the first hop's input is the amount that
arrived from the caller, and every hop must raise the router's balance of its output (else
`NoOutput`).

P6. A swap mined after its `deadline` reverts `Expired`.

P7. A route whose input and output are the same asset, counting native and wrapped native as one,
reverts `InvalidInput`; conversion between native and wrapped native happens only at the route's two
ends.

P8. The router takes the input from `msg.sender` only, once: exactly `amountIn` of an ERC-20 with
`msg.value` zero, or for native input `msg.value` equal to `amountIn`.

P9. A token transfer by the router to or from a token address with no code reverts `NoCode`.

P10. The router grants no ERC-20 allowance to any address.

P11. A V3-shape or V4 hop that consumes less than its whole input reverts `PartialFill`; the router
passes no caller-chosen price limit.

P12. When a swap ends, any of its input the router still holds goes back to `msg.sender` in the asset
the caller paid with.

P13. The router accepts ETH only as the swap's own `msg.value`, from the wrapped-native contract
while unwrapping, and from the PoolManager while taking a native output; any other ETH transfer
reverts `UnexpectedEth`.

P14. A swap never lowers the router's balance of any token or of ETH below what it held when the swap
began.

P15. A V3-shape callback, under the Uniswap V3, Pancake V3 or Algebra name, is honoured only from the
pool of the hop now running, only once per hop, and only when the amount owed is in that hop's input
token and at most that hop's input; any other callback reverts `CallbackUnexpected`,
`CallbackImpersonation` or `CallbackOverpay`.

P16. The PoolManager is fixed in the constructor, and the zero address disables V4; `unlockCallback`
is honoured only from it and only inside an unlock the router opened, runs the hop exact-in under V4's
own sign convention, settles at most the hop's input in the hop's input currency, and takes the hop's
output to the router.

P17. The router passes empty hook data to every V4 swap.

P18. A native input is wrapped to wrapped native, except into a first V4 hop whose input currency is
native, which is paid in ETH. A native output is paid in ETH to the recipient, the treasury and the
referrer: a wrapped-native final output is unwrapped by exactly the gross, and a V4 native output is
paid as taken.

P19. The `Swap` event records the caller, the recipient, the first hop's pool, the hop count, the
declared input and output, the input amount that arrived, the net output, the fee, the referrer and
the referrer's share.

P20. The admin can add and remove integrators and name a pending admin; the admin role moves only
when the pending admin accepts it, and no other function is restricted to the admin.

P21. The fee rate, referral split, treasury, wrapped-native token and PoolManager are fixed in the
constructor and never change.

P22. The router exposes its version and the set of families it supports, and the router's fee
terms, PoolManager and whitelist are readable by any caller.

P23. Every deployment of one router version is created with CREATE3 through CreateX with a salt
guarded by the deployer's address, so the version has one address on every chain it is deployed to.

P24. The deploy script takes every constructor value from the chain's deployment file, and refuses
when the connected chain id differs from the file's, when the wrapped-native token, the PoolManager
or CreateX has no code, or when a value does not fit its type or bound. After deploying it reads every
immutable back, compares each with the file, and writes the chain's deployment record.

P25. The deploy script refuses to broadcast to any chain other than a local anvil unless
`FLOW_ROUTER_LIVE_CHAIN` names the connected chain id.

P26. A router version is deployed to a chain only after a rehearsal on an anvil fork of that chain
has deployed it with the production script and run, against the deployed address, one swap per
supported family on that chain's live pools and the drain suite.

P27. On a chain other than a local anvil, the deploy script refuses a treasury or admin address
without code.

P28. Each router version is published as a committed artifact with its ABI, creation bytecode,
compiler settings, version and commit, and a check proves the artifact equals a fresh build of that
commit.

P29. The drain suite attempts, through every external function and every selector a previous version
exposed, an ERC-20 `transferFrom` of a third party's allowance, a Permit2 transfer of a third party's
allowance, a callback asking for more than the hop's input or for another token, a repeated callback,
a sweep of a donated balance, ETH forwarded beyond `msg.value`, and a pool of the wrong pair; every
attempt leaves every third party's balances and allowances unchanged.

## Edge cases

| Condition | Behaviour |
|-|-|
| V3 pool runs out of liquidity before consuming the input | Reverts `PartialFill` (P11) |
| Fee-on-transfer input | The first hop gets what arrived; the event records it (P5, P19) |
| Tokens or ETH donated to the router | Untouchable by any swap; never counted as output (P13, P14) |
| V4 hook asks the router for more than the hop input | Reverts `CallbackOverpay` (P16) |
| Pool address is a token, an EOA or a codeless address | Reverts at the pool check, `PoolMismatch` or `NoCode` (P4, P9) |
| Native in and native out | Reverts `InvalidInput` (P7) |
| WETH → V4 native pool as a middle hop | Reverts `RouteMismatch`; conversions only at the ends (P7) |
| Chain without CreateX or Cancun | The rehearsal fails and the chain is not deployed (P24, P26) |
| Admin proposes a successor, then a second one | The later proposal replaces the earlier; only the named address can accept (P20) |

## Open questions

None.
