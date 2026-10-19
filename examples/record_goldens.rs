//! Records the golden `/swap` builds under `tests/fixtures/golden/`.
//!
//! Every RPC response the server reads while it quotes and builds a route is
//! captured by a recording `RpcSender` around the real HTTP sender, and stored
//! with the route and the unsigned transaction `/swap` returned for it, so
//! `tests/golden_builds.rs` can rebuild each one offline and compare bytes.
//!
//! ```bash
//! RPC_URL=https://api.mainnet-beta.solana.com \
//!   cargo run --example record_goldens -- --write tests/fixtures/golden
//! cargo run --example record_goldens -- --probe [case ...]   # quote + build, write nothing
//! cargo run --example record_goldens -- --discover <program id> [n]   # pools its last n swaps used
//! cargo run --example record_goldens -- --describe <pool type> <pool> ...   # their mints
//! ```
//!
//! Re-record only together with a version bump: the goldens pin the bytes a
//! route builds to.

use std::str::FromStr;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};
use solana_client::client_error::{ClientError, ClientErrorKind};
use solana_client::nonblocking::rpc_client::RpcClient;
use solana_client::rpc_request::{RpcError, RpcRequest};
use solana_client::rpc_sender::{RpcSender, RpcTransportStats};
use solana_rpc_client::http_sender::HttpSender;
use solana_rpc_client::rpc_client::RpcClientConfig;
use solana_sdk::commitment_config::CommitmentConfig;
use solana_sdk::hash::Hash;
use solana_sdk::pubkey::Pubkey;

use flow_trades::api::swap::{handle_swap, SwapRequest};
use flow_trades::api::{AppState, Metrics};
use flow_trades::constants::{FLOW_ROUTER_PROGRAM_ID, SOL_NATIVE_MINT, USDC_MINT, USDT_MINT};
use flow_trades::execution::router::{config_pda, RouterConfig};
use flow_trades::execution::AltCache;
use flow_trades::pool::cache::PoolCache;
use flow_trades::pool::registry::{PoolEntry, PoolRegistry};
use flow_trades::pool::types::PoolType;
use flow_trades::quote::types::QuoteRequest;
use flow_trades::quote::Quoter;
use flow_trades::storage::sqlite::PoolDb;
use flow_trades::stream::account_mirror::AccountMirror;
use flow_trades::stream::blockhash::BlockhashCache;
use flow_trades::stream::StreamStats;

/// The wallet every golden is built for; it holds SOL and USDC.
const WALLET: &str = "6TwqjGNQ8c2aUHvbpAjMd4bdHdone9CTrz3c8S71E2WW";
/// Fixed so the bytes do not depend on when a golden was recorded.
const BLOCKHASH: [u8; 32] = *b"flow-trades golden build hash 01";
const LAST_VALID_BLOCK_HEIGHT: u64 = 400_000_000;
const PRIORITY_FEE: u64 = 10_000;
const COMPUTE_LIMIT: u32 = 1_000_000;
/// A second deployment, which speaks the `TransferChecked` layout.
const TRANSFER_CHECKED_ROUTER: &str = "FLorgvPfcfirXaKvuFTDgeqZoDAMXAymZcnfNDK4mmGj";
/// Integrator wallet for the referral cases.
const REFERRAL: &str = "7AakHWVQ42d1FyaG7pqvE9ArmhWUpcpvd4yhKKd2dBnt";
const TIP: &str = "96gYZGLnJYVFmbjzopPSU6QiEV5fGqZNyN9nmNhvrZU5";

/// One RPC exchange as the client saw it.
#[derive(Clone)]
struct Exchange {
    method: String,
    params: Value,
    outcome: Result<Value, (i64, String)>,
}

impl Exchange {
    fn to_json(&self) -> Value {
        match &self.outcome {
            Ok(result) => json!({ "method": self.method, "params": self.params, "result": result }),
            Err((code, message)) => json!({ "method": self.method, "params": self.params, "error": { "code": code, "message": message } }),
        }
    }
}

/// Forwards to the real sender and keeps every exchange. A transport failure
/// aborts the recording: its message carries the endpoint, which must never
/// reach a fixture.
struct RecordingSender {
    inner: HttpSender,
    log: Arc<Mutex<Vec<Exchange>>>,
}

#[async_trait]
impl RpcSender for RecordingSender {
    async fn send(&self, request: RpcRequest, params: Value) -> solana_client::client_error::Result<Value> {
        let method = request.to_string();
        let res = self.inner.send(request, params.clone()).await;
        let outcome = match &res {
            Ok(v) => Ok(v.clone()),
            Err(ClientError { kind: ClientErrorKind::RpcError(RpcError::RpcResponseError { code, message, .. }), .. }) => Err((*code, message.clone())),
            Err(_) => {
                eprintln!("transport failure on {method}; nothing recorded, run again");
                std::process::exit(2);
            }
        };
        self.log.lock().unwrap().push(Exchange { method, params, outcome });
        res
    }

    fn get_transport_stats(&self) -> RpcTransportStats {
        self.inner.get_transport_stats()
    }

    fn url(&self) -> String {
        "recording".into()
    }
}

fn pk(s: &str) -> Pubkey {
    Pubkey::from_str(s).unwrap()
}

/// A route to record: the pools the registry holds, the quote asked for, and
/// the `/swap` options.
struct Case {
    name: &'static str,
    pools: Vec<(&'static str, PoolType, Pubkey, Pubkey)>,
    input: Pubkey,
    output: Pubkey,
    amount: u64,
    slippage_bps: u16,
    hops: usize,
    router: Pubkey,
    referral: Option<Pubkey>,
    tip: Option<(Pubkey, u64)>,
    /// Fixed priority fee and compute limit; without, the builder's defaults.
    fixed_budget: bool,
    tx_version: Option<u8>,
}

/// A direct case with its name filled in by the caller.
fn direct_case(pool: &'static str, pool_type: PoolType, input: Pubkey, output: Pubkey, amount: u64) -> Case {
    direct("", pool, pool_type, input, output, amount)
}

fn direct(name: &'static str, pool: &'static str, pool_type: PoolType, input: Pubkey, output: Pubkey, amount: u64) -> Case {
    Case { name, pools: vec![(pool, pool_type, input, output)], input, output, amount, slippage_bps: 100, hops: 1, router: FLOW_ROUTER_PROGRAM_ID, referral: None, tip: None, fixed_budget: true, tx_version: None }
}

const SOL_IN: u64 = 10_000_000;
const USDC_IN: u64 = 100_000;

fn cases() -> Vec<Case> {
    let sol = SOL_NATIVE_MINT;
    let usdc = USDC_MINT;
    let usdt = USDT_MINT;
    vec![
        direct("direct-raydium-v4", "3JDQqSxGF1yjpeStYNRmvXk76ApSGm7uE2onDQpyRvn4", PoolType::RaydiumV4, sol, pk("G9EFgQFiJMu4j38CF8ANRGFpdUVitcUXG51tBLYEpump"), SOL_IN),
        Case { router: pk(TRANSFER_CHECKED_ROUTER), ..direct("direct-raydium-cpmm", "BEdCQzzvEmqtHH946GYsdeideaBYMvt8SZn5eUjKxTjr", PoolType::RaydiumCpmm, sol, pk("25fFYbsxrCUPK2JZv6Bx7znfaiCczhTw3PocgA2dcook"), SOL_IN) },
        direct("direct-raydium-clmm", "3nMFwZXwY1s1M5s8vYAHqd4wGs4iSxXE4LRoUMMYqEgF", PoolType::RaydiumCl, sol, usdt, SOL_IN),
        direct("direct-raydium-launchlab", "6Lc76tcWsCEkydyLriNaeDkUgVekusBVGgQYYDiKRZi1", PoolType::RaydiumLp, sol, pk("D756Z3S31AZMbU4teTu2BWK77neDArFhaPr6eZ7bonk"), SOL_IN),
        direct("direct-pumpfun-bonding", "EPExeA4hZEKnUZM7oA33z4Si28Vv1HoyUrHoVouJDobY", PoolType::PumpFun, sol, pk("EEmcxZaUbgLG9Y1bkvpwuJWyCF5LBj2VQG8dHUWo7jQi"), SOL_IN),
        Case { referral: Some(pk(REFERRAL)), ..direct("direct-pumpfun-amm", "6cPfRuSp8L7f1TMt3vtKhqYYuHDoHZTHGNzQ6hRABtx6", PoolType::PumpFunAmm, sol, pk("6FH1oopsRWjnSRnyYpU1cuzKBrQfpap6Gr5wMkXAuWaz"), SOL_IN) },
        direct("direct-meteora", "BCXjm4FfSoquZQJV5Wcje1g1pSHW2hFMU9wDE98Nyatb", PoolType::Meteora, sol, pk("STrikemJEk2tFVYpg7SMo9nGPrnJ56fHnS1K7PV2fPw"), SOL_IN),
        direct("direct-meteora-dlmm", "HTvjzsfX3yU6BUodCjZ5vZkUrAxMDTrBs3CJaq43ashR", PoolType::MeteoraDlmm, sol, usdc, SOL_IN),
        direct("direct-meteora-damm", "D7Eao1rZAHJbMDcf2Srndkgnk4JHL9VTzKbmU3yLcc1J", PoolType::MeteoraDamm, sol, pk("331uxpeRrjYqXZA3QppWkZRWE2GvxURtXBFwaPNxzSff"), SOL_IN),
        Case { tip: Some((pk(TIP), 10_000)), ..direct("direct-orca", "Czfq3xZZDmsdGdUyrNLtRhGc47cXcZtLG4crryfu44zE", PoolType::Orca, sol, usdc, SOL_IN) },
        direct("direct-fluxbeam", "9SxKNseG9pANJgJbpUfNTLPTWZajvi71ehq8QgCsDWan", PoolType::FluxBeam, usdc, sol, USDC_IN),
        direct("direct-byreal", "86zmTigoureLp9JwS2m8NghfWxbo6SJe1moHLqM2xVkt", PoolType::Byreal, usdc, pk("D6xWgRCSHoMEB5fqPwk3p6Stxirn5ytm2WwboSTTx4oE"), USDC_IN),
        direct("direct-meteora-dbc", "F5LST1PCorHu3BwMkAictmh5uimj2P1wcgMhcuN8jzzY", PoolType::MeteoraDbc, usdc, pk("3o2uAeViasnjpqDhGWbPW7spCNf27YM7hX7EZiMomoon"), USDC_IN),
        direct("direct-defituna-fusion", "7VuKeevbvbQQcxz6N4SNLmuq6PYy4AcGQRDssoqo4t65", PoolType::DefiTunaFusion, sol, usdc, SOL_IN),
        direct("direct-saros", "Djxfn7zWFxFqYgwesXfq8BeAirfXwfhQmNcCousXh7G7", PoolType::Saros, sol, usdc, SOL_IN),
        direct("direct-pancakeswap", "4QU2NpRaqmKMvPSwVKQDeW4V6JFEKJdkzbzdauumD9qN", PoolType::PancakeSwap, usdc, sol, USDC_IN),
        direct("direct-dooar", "5GGvkcqQ1554ibdc18JXiPqR8aJz6WV3JSNShoj32ufT", PoolType::Dooar, usdc, sol, USDC_IN),
        direct("direct-pumpup-bonding", "AQxKPt88jGP1DiwRbqweoo74Yi2o3fMTATAbDDA6BVLT", PoolType::PumpupBonding, sol, pk("9U3FcH1Z3vZFHvN5KrkHHkuJSPKKnBBLpPQ1FkezxAai"), SOL_IN),
    ]
}

fn hop_cases() -> Vec<Case> {
    let sol = SOL_NATIVE_MINT;
    let usdc = USDC_MINT;
    let usdt = USDT_MINT;
    let hops = |name, pools: Vec<(&'static str, PoolType, Pubkey, Pubkey)>, input, output, amount| {
        let hops = pools.len();
        Case { name, pools, input, output, amount, slippage_bps: 100, hops, router: FLOW_ROUTER_PROGRAM_ID, referral: None, tip: None, fixed_budget: true, tx_version: None }
    };
    let pamm_token = pk("6FH1oopsRWjnSRnyYpU1cuzKBrQfpap6Gr5wMkXAuWaz");
    let byreal_token = pk("D6xWgRCSHoMEB5fqPwk3p6Stxirn5ytm2WwboSTTx4oE");
    let damm_token = pk("331uxpeRrjYqXZA3QppWkZRWE2GvxURtXBFwaPNxzSff");
    let bonding_token = pk("EEmcxZaUbgLG9Y1bkvpwuJWyCF5LBj2VQG8dHUWo7jQi");
    let usdt_token = pk("2u1tszSeqZ3qBWF3uNGPFc8TzMk2tdiwknnRMWGWjGWH");
    vec![
        // USDC -> SOL on Orca, SOL -> token on pump.fun AMM
        hops("two-hop-orca-pumpfun-amm", vec![
            ("Czfq3xZZDmsdGdUyrNLtRhGc47cXcZtLG4crryfu44zE", PoolType::Orca, sol, usdc),
            ("6cPfRuSp8L7f1TMt3vtKhqYYuHDoHZTHGNzQ6hRABtx6", PoolType::PumpFunAmm, sol, pamm_token),
        ], usdc, pamm_token, USDC_IN),
        // SOL -> USDC on DefiTuna, USDC -> token on Byreal, through the TransferChecked router with a referral
        Case { router: pk(TRANSFER_CHECKED_ROUTER), referral: Some(pk(REFERRAL)), ..hops("two-hop-defituna-byreal", vec![
            ("7VuKeevbvbQQcxz6N4SNLmuq6PYy4AcGQRDssoqo4t65", PoolType::DefiTunaFusion, sol, usdc),
            ("86zmTigoureLp9JwS2m8NghfWxbo6SJe1moHLqM2xVkt", PoolType::Byreal, byreal_token, usdc),
        ], sol, byreal_token, SOL_IN) },
        // USDC -> SOL on Saros, SOL -> token on Meteora DAMM
        hops("two-hop-saros-meteora-damm", vec![
            ("Djxfn7zWFxFqYgwesXfq8BeAirfXwfhQmNcCousXh7G7", PoolType::Saros, sol, usdc),
            ("D7Eao1rZAHJbMDcf2Srndkgnk4JHL9VTzKbmU3yLcc1J", PoolType::MeteoraDamm, sol, damm_token),
        ], usdc, damm_token, USDC_IN),
        // USDC -> SOL on PancakeSwap, then a pump.fun bonding buy, which spends native SOL
        hops("two-hop-pancakeswap-pumpfun-bonding", vec![
            ("4QU2NpRaqmKMvPSwVKQDeW4V6JFEKJdkzbzdauumD9qN", PoolType::PancakeSwap, sol, usdc),
            ("EPExeA4hZEKnUZM7oA33z4Si28Vv1HoyUrHoVouJDobY", PoolType::PumpFun, sol, bonding_token),
        ], usdc, bonding_token, USDC_IN),
        // SOL -> USDC on Meteora DLMM, USDC -> USDT on Orca, USDT -> token on Raydium CLMM
        hops("three-hop-dlmm-orca-raydium-clmm", vec![
            ("HTvjzsfX3yU6BUodCjZ5vZkUrAxMDTrBs3CJaq43ashR", PoolType::MeteoraDlmm, sol, usdc),
            ("4fuUiYxTQ6QCrdSq9ouBYcTM7bqSwYTSyLueGZLTy4T4", PoolType::Orca, usdc, usdt),
            ("ExwyJ1D3F4RwaRvpGhmendPFK7Jfiqjh7a1TcQzt4Sq", PoolType::RaydiumCl, usdt_token, usdt),
        ], sol, usdt_token, SOL_IN),
        // USDC -> SOL on Raydium V4, SOL -> USDT on Orca, USDT -> token on Raydium CLMM
        hops("three-hop-v4-orca-raydium-clmm", vec![
            ("AbbG2aR8iNhy2prC32iDRW7pKJjzqhUtri8rV5HboHUY", PoolType::RaydiumV4, usdc, sol),
            ("FwewVm8u6tFPGewAyHmWAqad9hmF7mvqxK4mJ7iNqqGC", PoolType::Orca, sol, usdt),
            ("ExwyJ1D3F4RwaRvpGhmendPFK7Jfiqjh7a1TcQzt4Sq", PoolType::RaydiumCl, usdt_token, usdt),
        ], usdc, usdt_token, USDC_IN),
        // The builder's own budget: default priority fee, compute limit from
        // the hop count and the CLMM / DLMM walk estimates.
        Case { name: "default-budget-orca", fixed_budget: false, ..direct_case("Czfq3xZZDmsdGdUyrNLtRhGc47cXcZtLG4crryfu44zE", PoolType::Orca, sol, usdc, SOL_IN) },
        Case { name: "default-budget-meteora-dlmm", fixed_budget: false, ..direct_case("HTvjzsfX3yU6BUodCjZ5vZkUrAxMDTrBs3CJaq43ashR", PoolType::MeteoraDlmm, sol, usdc, SOL_IN) },
        Case { name: "default-budget-raydium-clmm", fixed_budget: false, ..direct_case("3nMFwZXwY1s1M5s8vYAHqd4wGs4iSxXE4LRoUMMYqEgF", PoolType::RaydiumCl, sol, usdt, SOL_IN) },
        Case { fixed_budget: false, ..hops("default-budget-two-hop-orca-pumpfun-amm", vec![
            ("Czfq3xZZDmsdGdUyrNLtRhGc47cXcZtLG4crryfu44zE", PoolType::Orca, sol, usdc),
            ("6cPfRuSp8L7f1TMt3vtKhqYYuHDoHZTHGNzQ6hRABtx6", PoolType::PumpFunAmm, sol, pamm_token),
        ], usdc, pamm_token, USDC_IN) },
        Case { fixed_budget: false, ..hops("default-budget-three-hop-dlmm-orca-raydium-clmm", vec![
            ("HTvjzsfX3yU6BUodCjZ5vZkUrAxMDTrBs3CJaq43ashR", PoolType::MeteoraDlmm, sol, usdc),
            ("4fuUiYxTQ6QCrdSq9ouBYcTM7bqSwYTSyLueGZLTy4T4", PoolType::Orca, usdc, usdt),
            ("ExwyJ1D3F4RwaRvpGhmendPFK7Jfiqjh7a1TcQzt4Sq", PoolType::RaydiumCl, usdt_token, usdt),
        ], sol, usdt_token, SOL_IN) },
        // Walks long enough that their estimate, not the hop count, sizes the
        // limit: a deep DLMM walk alone, and the same walk ahead of a second
        // hop, which no longer fits v0.
        Case { name: "default-budget-walk-meteora-dlmm", fixed_budget: false, ..direct_case("HTvjzsfX3yU6BUodCjZ5vZkUrAxMDTrBs3CJaq43ashR", PoolType::MeteoraDlmm, sol, usdc, 400_000_000_000) },
        Case { fixed_budget: false, ..hops("default-budget-walk-two-hop-dlmm-saros", vec![
            ("HTvjzsfX3yU6BUodCjZ5vZkUrAxMDTrBs3CJaq43ashR", PoolType::MeteoraDlmm, sol, usdc),
            ("4GCZjhhiXsT558eRfgbR52njPRp4zdbDT8pxPQw2Vwgs", PoolType::Saros, pk("DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263"), usdc),
        ], sol, pk("DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263"), 400_000_000_000) },
        // Pinned versions, on routes that fit either.
        Case { name: "pinned-v0-raydium-cpmm", tx_version: Some(0), ..direct_case("BEdCQzzvEmqtHH946GYsdeideaBYMvt8SZn5eUjKxTjr", PoolType::RaydiumCpmm, sol, pk("25fFYbsxrCUPK2JZv6Bx7znfaiCczhTw3PocgA2dcook"), SOL_IN) },
        Case { name: "pinned-v1-meteora", tx_version: Some(1), ..direct_case("BCXjm4FfSoquZQJV5Wcje1g1pSHW2hFMU9wDE98Nyatb", PoolType::Meteora, sol, pk("STrikemJEk2tFVYpg7SMo9nGPrnJ56fHnS1K7PV2fPw"), SOL_IN) },
    ]
}

fn endpoint() -> String {
    std::env::var("SOL_HTTPS_ENDPOINT").or_else(|_| std::env::var("RPC_URL")).expect("set RPC_URL (or SOL_HTTPS_ENDPOINT)")
}

/// Errors may quote the endpoint; never print it.
fn redact(s: &str, url: &str) -> String {
    s.replace(url, "<rpc>")
}

fn client(url: &str, log: &Arc<Mutex<Vec<Exchange>>>) -> Arc<RpcClient> {
    let sender = RecordingSender { inner: HttpSender::new(url.to_string()), log: Arc::clone(log) };
    Arc::new(RpcClient::new_sender(sender, RpcClientConfig::with_commitment(CommitmentConfig::confirmed())))
}

fn drain(log: &Arc<Mutex<Vec<Exchange>>>) -> Vec<Value> {
    std::mem::take(&mut *log.lock().unwrap()).iter().map(Exchange::to_json).collect()
}

/// The server's per-process state, built the way `main.rs` builds it.
fn app_state(rpc: &Arc<RpcClient>, pools: &[PoolEntry], router: Option<RouterConfig>, blockhash: Arc<BlockhashCache>) -> Arc<AppState> {
    let cache = Arc::new(PoolCache::new(u64::MAX));
    let registry = Arc::new(PoolRegistry::from_entries(pools.to_vec()));
    let mirror = Arc::new(AccountMirror::new());
    let quoter = Arc::new(Quoter::with_mirror(Arc::clone(&registry), Arc::clone(&cache), Arc::clone(rpc), Arc::clone(&mirror)));
    Arc::new(AppState {
        quoter,
        rpc: Arc::clone(rpc),
        cache,
        registry,
        blockhash_cache: blockhash,
        stream_stats: Arc::new(StreamStats::new()),
        alt_cache: Arc::new(AltCache::new()),
        router_config: router,
        pool_db: Arc::new(PoolDb::open(":memory:").unwrap()),
        metrics: Arc::new(Metrics::new()),
        known_fee_atas: dashmap::DashSet::new(),
        account_mirror: mirror,
        mint_program_cache: Arc::new(dashmap::DashMap::new()),
        swap_broadcast: None,
        price_oracle: None,
    })
}

/// The router config as `main.rs` reads it at startup.
async fn read_router(rpc: &RpcClient, program_id: Pubkey, referral: Option<Pubkey>) -> RouterConfig {
    let acct = rpc.get_account(&config_pda(&program_id)).await.expect("router config account");
    assert!(acct.data.len() >= 76, "router config account too short");
    RouterConfig {
        program_id,
        treasury_wallet: Pubkey::new_from_array(acct.data[42..74].try_into().unwrap()),
        referral_wallet: referral,
        fee_bps: u16::from_le_bytes(acct.data[40..42].try_into().unwrap()),
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--discover") {
        let n = args.get(2).map(|n| n.parse().expect("transaction count")).unwrap_or(8);
        discover(&endpoint(), &pk(args.get(1).expect("--discover <program id> [transactions]")), n).await;
        return;
    }
    if args.first().map(String::as_str) == Some("--describe") {
        let pool_type: PoolType = serde_json::from_value(json!(args.get(1).expect("--describe <pool type> <pool> ..."))).expect("pool type");
        describe(&endpoint(), pool_type, &args[2..].iter().map(|a| pk(a)).collect::<Vec<_>>()).await;
        return;
    }
    let (out_dir, only): (Option<String>, Vec<String>) = match args.first().map(String::as_str) {
        Some("--write") => (Some(args.get(1).cloned().expect("--write <dir>")), vec![]),
        Some("--probe") => (None, args[1..].to_vec()),
        _ => {
            eprintln!("usage: record_goldens --write <dir> | --probe [case ...] | --discover <program id>");
            std::process::exit(1);
        }
    };
    let url = endpoint();
    let log = Arc::new(Mutex::new(Vec::new()));
    let rpc = client(&url, &log);

    // The slot the ingest lane would have noted by now: slot-activated
    // venues (DBC, DAMM v2 fee schedules) quote against it.
    let slot = rpc.get_slot().await.expect("slot");
    flow_trades::stream::note_slot(slot);
    // Startup, as main.rs runs it: venue fee tables, then the router config.
    flow_trades::execution::amms::pumpfun_amm::load_fee_tiers(&rpc).await.expect("pump.fun AMM fee config");
    flow_trades::quote::pump_bonding::load_fee_tiers(&rpc).await.expect("pump.fun bonding fee config");
    let default_router = read_router(&rpc, FLOW_ROUTER_PROGRAM_ID, None).await;
    flow_trades::quote::router::set_platform_fee_bps(default_router.fee_bps);
    let alt_router = read_router(&rpc, pk(TRANSFER_CHECKED_ROUTER), None).await;
    let startup_rpc = drain(&log);

    let blockhash = Arc::new(BlockhashCache::new(u64::MAX));
    blockhash.set(Hash::new_from_array(BLOCKHASH), LAST_VALID_BLOCK_HEIGHT).await;

    let mut written = Vec::new();
    for case in cases().into_iter().chain(hop_cases()) {
        if out_dir.is_none() && !only.is_empty() && !only.iter().any(|n| n == case.name) {
            continue;
        }
        let pools: Vec<PoolEntry> = case.pools.iter().map(|(a, t, ma, mb)| PoolEntry { address: pk(a), pool_type: *t, mint_a: *ma, mint_b: *mb }).collect();
        let base = if case.router == FLOW_ROUTER_PROGRAM_ID { &default_router } else { &alt_router };
        let router = RouterConfig { referral_wallet: case.referral, ..base.clone() };
        let state = app_state(&rpc, &pools, Some(router), Arc::clone(&blockhash));

        let req = QuoteRequest {
            input_mint: case.input,
            output_mint: case.output,
            amount: case.amount,
            slippage_bps: case.slippage_bps,
            only_direct_routes: case.hops == 1,
            exclude_dexes: vec![],
            dexes: vec![],
            max_accounts: 64,
        };
        let quote = match state.quoter.quote(&req).await {
            Ok(q) => q,
            Err(e) => {
                println!("{:<32} no quote: {}", case.name, redact(&e.to_string(), &url));
                drain(&log);
                if out_dir.is_some() {
                    std::process::exit(3);
                }
                continue;
            }
        };
        if quote.routes.len() != case.hops {
            println!("{:<32} quoted {} hops, wanted {}", case.name, quote.routes.len(), case.hops);
            drain(&log);
            if out_dir.is_some() {
                    std::process::exit(3);
                }
                continue;
        }
        // The quote just priced these pools: what Geyser keeps fresh in the
        // server. Re-stamping them keeps the build off the 3 s re-read, which
        // would otherwise depend on how long the cold quote took.
        for step in &quote.routes {
            let addr = pk(&step.pool.pool_address);
            if let Some(s) = state.cache.get(&addr) {
                state.cache.insert(addr, s);
            }
        }
        let swap_body = json!({
            "wallet": WALLET,
            "quote": quote,
            "priority_fee": case.fixed_budget.then_some(PRIORITY_FEE),
            "compute_limit": case.fixed_budget.then_some(COMPUTE_LIMIT),
            "tip": case.tip.map(|(a, l)| json!({ "address": a.to_string(), "lamports": l })),
            "tx_version": case.tx_version,
        });
        let swap_req: SwapRequest = serde_json::from_value(swap_body.clone()).unwrap();
        let resp = match handle_swap(State(Arc::clone(&state)), Json(swap_req)).await {
            Ok(Json(r)) => r,
            Err(e) => {
                println!("{:<32} no build: {}", case.name, redact(&e.to_string(), &url));
                drain(&log);
                if out_dir.is_some() {
                    std::process::exit(3);
                }
                continue;
            }
        };
        let rpc_log = drain(&log);
        let dexes: Vec<&str> = quote.routes.iter().map(|r| r.pool.dex.as_str()).collect();
        println!("{:<32} {:?} out {} v{} cu {} {} rpc", case.name, dexes, quote.amount_out, resp.tx_version, resp.compute_limit, rpc_log.len());

        if let Some(dir) = &out_dir {
            let fixture = json!({
                "name": case.name,
                "router_program_id": case.router.to_string(),
                "referral_wallet": case.referral.map(|r| r.to_string()),
                "pools": pools,
                "quote_request": {
                    "input_mint": case.input.to_string(),
                    "output_mint": case.output.to_string(),
                    "amount": case.amount,
                    "slippage_bps": case.slippage_bps,
                    "only_direct_routes": case.hops == 1,
                },
                "swap_request": swap_body,
                "blockhash": Hash::new_from_array(BLOCKHASH).to_string(),
                "last_valid_block_height": LAST_VALID_BLOCK_HEIGHT,
                "rpc": rpc_log,
                "expected": {
                    "transaction": resp.transaction,
                    "tx_version": resp.tx_version,
                    "block_height": resp.block_height,
                    "compute_limit": resp.compute_limit,
                    "priority_fee": resp.priority_fee,
                },
            });
            let file = format!("{:02}-{}.json", written.len() + 1, case.name);
            std::fs::write(format!("{dir}/{file}"), serde_json::to_string_pretty(&fixture).unwrap() + "\n").unwrap();
            written.push(file);
        }
    }

    if let Some(dir) = &out_dir {
        let manifest = json!({
            "wallet": WALLET,
            "slot": slot,
            "routers": [FLOW_ROUTER_PROGRAM_ID.to_string(), TRANSFER_CHECKED_ROUTER],
            "startup_rpc": startup_rpc,
            "fixtures": written,
        });
        std::fs::write(format!("{dir}/manifest.json"), serde_json::to_string_pretty(&manifest).unwrap() + "\n").unwrap();
        println!("wrote {} goldens to {dir}", written.len());
    }
}

/// Pools a DEX program swapped on in its latest transactions, with their mints:
/// candidates for the case lists above when a recorded pool has gone quiet.
async fn discover(url: &str, program: &Pubkey, n: usize) {
    use solana_client::rpc_client::GetConfirmedSignaturesForAddress2Config;
    use solana_client::rpc_config::RpcTransactionConfig;
    use solana_transaction_status_client_types::{UiConfirmedBlock, UiTransactionEncoding};

    let rpc = RpcClient::new_with_commitment(url.to_string(), CommitmentConfig::confirmed());
    let sigs = rpc
        .get_signatures_for_address_with_config(program, GetConfirmedSignaturesForAddress2Config { limit: Some(n * 3), ..Default::default() })
        .await
        .map_err(|e| redact(&e.to_string(), url))
        .expect("signatures");
    let mut seen = std::collections::HashSet::new();
    for sig in sigs.iter().filter(|s| s.err.is_none()).take(n) {
        let cfg = RpcTransactionConfig { encoding: Some(UiTransactionEncoding::Json), commitment: Some(CommitmentConfig::confirmed()), max_supported_transaction_version: Some(0) };
        let Ok(tx) = rpc.get_transaction_with_config(&sig.signature.parse().unwrap(), cfg).await else { continue };
        let block = UiConfirmedBlock {
            previous_blockhash: String::new(),
            blockhash: String::new(),
            parent_slot: 0,
            transactions: Some(vec![tx.transaction]),
            signatures: None,
            rewards: None,
            num_reward_partitions: None,
            block_time: None,
            block_height: None,
        };
        for (pool, pool_type) in flow_trades::stream::block_scanner::extract_candidates_from_block(&block, &PoolRegistry::new()) {
            if !seen.insert(pool) {
                continue;
            }
            match flow_trades::pool::fetcher::fetch_pool_state(&rpc, pool_type, &pool).await {
                Ok(state) => match flow_trades::stream::block_scanner::extract_mints_from_state(&state) {
                    Some((a, b)) => {
                        println!("{pool} {pool_type:?} {a} {b}");
                        if std::env::var_os("GOLDEN_DEBUG").is_some() {
                            println!("{state:?}");
                        }
                    }
                    None => println!("{pool} {pool_type:?} (no mints)"),
                },
                Err(e) => println!("{pool} {pool_type:?} unreadable: {}", redact(&e.to_string(), url)),
            }
        }
    }
}

/// The mints of pools of one type.
async fn describe(url: &str, pool_type: PoolType, pools: &[Pubkey]) {
    let rpc = RpcClient::new_with_commitment(url.to_string(), CommitmentConfig::confirmed());
    for pool in pools {
        match flow_trades::pool::fetcher::fetch_pool_state(&rpc, pool_type, pool).await {
            Ok(state) => match flow_trades::stream::block_scanner::extract_mints_from_state(&state) {
                Some((a, b)) => {
                    println!("{pool} {pool_type:?} {a} {b}");
                    if std::env::var_os("GOLDEN_DEBUG").is_some() {
                        println!("{state:?}");
                    }
                }
                None => println!("{pool} {pool_type:?} (no mints)"),
            },
            Err(e) => println!("{pool} {pool_type:?} unreadable: {}", redact(&e.to_string(), url)),
        }
    }
}
