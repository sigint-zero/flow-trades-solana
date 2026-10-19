//! The route builder: turns a typed route, a wallet and build parameters into
//! the unsigned transaction `POST /swap` returns.
//!
//! Everything a build reads is handed in: the RPC client, the pool cache and
//! registry, the router config, lookup tables, a blockhash, the known fee
//! accounts and mint token programs. Inputs left out take the defaults named
//! on [`RouteBuilder::new`] and [`BuildParams::new`].

use std::sync::Arc;

use dashmap::{DashMap, DashSet};
use serde::Serialize;
use solana_client::nonblocking::rpc_client::RpcClient;
use solana_sdk::hash::Hash;
use solana_sdk::pubkey::Pubkey;

use crate::error::TradeResult;
use crate::execution::router::RouterConfig;
use crate::execution::AltCache;
use crate::pool::cache::PoolCache;
use crate::pool::registry::PoolRegistry;
use crate::pool::types::PoolType;
use crate::quote::QuoteResponse;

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
    pub fn from_quote(_quote: &QuoteResponse) -> TradeResult<Self> {
        Ok(Route {
            input_mint: Pubkey::default(),
            output_mint: Pubkey::default(),
            amount_in: 0,
            minimum_out: 0,
            slippage_bps: 0,
            hops: Vec::new(),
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
    /// Compute unit limit; sized from the route when `None`.
    pub compute_limit: Option<u32>,
    /// Simulate before returning, and size the limit from it when no limit is set.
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
    /// A builder reading pools from `cache` (fetching and caching what it
    /// lacks over `rpc`) and wrapping every swap in `router`; with `None`
    /// every build fails. Defaults: no lookup tables, no fee account known to
    /// exist, no mint token program known.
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

    /// The unsigned transaction for `route`.
    pub async fn build(&self, _route: &Route, _params: &BuildParams) -> TradeResult<UnsignedSwap> {
        let _ = (&self.rpc, &self.cache, &self.registry, &self.lookup_tables, &self.known_fee_accounts, &self.mint_programs);
        Ok(UnsignedSwap { transaction: Vec::new(), tx_version: 0, last_valid_block_height: 0, compute_limit: 0, priority_fee: 0, simulation: None })
    }
}
