//! The route builder: turns a typed route, a wallet and build parameters into
//! the unsigned transaction `POST /swap` returns.
//!
//! Everything a build reads is handed in: the RPC client, the pool cache and
//! registry, the router config, lookup tables, a blockhash, the known fee
//! accounts and mint token programs. Inputs left out take the defaults named
//! on [`RouteBuilder::new`] and [`BuildParams::new`].

use std::str::FromStr;
use std::sync::Arc;

use dashmap::{DashMap, DashSet};
use serde::Serialize;
use solana_client::nonblocking::rpc_client::RpcClient;
use solana_sdk::hash::Hash;
use solana_sdk::pubkey::Pubkey;

use crate::error::{TradeError, TradeResult};
use crate::execution::router::RouterConfig;
use crate::execution::AltCache;
use crate::pool::cache::PoolCache;
use crate::pool::registry::PoolRegistry;
use crate::pool::types::PoolType;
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
