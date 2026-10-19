# MEMORY

Durable findings: what was decided and why, what was measured, what was ruled out.

- The `tests/*.rs` files are live mainnet suites and are protected specs under the harness; the
  server crate stays at the repository root so they keep their paths. The core is a workspace
  member at `crates/core`, and the server re-exports what moved, so existing tests compile
  unchanged.
- Golden builds replay recorded RPC responses through a custom `RpcSender`, so they run offline
  and prove a refactor leaves `/swap`'s bytes unchanged.
