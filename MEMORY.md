# MEMORY

Durable findings: what was decided and why, what was measured, what was ruled out.

- The `tests/*.rs` files are live mainnet suites and are protected specs under the harness; the
  server crate stays at the repository root so they keep their paths. The core is a workspace
  member at `crates/core`, and the server re-exports what moved, so existing tests compile
  unchanged.
- Golden builds replay recorded RPC responses through a custom `RpcSender`, so they run offline
  and prove a refactor leaves `/swap`'s bytes unchanged.
- Goldens are order-dependent by design: venue caches are process-wide (`clmm::TICKS`,
  `dlmm::BINS`, mint facts, fee tables, and the pump.fun AMM recipient round-robin in
  `pumpfun_amm::pick`), so `tests/golden_builds.rs` replays every route in one test, in the
  recorded order, after the same startup reads. `record_goldens --write` exits on the first case
  that fails, so a written set never has a gap the round-robin counter skipped.
- Each golden replays the quote before the build: the quote is what loads tick and bin arrays and
  mint facts the build then reads. The quote's own result is not compared (it runs on the wall
  clock); only the build's bytes are.
- The recorder and the replay both re-stamp the route's pools in the cache after quoting, so the
  build never takes the 3 s re-read (R21), which would depend on how long a cold quote took.
- DBC and DAMM v2 quote against `stream::LATEST_SLOT`; with no ingest lane it is 0 and every
  slot-activated DBC pool is unquotable. The recorder notes `getSlot` at startup and the manifest
  carries that slot for the replay.
- Pumpup's AMM has no golden: every pool found on chain had empty vaults (the last thousand
  program transactions were all over three weeks old). The owner accepted it as unrecordable;
  R47 holds as every quotable venue with a live funded pool. The other 18 quotable venues have a
  direct golden; `record_goldens --discover <program>` and `--describe` find
  fresh pools when a recorded one goes quiet.
- Moving the builder kept every byte, but three things now happen earlier in `/swap`: the tip
  address and the quote's top-level mints are parsed before any RPC read, and the blockhash cache
  is read before the instructions are built, not after. Only error precedence and the blockhash's
  age (by the build time) can differ.
- The quote's top-level `amount_in`, later hops' `amount_in` and the last hop's `amount_out` were
  never strictly parsed by `/swap`; `Route::from_quote` keeps that (0 when unparseable) so the
  refactor changes nothing. Refusing them belongs to R20's enforcement, not this move.
- `config::tests::test_rpc_url_defaults_empty` parses `Config` through clap, which reads
  `RPC_URL` from the environment: with `RPC_URL` exported it fails. That is the environment, not
  the test; the test stays as it is and the endpoint is exported only as `SOL_HTTPS_ENDPOINT`.
- The goldens pin the default compute path: seven leave priority fee, compute limit and version
  to the builder (one, two and three hops), two of them DLMM walks long enough that the walk
  estimate, not the hop count, sizes the limit (single hop, and a 2-hop that also falls back to
  v1); two more pin `tx_version` 0 and 1. A DLMM walk replays exactly because its clock is the
  Clock sysvar read with its bins, which the replay serves from the recording. CLMM walks run on
  the cluster clock (Orca's adaptive fee), and within the tick arrays one swap carries they rarely
  pass the 400k one-hop default, so no golden has a CLMM walk sizing the limit.
- Recorded pools go stale fast: memecoin DAMM v2 pools drain within the hour of launch and DBC
  curves migrate. When re-recording, prefer a DAMM v2 pool whose liquidity has held for hours and
  a DBC curve far from its migration threshold.
- The shared `CARGO_TARGET_DIR` can serve a stale build: after verify's red-first builds the stub
  commit in a temporary worktree, `cargo test --test golden_builds` in the checkout ran the stub
  library (0-byte builds, 3 of 3 failing) until `touch src/lib.rs` forced a rebuild. Rebuild
  before trusting a red.
- Goldens are re-recorded from the pre-refactor code in a temporary worktree of the harness
  commit with the recorder copied in, and the whole set at once (the order dependence above
  forbids appending); the result goes into the tests commit as a fixup so red-first judges it.
- The builder still reads process-wide state through setters, as the quoter does: the cluster
  clock and slot (`stream::note_block_time`, `note_slot`), pump.fun fee tables and AMM fee
  recipients, the AMM recipient round-robin, and tick, bin and mint caches. `src/build.rs`
  documents each with its setter and default. The owner ruled that global state behind public
  setters, each with a documented compiled default, satisfies R44; whether it becomes
  per-instance stays an open question in the codex.
