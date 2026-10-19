//! The route builder: turns a typed route, a wallet and build parameters into
//! the unsigned transaction `POST /swap` returns.
//!
//! Everything a build reads is handed in: the RPC client, the pool cache and
//! registry, the router config, lookup tables, a blockhash, the known fee
//! accounts and mint token programs. Inputs left out take the defaults named
//! on [`RouteBuilder::new`] and [`BuildParams::new`].
//!
//! A few inputs are process-wide, shared with the quoter, and handed in
//! through setters rather than per build:
//!
//! | Input | Read by | Set with | Until set |
//! |-|-|-|-|
//! | Cluster clock | CLMM walk estimates (compute sizing); DLMM's when its Clock read failed | `stream::note_block_time` | the wall clock |
//! | Latest slot | slot-activated venues | `stream::note_slot` | 0 |
//! | pump.fun AMM fee recipients | pump.fun AMM swaps | `execution::amms::pumpfun_amm::load_fee_tiers`, `set_recipients` | resolved per pool over RPC |
//! | pump.fun AMM and bonding fee tables | their quotes | the venues' `load_fee_tiers`, `set_fee_tiers` | the compiled tables |
//! | Tick arrays, bin arrays, mint facts | CLMM, DLMM and Token-2022 builds | filled by the quoter and the builder | read over RPC on first use |
//!
//! pump.fun AMM swaps name their protocol (or mayhem) and buyback fee
//! recipients round-robin over the configured lists, so the same route built
//! twice can name different recipients.

use std::str::FromStr;
use std::sync::Arc;

use dashmap::{DashMap, DashSet};
use serde::Serialize;
use solana_client::nonblocking::rpc_client::RpcClient;
use solana_sdk::commitment_config::CommitmentConfig;
use solana_sdk::hash::Hash;
use solana_sdk::instruction::Instruction;
use solana_sdk::pubkey::Pubkey;

use crate::constants::{SOL_NATIVE_MINT, TOKEN_2022_PROGRAM_ID, TOKEN_PROGRAM_ID};
use crate::error::{TradeError, TradeResult};
use crate::execution::amms::AmmExecutorType;
use crate::execution::router::{wrap_swap, RouterConfig};
use crate::execution::simulator::{cu_with_headroom, simulate_raw, simulate_versioned};
use crate::execution::tx_builder::{assemble_instructions, build_unsigned_versioned_tx, TxBuildConfig};
use crate::execution::tx_v1::{encode_unsigned_v1, V1Budget};
use crate::execution::AltCache;
use crate::pool::cache::PoolCache;
use crate::pool::fetcher::{ensure_pamm_fee_accounts, fetch_pool_state, refresh_pamm_reserves};
use crate::pool::registry::PoolRegistry;
use crate::pool::types::{PoolState, PoolType, SwapInstructions, SwapOrder};
use crate::quote::router::guaranteed;
use crate::quote::types::PoolRoute;
use crate::quote::QuoteResponse;

/// Longest route a swap is built for.
pub const MAX_HOPS: usize = 3;

/// One swap of a route, on one pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hop {
    pub pool: Pubkey,
    pub pool_type: PoolType,
    pub input_mint: Pubkey,
    pub output_mint: Pubkey,
    /// What the quote priced this hop on.
    pub amount_in: u64,
    /// What the quote expects this hop to deliver.
    pub amount_out: u64,
}

/// A quoted route: one to three hops from `input_mint` to `output_mint`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub input_mint: Pubkey,
    pub output_mint: Pubkey,
    pub amount_in: u64,
    /// The floor the router enforces on the route's gross output.
    pub minimum_out: u64,
    pub slippage_bps: u16,
    pub hops: Vec<Hop>,
}

impl Route {
    /// The route a `/quote` response describes, with every hop's venue label
    /// resolved to its pool type.
    ///
    /// Refuses no hops, more than three, a pool, mint or label that does not
    /// parse, hops whose mints do not chain, and an unparseable `minimum_out`,
    /// first hop `amount_in` or intermediate `amount_out`, which size the
    /// hops. The rest are read leniently, an unparseable one as 0: the quote's
    /// own `amount_in`, which only the router instruction carries, the later
    /// hops' `amount_in`, which the builder replaces with what the previous
    /// hop guarantees, and the last hop's `amount_out`, which nothing reads.
    pub fn from_quote(quote: &QuoteResponse) -> TradeResult<Self> {
        let n = quote.routes.len();
        if n == 0 {
            return Err(TradeError::Validation("quote.routes is empty".into()));
        }
        if n > MAX_HOPS {
            return Err(TradeError::Validation(format!("unsupported routes length: {n} (max {MAX_HOPS})")));
        }
        let steps: Vec<&PoolRoute> = quote.routes.iter().map(|r| &r.pool).collect();
        // "hop2 " in a multi-hop route, nothing for a single hop
        let hop = |i: usize| if n == 1 { String::new() } else { format!("hop{} ", i + 1) };
        let parse_key = |what: &str, i: usize, v: &str| {
            Pubkey::from_str(v).map_err(|_| TradeError::Validation(format!("invalid {}{what}: {v}", hop(i))))
        };
        let parse_amount = |what: &str, i: usize, v: &str| {
            v.parse::<u64>().map_err(|_| TradeError::Validation(format!("invalid {}{what}: {v}", hop(i))))
        };

        let pools = steps.iter().enumerate().map(|(i, s)| parse_key("pool_address", i, &s.pool_address)).collect::<TradeResult<Vec<_>>>()?;
        let mut inputs = vec![parse_key("input_token", 0, &steps[0].input_token)?];
        let mut outputs = Vec::with_capacity(n);
        for (i, s) in steps.iter().enumerate() {
            outputs.push(parse_key("output_token", i, &s.output_token)?);
        }
        for i in 1..n {
            let input = parse_key("input_token", i, &steps[i].input_token)?;
            if input != outputs[i - 1] {
                return Err(TradeError::Validation(format!("hop{i} output_token must match hop{} input_token", i + 1)));
            }
            inputs.push(input);
        }
        let first_in = parse_amount("amount_in", 0, &steps[0].amount_in)?;
        let mut outs = Vec::with_capacity(n);
        for (i, s) in steps.iter().enumerate() {
            outs.push(if i + 1 < n { parse_amount("amount_out", i, &s.amount_out)? } else { s.amount_out.parse().unwrap_or(0) });
        }
        let minimum_out = quote
            .minimum_out
            .parse::<u64>()
            .map_err(|_| TradeError::Validation(format!("invalid minimum_out: {}", quote.minimum_out)))?;
        let types = steps
            .iter()
            .map(|s| PoolType::from_label(&s.dex).ok_or_else(|| TradeError::Validation(format!("unknown DEX label: {}", s.dex))))
            .collect::<TradeResult<Vec<_>>>()?;
        let input_mint = Pubkey::from_str(&quote.input_token).map_err(|_| TradeError::Validation("invalid input_token".into()))?;
        let output_mint = Pubkey::from_str(&quote.output_token).map_err(|_| TradeError::Validation("invalid output_token".into()))?;

        let hops = (0..n)
            .map(|i| Hop {
                pool: pools[i],
                pool_type: types[i],
                input_mint: inputs[i],
                output_mint: outputs[i],
                amount_in: if i == 0 { first_in } else { steps[i].amount_in.parse().unwrap_or(0) },
                amount_out: outs[i],
            })
            .collect();
        Ok(Route {
            input_mint,
            output_mint,
            amount_in: quote.amount_in.parse().unwrap_or(0),
            minimum_out,
            slippage_bps: quote.slippage_bps,
            hops,
        })
    }
}

/// A system transfer appended as the transaction's last instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tip {
    pub address: Pubkey,
    pub lamports: u64,
}

/// The caller's choices for one build: the `/swap` request fields.
#[derive(Debug, Clone)]
pub struct BuildParams {
    /// The only signer and the fee payer.
    pub wallet: Pubkey,
    /// Total priority fee in lamports; 5,000 when `None`.
    pub priority_fee: Option<u64>,
    /// Compute unit limit. When `None`: 400k, 600k or 800k for one, two or
    /// three hops, raised to the walk estimate of any CLMM or DLMM hop and
    /// capped at 1.4M; with `simulate`, the units the simulation used plus
    /// headroom.
    pub compute_limit: Option<u32>,
    /// Simulate before returning (at 1.4M units when no limit is set); a
    /// failed simulation still returns the transaction.
    pub simulate: bool,
    pub tip: Option<Tip>,
    /// `Some(0)` v0 only, `Some(1)` v1 only, `None` v0 falling back to v1 when oversized.
    pub tx_version: Option<u8>,
    /// Recent blockhash and its last valid block height; read over RPC when `None`.
    pub blockhash: Option<(Hash, u64)>,
}

impl BuildParams {
    /// Defaults for everything but the wallet.
    pub fn new(wallet: Pubkey) -> Self {
        BuildParams { wallet, priority_fee: None, compute_limit: None, simulate: false, tip: None, tx_version: None, blockhash: None }
    }
}

/// A simulation's outcome, as `/swap` reports it.
#[derive(Debug, Clone, Serialize)]
pub struct Simulation {
    pub success: bool,
    pub units_consumed: u64,
    pub error: Option<String>,
    pub logs: Vec<String>,
}

/// The unsigned transaction and what it was built with.
#[derive(Debug, Clone)]
pub struct UnsignedSwap {
    /// Serialized transaction, unsigned.
    pub transaction: Vec<u8>,
    /// 0 (legacy or v0 message) or 1.
    pub tx_version: u8,
    pub last_valid_block_height: u64,
    pub compute_limit: u32,
    pub priority_fee: u64,
    pub simulation: Option<Simulation>,
}

/// Builds every swap the server returns.
pub struct RouteBuilder {
    rpc: Arc<RpcClient>,
    cache: Arc<PoolCache>,
    registry: Arc<PoolRegistry>,
    router: Option<RouterConfig>,
    lookup_tables: Arc<AltCache>,
    known_fee_accounts: Arc<DashSet<Pubkey>>,
    mint_programs: Arc<DashMap<Pubkey, Pubkey>>,
}

impl RouteBuilder {
    /// A builder reading pools from `cache`, fetching and caching over `rpc`
    /// any it lacks or holds for more than 3 s, and wrapping every swap in
    /// `router`; with `None` every build fails. `registry` gives the pool
    /// types the compute estimate walks. Defaults: no lookup tables, no fee
    /// account known to exist (each is checked over RPC until one is seen),
    /// no mint token program known (each is read over RPC once).
    pub fn new(rpc: Arc<RpcClient>, cache: Arc<PoolCache>, registry: Arc<PoolRegistry>, router: Option<RouterConfig>) -> Self {
        RouteBuilder {
            rpc,
            cache,
            registry,
            router,
            lookup_tables: Arc::new(AltCache::new()),
            known_fee_accounts: Arc::new(DashSet::new()),
            mint_programs: Arc::new(DashMap::new()),
        }
    }

    /// Lookup tables v0 transactions compress their accounts with.
    pub fn with_lookup_tables(mut self, tables: Arc<AltCache>) -> Self {
        self.lookup_tables = tables;
        self
    }

    /// Fee token accounts confirmed on chain; the builder adds those it confirms.
    pub fn with_known_fee_accounts(mut self, known: Arc<DashSet<Pubkey>>) -> Self {
        self.known_fee_accounts = known;
        self
    }

    /// Mint to token program; the builder adds those it reads.
    pub fn with_mint_programs(mut self, programs: Arc<DashMap<Pubkey, Pubkey>>) -> Self {
        self.mint_programs = programs;
        self
    }

    /// The router every swap is wrapped in.
    pub fn router(&self) -> Option<&RouterConfig> {
        self.router.as_ref()
    }

    /// The unsigned transaction for `route`: every hop's DEX instruction,
    /// wrapped in one router swap instruction, with compute budget, priority
    /// fee and any tip, encoded as v0 (legacy without lookup tables) or v1.
    pub async fn build(&self, route: &Route, params: &BuildParams) -> TradeResult<UnsignedSwap> {
        let (swap_ixs, tx_config) = self.instructions(route, params).await?;

        let (blockhash, last_valid_block_height) = match params.blockhash {
            Some(b) => b,
            None => self
                .rpc
                .get_latest_blockhash_with_commitment(CommitmentConfig::confirmed())
                .await
                .map_err(|e| TradeError::Rpc(format!("get_latest_blockhash: {e}")))?,
        };

        match params.tx_version.unwrap_or(0) {
            0 => {}
            1 => return self.encode_v1(params, swap_ixs, tx_config, blockhash, last_valid_block_height).await,
            v => return Err(TradeError::Validation(format!("unsupported tx_version {v} (0 or 1)"))),
        }
        self.encode_v0(params, swap_ixs, tx_config, blockhash, last_valid_block_height).await
    }

    /// v0 with the lookup tables (a legacy message without them). A build over
    /// the packet limit goes out as v1 when the caller did not pin a version.
    async fn encode_v0(&self, params: &BuildParams, swap_ixs: SwapInstructions, mut tx_config: TxBuildConfig, blockhash: Hash, last_valid_block_height: u64) -> TradeResult<UnsignedSwap> {
        let user = &params.wallet;
        let alt_tables = self.lookup_tables.all_tables();
        let vtx = build_unsigned_versioned_tx(&swap_ixs, user, &tx_config, blockhash, &alt_tables)?;

        // Multi-hop routes through accounts the lookup tables do not cover exceed
        // the 1,232-byte packet limit. When the caller did not pin a version, the
        // same instructions go out as a v1 transaction (4,096 bytes, no tables);
        // an explicit `tx_version: 0` gets the error below instead.
        let v0_len = bincode::serialized_size(&vtx).map_err(|e| TradeError::Internal(format!("serialize tx: {e}")))? as usize;
        if v0_len > MAX_TX_BYTES {
            if params.tx_version.is_none() {
                return self.encode_v1(params, swap_ixs, tx_config, blockhash, last_valid_block_height).await;
            }
            return Err(oversize_v0(v0_len));
        }

        // Optionally simulate the transaction. Without a caller-set limit the
        // simulation runs at the transaction maximum, so it measures what the swap
        // needs (sized below) instead of failing at the default.
        let simulation = if params.simulate {
            let sim_vtx = if params.compute_limit.is_none() {
                let max = TxBuildConfig { compute_unit_limit: MAX_COMPUTE_UNITS, ..tx_config.clone() };
                build_unsigned_versioned_tx(&swap_ixs, user, &max, blockhash, &alt_tables)?
            } else {
                vtx.clone()
            };
            match simulate_versioned(&self.rpc, &sim_vtx).await {
                Ok(sim) => {
                    // If the caller set no compute_limit, use simulated CU + headroom
                    if params.compute_limit.is_none() && sim.success && sim.units_consumed > 0 {
                        tx_config.compute_unit_limit = cu_with_headroom(sim.units_consumed);
                    }
                    Some(Simulation { success: sim.success, units_consumed: sim.units_consumed, error: sim.error, logs: sim.logs })
                }
                Err(e) => {
                    // Simulation RPC failure — return the error but still provide the TX
                    tracing::warn!(error = %e, "simulation RPC call failed");
                    Some(Simulation { success: false, units_consumed: 0, error: Some("simulation RPC call failed".to_string()), logs: vec![] })
                }
            }
        } else {
            None
        };

        // If simulation changed the CU limit, rebuild the TX with the updated compute budget
        let final_vtx = if params.simulate && params.compute_limit.is_none() {
            build_unsigned_versioned_tx(&swap_ixs, user, &tx_config, blockhash, &alt_tables)?
        } else {
            vtx
        };

        let tx_bytes = bincode::serialize(&final_vtx).map_err(|e| TradeError::Internal(format!("serialize tx: {e}")))?;
        if tx_bytes.len() > MAX_TX_BYTES {
            return Err(oversize_v0(tx_bytes.len()));
        }
        Ok(UnsignedSwap {
            transaction: tx_bytes,
            tx_version: 0,
            last_valid_block_height,
            compute_limit: tx_config.compute_unit_limit,
            priority_fee: tx_config.priority_fee_lamports,
            simulation,
        })
    }

    /// The same instructions encoded as a v1 transaction (see
    /// `execution::tx_v1`). Simulation goes through the raw-bytes RPC path
    /// since `solana_sdk` has no v1 type.
    async fn encode_v1(&self, params: &BuildParams, swap_ixs: SwapInstructions, mut tx_config: TxBuildConfig, blockhash: Hash, last_valid_block_height: u64) -> TradeResult<UnsignedSwap> {
        let user = &params.wallet;
        let budget = |c: &TxBuildConfig| V1Budget { compute_unit_limit: c.compute_unit_limit, priority_fee_lamports: c.priority_fee_lamports };
        let instructions = assemble_instructions(&swap_ixs, &tx_config)?;
        let mut tx_bytes = encode_unsigned_v1(&instructions, user, blockhash, budget(&tx_config))?;

        let simulation = if params.simulate {
            // at the transaction maximum unless the caller set a limit (see v0)
            let sim_bytes = if params.compute_limit.is_none() {
                let max = TxBuildConfig { compute_unit_limit: MAX_COMPUTE_UNITS, ..tx_config.clone() };
                encode_unsigned_v1(&instructions, user, blockhash, budget(&max))?
            } else {
                tx_bytes.clone()
            };
            match simulate_raw(&self.rpc, &sim_bytes).await {
                Ok(sim) => {
                    if params.compute_limit.is_none() && sim.success && sim.units_consumed > 0 {
                        tx_config.compute_unit_limit = cu_with_headroom(sim.units_consumed);
                        tx_bytes = encode_unsigned_v1(&instructions, user, blockhash, budget(&tx_config))?;
                    }
                    Some(Simulation { success: sim.success, units_consumed: sim.units_consumed, error: sim.error, logs: sim.logs })
                }
                Err(e) => {
                    tracing::warn!(error = %e, "v1 simulation RPC call failed");
                    Some(Simulation { success: false, units_consumed: 0, error: Some(format!("simulation RPC call failed: {e}")), logs: vec![] })
                }
            }
        } else {
            None
        };

        Ok(UnsignedSwap {
            transaction: tx_bytes,
            tx_version: 1,
            last_valid_block_height,
            compute_limit: tx_config.compute_unit_limit,
            priority_fee: tx_config.priority_fee_lamports,
            simulation,
        })
    }

    /// The route's instructions, wrapped in the router, with the tip last,
    /// and the compute budget they get.
    async fn instructions(&self, route: &Route, params: &BuildParams) -> TradeResult<(SwapInstructions, TxBuildConfig)> {
        let user = &params.wallet;
        let n = route.hops.len();
        if n == 0 {
            return Err(TradeError::Validation("quote.routes is empty".into()));
        }
        if n > MAX_HOPS {
            return Err(TradeError::Validation(format!("unsupported routes length: {n} (max {MAX_HOPS})")));
        }
        let swap_ixs = if n == 1 { self.single_hop_ixs(route, user).await? } else { self.multi_hop_ixs(route, user).await? };

        // Wrap ALL swaps in flow-router CPI for on-chain fee enforcement.
        let swap_ixs = self.wrap_in_router(swap_ixs, route, user).await?;

        // Priority: caller's compute_limit > simulation (when asked) > hop-based default
        let priority_fee = params.priority_fee.unwrap_or(DEFAULT_PRIORITY_FEE);
        let compute_limit = match params.compute_limit {
            Some(cu) => cu,
            None => {
                let by_hops = match n {
                    3 => 800_000,
                    2 => 600_000,
                    _ => 400_000,
                };
                // A Meteora DLMM or CLMM hop's cost grows with the bins / tick
                // ranges it walks (half a million CU and more on a long walk):
                // budget the walk its quote made.
                by_hops.max(self.walk_route_compute_units(route))
            }
        };
        let tx_config = TxBuildConfig { compute_unit_limit: compute_limit, priority_fee_lamports: priority_fee };

        // Append tip as the very last instruction (after cleanup)
        let swap_ixs = match &params.tip {
            Some(tip) => {
                if tip.lamports == 0 {
                    return Err(TradeError::Validation("tip lamports must be > 0".into()));
                }
                let mut ixs = swap_ixs;
                ixs.cleanup.push(solana_sdk::system_instruction::transfer(user, &tip.address, tip.lamports));
                ixs
            }
            None => swap_ixs,
        };
        Ok((swap_ixs, tx_config))
    }

    /// Compute units for a route with Meteora DLMM or CLMM hops: each such hop's
    /// estimate from its own walk (`quote::dlmm::estimate_compute_units`,
    /// `quote::router::clmm_compute_units`) plus 200k per other hop, capped at
    /// the 1.4M transaction maximum. 0 when no hop walks.
    fn walk_route_compute_units(&self, route: &Route) -> u32 {
        let mut total: u32 = 0;
        let mut any = false;
        for h in &route.hops {
            let est = match h.pool_type {
                PoolType::MeteoraDlmm => crate::quote::dlmm::estimate_compute_units(&h.pool, &h.input_mint, h.amount_in),
                PoolType::RaydiumCl | PoolType::PancakeSwap | PoolType::Orca | PoolType::Byreal | PoolType::DefiTunaFusion => {
                    crate::quote::router::clmm_compute_units(&self.registry, &self.cache, &h.pool, &h.input_mint, h.amount_in)
                }
                _ => None,
            };
            any |= est.is_some();
            total = total.saturating_add(est.unwrap_or(200_000));
        }
        if any { total.min(MAX_COMPUTE_UNITS) } else { 0 }
    }

    /// Wrap ALL swap instructions in the flow-router CPI for on-chain fee enforcement.
    /// Every swap must go through the router — no unwrapped swaps allowed.
    ///
    /// Fee is ALWAYS taken from the OUTPUT token, same as Jupiter.
    /// Treasury + referral ATAs get an idempotent create instruction until an
    /// RPC read confirms them (the user pays the rent once).
    async fn wrap_in_router(&self, ixs: SwapInstructions, route: &Route, user: &Pubkey) -> TradeResult<SwapInstructions> {
        let router = self.router.as_ref().ok_or_else(|| {
            TradeError::Execution("router not configured — all swaps must route through the fee wrapper".into())
        })?;

        let input_mint = route.input_mint;
        let output_mint = route.output_mint;
        let fee_mint = &output_mint;

        let input_tp = self.token_program(&input_mint).await?;
        let output_tp = self.token_program(&output_mint).await?;
        let fee_tp = output_tp;
        self.check_fee_transferable(router, &output_mint, output_tp).await?;

        let user_input_ata = spl_associated_token_account::get_associated_token_address_with_program_id(user, &input_mint, &input_tp);
        let user_output_ata = spl_associated_token_account::get_associated_token_address_with_program_id(user, &output_mint, &output_tp);

        // Zero-fee router: it never reads the fee-account slots, so pass the
        // treasury wallet itself and create nothing (saves the rent and the
        // existence check per mint).
        let zero_fee = router.fee_bps == 0;
        let protocol_fee_acct = if zero_fee { router.treasury_wallet } else { router.fee_account_for_mint(fee_mint, &fee_tp) };
        let referral_ata = if zero_fee { None } else { router.referral_account_for_mint(fee_mint, &fee_tp) };

        // Auto-create treasury + referral ATAs unless they are KNOWN to exist
        // on-chain. The known set is a positive cache filled only after an RPC
        // read confirmed the account: the builder returns UNSIGNED transactions
        // that the caller may never send, so "we emitted a create instruction
        // once" proves nothing — marking the ATA known at build time left every
        // later swap on that mint without the create, and the router then failed
        // with `protocol fee account data too short` (InvalidAccount, 6).
        let mut fee_setup = Vec::new();
        if !zero_fee && !self.fee_account_exists(&protocol_fee_acct).await {
            fee_setup.push(spl_associated_token_account::instruction::create_associated_token_account_idempotent(
                user, &router.treasury_wallet, fee_mint, &fee_tp,
            ));
        }
        if let (Some(wallet), Some(r_ata)) = (&router.referral_wallet, &referral_ata) {
            if !self.fee_account_exists(r_ata).await {
                fee_setup.push(spl_associated_token_account::instruction::create_associated_token_account_idempotent(
                    user, wallet, fee_mint, &fee_tp,
                ));
            }
        }

        let num_hops = route.hops.len();
        // A hop may take more than one CPI (a native-SOL venue wraps its output
        // for the router), never fewer.
        if ixs.swap.len() < num_hops {
            return Err(TradeError::Execution(format!("route has {} hops but {} swap instructions", num_hops, ixs.swap.len())));
        }

        // Build token account list: [input, intermediate_1..N-1, output]
        let mut token_accounts = vec![user_input_ata];
        for hop in &route.hops[..num_hops - 1] {
            let bridge_mint = hop.output_mint;
            let bridge_tp = self.token_program(&bridge_mint).await?;
            token_accounts.push(spl_associated_token_account::get_associated_token_address_with_program_id(user, &bridge_mint, &bridge_tp));
        }
        // The router wants one account per CPI boundary but reads only the last
        // (output) one; extra CPIs get the output account as a placeholder.
        token_accounts.extend(std::iter::repeat_n(user_output_ata, ixs.swap.len() - num_hops));
        token_accounts.push(user_output_ata);

        let router_ix = wrap_swap(
            router,
            user,
            &token_accounts,
            &protocol_fee_acct,
            referral_ata.as_ref(),
            &ixs.swap,
            route.amount_in,
            route.minimum_out,
            &fee_tp,
            fee_mint,
        )?;

        let mut setup = fee_setup;
        setup.extend(ixs.setup);
        Ok(SwapInstructions { setup, swap: vec![router_ix], cleanup: ixs.cleanup })
    }

    /// The router moves its fee out of the user's output account after the swap
    /// and passes no transfer-hook accounts: an output mint whose transfer hook
    /// has a program set cannot pay that fee, so the route is refused up front.
    async fn check_fee_transferable(&self, router: &RouterConfig, output_mint: &Pubkey, output_tp: Pubkey) -> TradeResult<()> {
        if router.fee_bps == 0 || output_tp != TOKEN_2022_PROGRAM_ID {
            return Ok(());
        }
        if !crate::pool::mints::is_known(output_mint) {
            crate::pool::mints::ensure_mint_info(&self.rpc, &[*output_mint]).await;
        }
        if crate::pool::mints::has_transfer_hook(output_mint) {
            return Err(TradeError::Validation(format!(
                "output mint {output_mint} has a Token-2022 transfer hook; the router cannot pass the hook's \
                 accounts when it collects its fee from the output"
            )));
        }
        Ok(())
    }

    /// True when the fee ATA exists on-chain. Positive results are kept in the
    /// known set (an ATA is never closed by us); negatives cost one
    /// `getAccountInfo` per build until the first executed swap creates it.
    async fn fee_account_exists(&self, ata: &Pubkey) -> bool {
        if self.known_fee_accounts.contains(ata) {
            return true;
        }
        match self.rpc.get_account(ata).await {
            Ok(acct) if acct.data.len() >= 64 => {
                self.known_fee_accounts.insert(*ata);
                true
            }
            _ => false,
        }
    }

    /// Token program of a mint: the known map first, else RPC (then known).
    async fn token_program(&self, mint: &Pubkey) -> TradeResult<Pubkey> {
        if *mint == SOL_NATIVE_MINT {
            return Ok(TOKEN_PROGRAM_ID);
        }
        // mint owner is immutable, so this never goes stale
        if let Some(tp) = self.mint_programs.get(mint) {
            return Ok(*tp);
        }
        let tp = crate::pool::fetcher::get_mint_token_program(&self.rpc, mint).await?;
        self.mint_programs.insert(*mint, tp);
        Ok(tp)
    }

    /// Pool state for swap building: cache hit, else RPC fetch + cache. For a
    /// pump.fun AMM pool whose buyback remaining-accounts are still unresolved
    /// (inline Geyser parse, or a pool with no swap at fetch time) this resolves
    /// them now and writes the enriched state back, so the resolve happens once
    /// per pool rather than once per build.
    async fn load_pool_state(&self, pool_type: PoolType, pool_address: &Pubkey) -> TradeResult<PoolState> {
        let mut pool_state = match self.cache.get(pool_address) {
            Some(s) => s,
            None => {
                let s = fetch_pool_state(&self.rpc, pool_type, pool_address).await?;
                self.cache.insert(*pool_address, s.clone());
                s
            }
        };
        let mut dirty = false;
        if pool_state.needs_pamm_fee_accounts() && !crate::execution::amms::pumpfun_amm::recipients_loaded() {
            // else: leave it — the executor refuses with a clear error, and the
            // next build retries the resolve (the pool may have a swap by then).
            dirty |= ensure_pamm_fee_accounts(&self.rpc, &mut pool_state).await;
        }
        // A pAMM buy is exact-output against the reserves we hold. With Geyser an
        // active pool's entry is re-inserted on every change, so it is fresh; a
        // quiet pool, or any pool without Geyser (blockSubscribe fallback), ages —
        // and stale reserves on a moving pool revert with ExceededSlippage (6004).
        // Stale state (no Geyser, or a quiet pool) is re-read before building:
        // reserves for pAMM, the whole state elsewhere (CLMM tick_current drives the
        // tick-array accounts — a stale one is "Invalid first tick array").
        if self.cache.get_with_age(pool_address).is_some_and(|age| age > POOL_MAX_AGE) {
            let refreshed = if pool_type == PoolType::PumpFunAmm {
                refresh_pamm_reserves(&self.rpc, &mut pool_state).await
            } else {
                fetch_pool_state(&self.rpc, pool_type, pool_address).await.map(|mut fresh| {
                    fresh.carry_over_pamm_fee_accounts(&pool_state);
                    pool_state = fresh;
                })
            };
            match refreshed {
                Ok(()) => dirty = true,
                Err(e) => tracing::warn!(pool = %pool_address, error = %e, "pool refresh failed — using cached state"),
            }
        }
        if dirty {
            self.cache.insert(*pool_address, pool_state.clone());
        }
        // DLMM: the executor picks bin arrays + bitmap extension from the pair's
        // bins in memory (normally loaded by the quote that preceded this swap)
        if pool_type == PoolType::MeteoraDlmm && !crate::quote::dlmm::BINS.contains_key(pool_address) {
            if let Err(e) = crate::pool::bins::load_dlmm_bins(&self.rpc, &pool_state).await {
                tracing::warn!(pool = %pool_address, error = %e, "dlmm bin arrays unreadable — swap built from the pair's own bitmap");
            }
        }
        Ok(pool_state)
    }

    /// A one-hop route: the venue's instructions as they stand, with the
    /// route minimum as the DEX floor.
    async fn single_hop_ixs(&self, route: &Route, user: &Pubkey) -> TradeResult<SwapInstructions> {
        let hop = &route.hops[0];
        let pool_state = self.load_pool_state(hop.pool_type, &hop.pool).await?;
        let input_token_program = self.token_program(&hop.input_mint).await?;
        let output_token_program = self.token_program(&hop.output_mint).await?;

        let order = SwapOrder {
            pool_address: hop.pool,
            pool_type: hop.pool_type,
            input_mint: hop.input_mint,
            output_mint: hop.output_mint,
            amount_in: hop.amount_in,
            min_amount_out: route.minimum_out,
            user: *user,
            input_token_program,
            output_token_program,
        };
        let executor = AmmExecutorType::from_pool_type(hop.pool_type)?;
        let mut ixs = executor.build_swap_ix(&order, &pool_state)?;
        prune_missing_tick_arrays(&self.rpc, &mut ixs, hop.pool_type, &order.pool_address).await?;
        Ok(ixs)
    }

    /// A two- or three-hop route. The first hop spends the route's input and
    /// every later hop exactly what the previous one guarantees; every hop but
    /// the last carries its own guaranteed output as its floor and the last
    /// the route minimum, each at least 1. Setups, swaps and cleanups are
    /// concatenated in hop order, then tidied (see `tidy_multihop`).
    async fn multi_hop_ixs(&self, route: &Route, user: &Pubkey) -> TradeResult<SwapInstructions> {
        let hops = &route.hops;
        let last = hops.len() - 1;
        for i in 1..hops.len() {
            if hops[i - 1].output_mint != hops[i].input_mint {
                return Err(TradeError::Validation(format!("hop{i} output_token must match hop{} input_token", i + 1)));
            }
        }

        let mut states = Vec::with_capacity(hops.len());
        for hop in hops {
            states.push(self.load_pool_state(hop.pool_type, &hop.pool).await?);
        }
        // token programs of input, bridges, output
        let mut programs = vec![self.token_program(&hops[0].input_mint).await?];
        for hop in hops {
            programs.push(self.token_program(&hop.output_mint).await?);
        }

        let mut setups = Vec::with_capacity(hops.len());
        let mut swap = Vec::new();
        let mut cleanup = Vec::new();
        let mut unwrapped = false;
        for (i, hop) in hops.iter().enumerate() {
            let order = SwapOrder {
                pool_address: hop.pool,
                pool_type: hop.pool_type,
                input_mint: hop.input_mint,
                output_mint: hop.output_mint,
                // A later hop can only spend what the previous one is GUARANTEED
                // to deliver: the quoted output less the route's slippage.
                // Spending the exact quote fails with "insufficient funds"
                // whenever a hop lands a hair short; the surplus stays with the user.
                amount_in: if i == 0 { hop.amount_in } else { guaranteed(hops[i - 1].amount_out, route.slippage_bps) },
                // The last hop was priced on that guaranteed input, so the
                // route's minimum is also its floor (the router re-checks it).
                min_amount_out: if i == last { route.minimum_out.max(1) } else { hop_floor(hop.amount_out, route.slippage_bps) },
                user: *user,
                input_token_program: programs[i],
                output_token_program: programs[i + 1],
            };
            let executor = AmmExecutorType::from_pool_type(hop.pool_type)?;
            let mut ixs = executor.build_swap_ix(&order, &states[i])?;
            prune_missing_tick_arrays(&self.rpc, &mut ixs, hop.pool_type, &order.pool_address).await?;
            if i == last {
                unwrapped = unwrap_for_native_sol_hop(hop.pool_type, &hop.input_mint, &mut ixs, user);
            }
            setups.push(ixs.setup);
            swap.extend(ixs.swap);
            cleanup.extend(ixs.cleanup);
        }
        if unwrapped {
            drop_wsol_close(&mut cleanup, user);
        }
        let mut setups = setups.into_iter();
        let first = setups.next().unwrap_or_default();
        let (setup, cleanup) = tidy_multihop(first, setups.collect(), cleanup, user);
        Ok(SwapInstructions { setup, swap, cleanup })
    }
}

/// Solana's transaction size limit (one IPv6 MTU packet).
pub const MAX_TX_BYTES: usize = 1232;

/// Compute-unit ceiling of one transaction.
const MAX_COMPUTE_UNITS: u32 = 1_400_000;

/// Priority fee in lamports when the caller names none.
const DEFAULT_PRIORITY_FEE: u64 = 5_000;

/// Cached pool state older than this is re-read before a swap is built.
const POOL_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(3);

fn oversize_v0(len: usize) -> TradeError {
    TradeError::Validation(format!(
        "transaction is {len} bytes, over the {MAX_TX_BYTES}-byte limit — the route's accounts are not \
         covered by the configured lookup tables; quote with direct_only=true, or request \
         tx_version=1 (4096-byte v1 transactions, no lookup tables)"
    ))
}

/// Multi-hop assembly hygiene. Each hop's executor is built as if it stood
/// alone, so when SOL is the bridge: hop N (output SOL) and hop N+1 (input
/// SOL) both queue a `close_account` on the user's WSOL ATA (the second one
/// fails with InvalidAccountData on an already-closed account), and hop N+1
/// funds the WSOL ATA from the payer's lamports although hop N just delivered
/// the WSOL — the payer would need the whole bridge amount spare. Drop the
/// funding of later hops and any exact-duplicate instruction.
fn tidy_multihop(setup: Vec<Instruction>, later_hop_setups: Vec<Vec<Instruction>>, cleanup: Vec<Instruction>, user: &Pubkey) -> (Vec<Instruction>, Vec<Instruction>) {
    let wsol_ata = spl_associated_token_account::get_associated_token_address(user, &SOL_NATIVE_MINT);
    let system_program = solana_sdk::system_program::id();
    let is_wsol_funding = |ix: &Instruction| {
        (ix.program_id == system_program && ix.accounts.get(1).is_some_and(|a| a.pubkey == wsol_ata))
            || (ix.program_id == TOKEN_PROGRAM_ID && ix.data == [17u8] && ix.accounts.first().is_some_and(|a| a.pubkey == wsol_ata))
    };
    let mut all_setup = setup;
    for later in later_hop_setups {
        all_setup.extend(later.into_iter().filter(|ix| !is_wsol_funding(ix)));
    }
    (dedupe_instructions(all_setup), dedupe_instructions(cleanup))
}

/// DEX-level floor of an intermediate hop: exactly what the next hop spends,
/// so a short hop fails here with the venue's slippage error instead of as
/// "insufficient funds" one hop later. Never 0 — pump.fun AMM rejects a zero
/// minimum on `buy_exact_quote_in` (6001 ZeroBaseAmount), which is also the
/// instruction a sell into a SOL-base pool uses.
fn hop_floor(hop_out: u64, slippage_bps: u16) -> u64 {
    guaranteed(hop_out, slippage_bps).max(1)
}

/// pump.fun bonding spends NATIVE SOL; as a later hop the SOL arrives as WSOL
/// from the previous hop, so the WSOL account is closed (unwrapped into the
/// payer) inside the router, right before the buy. Returns true when it did.
fn unwrap_for_native_sol_hop(pool_type: PoolType, input_mint: &Pubkey, ixs: &mut SwapInstructions, user: &Pubkey) -> bool {
    if pool_type != PoolType::PumpFun || *input_mint != SOL_NATIVE_MINT {
        return false;
    }
    let wsol_ata = spl_associated_token_account::get_associated_token_address(user, &SOL_NATIVE_MINT);
    match spl_token::instruction::close_account(&TOKEN_PROGRAM_ID, &wsol_ata, user, user, &[]) {
        Ok(close) => {
            ixs.swap.insert(0, close);
            true
        }
        Err(_) => false,
    }
}

/// The WSOL account was closed mid-route: a second close would fail.
fn drop_wsol_close(cleanup: &mut Vec<Instruction>, user: &Pubkey) {
    let wsol_ata = spl_associated_token_account::get_associated_token_address(user, &SOL_NATIVE_MINT);
    cleanup.retain(|ix| !(ix.program_id == TOKEN_PROGRAM_ID && ix.data == [9u8] && ix.accounts.first().is_some_and(|a| a.pubkey == wsol_ata)));
}

/// Raydium CLMM / PancakeSwap / Byreal swaps carry the current tick array plus the next
/// two in the swap direction as remaining accounts. A neighbouring array that
/// no LP has ever touched does not exist on chain, and passing it fails the
/// whole swap with `AccountOwnedByWrongProgram` (owner = System). One
/// `getMultipleAccounts` per swap prunes the missing neighbours; the first
/// array (holding the current tick) must exist.
async fn prune_missing_tick_arrays(rpc: &RpcClient, ixs: &mut SwapInstructions, pool_type: PoolType, pool: &Pubkey) -> TradeResult<()> {
    if !matches!(pool_type, PoolType::RaydiumCl | PoolType::PancakeSwap | PoolType::Byreal) {
        return Ok(());
    }
    // With the pool's ticks in memory the executor already passed exactly the
    // initialised arrays the program checks — nothing to prune.
    if ticks_loaded(pool) {
        return Ok(());
    }
    let Some(ix) = ixs.swap.first_mut() else { return Ok(()) };
    let n = ix.accounts.len();
    if n < 3 {
        return Ok(());
    }
    let tail: Vec<Pubkey> = ix.accounts[n - 3..].iter().map(|a| a.pubkey).collect();
    let infos = rpc.get_multiple_accounts(&tail).await.map_err(|e| TradeError::Rpc(format!("tick array lookup: {e}")))?;
    if infos[0].is_none() {
        return Err(TradeError::Execution("current tick array account does not exist — pool state is stale".into()));
    }
    let keep: Vec<bool> = infos.iter().map(|a| a.is_some()).collect();
    let mut idx = 0;
    ix.accounts = ix
        .accounts
        .iter()
        .cloned()
        .filter(|_| {
            let i = idx;
            idx += 1;
            i < n - 3 || keep[i - (n - 3)]
        })
        .collect();
    Ok(())
}

fn ticks_loaded(pool: &Pubkey) -> bool {
    crate::quote::clmm::TICKS.get(pool).map(|t| !t.initialized_arrays.is_empty()).unwrap_or(false)
}

fn dedupe_instructions(ixs: Vec<Instruction>) -> Vec<Instruction> {
    let mut out: Vec<Instruction> = Vec::with_capacity(ixs.len());
    for ix in ixs {
        if !out.iter().any(|o| o.program_id == ix.program_id && o.data == ix.data && o.accounts.iter().map(|a| a.pubkey).eq(ix.accounts.iter().map(|a| a.pubkey))) {
            out.push(ix);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quote::types::RouteStep;

    const SOL: &str = "So11111111111111111111111111111111111111112";
    const USDC: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
    const TOKEN: &str = "6FH1oopsRWjnSRnyYpU1cuzKBrQfpap6Gr5wMkXAuWaz";

    fn step(pool: &str, dex: &str, input: &str, output: &str, amount_in: &str, amount_out: &str) -> RouteStep {
        RouteStep {
            pool: PoolRoute {
                pool_address: pool.into(),
                dex: dex.into(),
                input_token: input.into(),
                output_token: output.into(),
                amount_in: amount_in.into(),
                amount_out: amount_out.into(),
                fee: "0".into(),
                fee_token: input.into(),
            },
            percent: 100,
        }
    }

    fn two_hop() -> QuoteResponse {
        QuoteResponse {
            input_token: USDC.into(),
            amount_in: "100000".into(),
            output_token: TOKEN.into(),
            amount_out: "800".into(),
            minimum_out: "792".into(),
            mode: "ExactIn".into(),
            slippage_bps: 100,
            price_impact: "0".into(),
            routes: vec![
                step("Czfq3xZZDmsdGdUyrNLtRhGc47cXcZtLG4crryfu44zE", "Orca", USDC, SOL, "100000", "1000000"),
                step("6cPfRuSp8L7f1TMt3vtKhqYYuHDoHZTHGNzQ6hRABtx6", "PumpFun AMM", SOL, TOKEN, "990000", "800"),
            ],
            slot: 0,
            quote_time_ms: 0.0,
            platform_fee: None,
        }
    }

    fn refusal(q: &QuoteResponse) -> String {
        match Route::from_quote(q) {
            Err(TradeError::Validation(m)) => m,
            other => panic!("expected a validation error, got {other:?}"),
        }
    }

    // open-source/trades-solana/quote-and-swap-api.R29, R30
    #[test]
    fn native_sol_hops_wrap_the_guaranteed_amount_and_unwrap_before_a_buy() {
        let user = Pubkey::new_unique();
        // pump.fun selling into the SOL bridge wraps its floor: what hop 2 will spend
        assert_eq!(hop_floor(1_000_000, 300), 970_000);
        // pump.fun buying from the SOL bridge: WSOL unwrapped first, inside the router
        let buy = Instruction { program_id: crate::constants::PUMP_FUN_PROG_ID, accounts: vec![], data: vec![1] };
        let mut ixs = SwapInstructions { setup: vec![], swap: vec![buy], cleanup: vec![] };
        assert!(!unwrap_for_native_sol_hop(PoolType::MeteoraDbc, &SOL_NATIVE_MINT, &mut ixs, &user));
        assert!(unwrap_for_native_sol_hop(PoolType::PumpFun, &SOL_NATIVE_MINT, &mut ixs, &user));
        let wsol = spl_associated_token_account::get_associated_token_address(&user, &SOL_NATIVE_MINT);
        assert_eq!((ixs.swap.len(), ixs.swap[0].data.as_slice(), ixs.swap[0].accounts[0].pubkey), (2, [9u8].as_slice(), wsol));
        // ... so the route's cleanup must not close it again
        let other = Pubkey::new_unique();
        let mut cleanup = vec![
            spl_token::instruction::close_account(&TOKEN_PROGRAM_ID, &wsol, &user, &user, &[]).unwrap(),
            spl_token::instruction::close_account(&TOKEN_PROGRAM_ID, &other, &user, &user, &[]).unwrap(),
        ];
        drop_wsol_close(&mut cleanup, &user);
        assert_eq!(cleanup.len(), 1);
        assert_eq!(cleanup[0].accounts[0].pubkey, other);
    }

    // open-source/trades-solana/quote-and-swap-api.R43
    #[test]
    fn a_quote_becomes_a_typed_route() {
        let r = Route::from_quote(&two_hop()).unwrap();
        assert_eq!((r.amount_in, r.minimum_out, r.slippage_bps, r.hops.len()), (100_000, 792, 100, 2));
        assert_eq!((r.hops[0].pool_type, r.hops[1].pool_type), (PoolType::Orca, PoolType::PumpFunAmm));
        assert_eq!((r.hops[0].amount_out, r.hops[1].amount_in), (1_000_000, 990_000));
        assert_eq!(r.hops[0].output_mint, r.hops[1].input_mint);
    }

    // open-source/trades-solana/quote-and-swap-api.R19, R43
    #[test]
    fn routes_of_no_hops_or_more_than_three_are_refused() {
        let mut q = two_hop();
        q.routes.clear();
        assert_eq!(refusal(&q), "quote.routes is empty");
        let mut q = two_hop();
        let extra = q.routes[1].clone();
        q.routes.extend([extra.clone(), extra]);
        assert_eq!(refusal(&q), "unsupported routes length: 4 (max 3)");
    }

    // open-source/trades-solana/quote-and-swap-api.R20, R43
    #[test]
    fn hops_must_chain_and_spent_amounts_must_parse() {
        let mut q = two_hop();
        q.routes[1].pool.input_token = USDC.into();
        assert_eq!(refusal(&q), "hop1 output_token must match hop2 input_token");
        let mut q = two_hop();
        q.routes[0].pool.amount_out = "lots".into();
        assert_eq!(refusal(&q), "invalid hop1 amount_out: lots");
        let mut q = two_hop();
        q.minimum_out = "".into();
        assert_eq!(refusal(&q), "invalid minimum_out: ");
        let mut q = two_hop();
        q.routes[1].pool.dex = "Somewhere".into();
        assert_eq!(refusal(&q), "unknown DEX label: Somewhere");
        // single hop: no hop number in the message
        let mut q = two_hop();
        q.routes.truncate(1);
        q.routes[0].pool.pool_address = "nope".into();
        assert_eq!(refusal(&q), "invalid pool_address: nope");
    }

    // open-source/trades-solana/quote-and-swap-api.R30: later hops spend the previous hop's guaranteed output
    #[test]
    fn amounts_that_size_no_hop_default_to_zero() {
        let mut q = two_hop();
        q.amount_in = "?".into();
        q.routes[1].pool.amount_in = "?".into();
        q.routes[1].pool.amount_out = "?".into();
        let r = Route::from_quote(&q).unwrap();
        assert_eq!((r.amount_in, r.hops[1].amount_in, r.hops[1].amount_out), (0, 0, 0));
    }
}
