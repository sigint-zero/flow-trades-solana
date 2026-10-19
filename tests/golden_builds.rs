//! Golden builds: every route recorded from `/swap` is rebuilt offline through
//! the route builder and must come out byte for byte as `/swap` returned it.
//!
//! `tests/fixtures/golden/` holds, per route, the pools the server knew, the
//! quote, the `/swap` request (fixed wallet and blockhash, no simulation; a
//! fixed priority fee and compute limit, or the builder's defaults), every RPC
//! response read while quoting and building, and the unsigned transaction.
//! `examples/record_goldens.rs` records them.
//!
//! Every quotable venue with a live funded pool has a direct golden. Pumpup's
//! AMM has none: no pool of it on chain had funded vaults when they were
//! recorded.
//!
//! The routes replay in the recorded order, in one test: venue caches are
//! process-wide (tick and bin arrays, mint facts, fee tables), so each route
//! sees what it saw when it was recorded.
//!
//! ```bash
//! cargo test --test golden_builds
//! ```

use std::collections::{HashMap, VecDeque};
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::Value;
use solana_client::client_error::{ClientError, ClientErrorKind, Result as ClientResult};
use solana_client::nonblocking::rpc_client::RpcClient;
use solana_client::rpc_request::{RpcError, RpcRequest, RpcResponseErrorData};
use solana_client::rpc_sender::{RpcSender, RpcTransportStats};
use solana_rpc_client::rpc_client::RpcClientConfig;
use solana_sdk::commitment_config::CommitmentConfig;
use solana_sdk::hash::Hash;
use solana_sdk::pubkey::Pubkey;

use flow_trades::build::{BuildParams, Route, RouteBuilder, Tip};
use flow_trades::execution::router::RouterConfig;
use flow_trades::pool::cache::PoolCache;
use flow_trades::pool::registry::{PoolEntry, PoolRegistry};
use flow_trades::quote::types::QuoteRequest;
use flow_trades::quote::{QuoteResponse, Quoter};
use flow_trades::stream::account_mirror::AccountMirror;

const DIR: &str = "tests/fixtures/golden";

type Outcome = Result<Value, (i64, String)>;

/// Serves recorded responses. A request takes the next response recorded for
/// the same method and parameters (the last one repeats), else the next one
/// recorded for the same method and first parameter, so a call that only
/// changes its encoding or commitment still finds its account.
struct Replay {
    exact: Mutex<HashMap<String, VecDeque<Outcome>>>,
    loose: Mutex<HashMap<String, VecDeque<Outcome>>>,
    misses: Arc<Mutex<Vec<String>>>,
}

/// JSON with object keys sorted, so equal parameters give equal keys.
fn canonical(v: &Value) -> String {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            let inner: Vec<String> = keys.iter().map(|k| format!("{}:{}", Value::String((*k).clone()), canonical(&m[*k]))).collect();
            format!("{{{}}}", inner.join(","))
        }
        Value::Array(a) => format!("[{}]", a.iter().map(canonical).collect::<Vec<_>>().join(",")),
        _ => v.to_string(),
    }
}

fn exact_key(method: &str, params: &Value) -> String {
    format!("{method} {}", canonical(params))
}

fn loose_key(method: &str, params: &Value) -> String {
    format!("{method} {}", params.get(0).map(canonical).unwrap_or_default())
}

fn take(map: &Mutex<HashMap<String, VecDeque<Outcome>>>, key: &str) -> Option<Outcome> {
    let mut map = map.lock().unwrap();
    let queue = map.get_mut(key)?;
    if queue.len() > 1 { queue.pop_front() } else { queue.front().cloned() }
}

impl Replay {
    fn new(exchanges: &[Value], misses: Arc<Mutex<Vec<String>>>) -> Self {
        let (mut exact, mut loose): (HashMap<String, VecDeque<Outcome>>, HashMap<String, VecDeque<Outcome>>) = Default::default();
        for x in exchanges {
            let method = x["method"].as_str().unwrap();
            let outcome = match x.get("error") {
                Some(e) => Err((e["code"].as_i64().unwrap(), e["message"].as_str().unwrap().to_string())),
                None => Ok(x["result"].clone()),
            };
            exact.entry(exact_key(method, &x["params"])).or_default().push_back(outcome.clone());
            loose.entry(loose_key(method, &x["params"])).or_default().push_back(outcome);
        }
        Replay { exact: Mutex::new(exact), loose: Mutex::new(loose), misses }
    }
}

#[async_trait]
impl RpcSender for Replay {
    async fn send(&self, request: RpcRequest, params: Value) -> ClientResult<Value> {
        let method = request.to_string();
        let outcome = take(&self.exact, &exact_key(&method, &params)).or_else(|| take(&self.loose, &loose_key(&method, &params)));
        match outcome {
            Some(Ok(v)) => Ok(v),
            Some(Err((code, message))) => Err(ClientError::from(ClientErrorKind::RpcError(RpcError::RpcResponseError {
                code,
                message,
                data: RpcResponseErrorData::Empty,
            }))),
            None => {
                let k = exact_key(&method, &params);
                self.misses.lock().unwrap().push(k.clone());
                Err(ClientError::from(ClientErrorKind::RpcError(RpcError::ForUser(format!("no recorded response for {k}")))))
            }
        }
    }
    fn get_transport_stats(&self) -> RpcTransportStats {
        RpcTransportStats::default()
    }
    fn url(&self) -> String {
        "replay".into()
    }
}

fn replay(exchanges: &[Value], misses: &Arc<Mutex<Vec<String>>>) -> Arc<RpcClient> {
    Arc::new(RpcClient::new_sender(Replay::new(exchanges, Arc::clone(misses)), RpcClientConfig::with_commitment(CommitmentConfig::confirmed())))
}

fn read(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(format!("{DIR}/{name}")).unwrap()).unwrap()
}

fn pk(v: &Value) -> Pubkey {
    Pubkey::from_str(v.as_str().unwrap()).unwrap()
}

fn fixtures() -> (Value, Vec<Value>) {
    let manifest = read("manifest.json");
    let fixtures = manifest["fixtures"].as_array().unwrap().iter().map(|f| read(f.as_str().unwrap())).collect();
    (manifest, fixtures)
}

// open-source/trades-solana/quote-and-swap-api.R47, R43, R44, R17-R35
#[tokio::test]
async fn every_recorded_route_builds_byte_identical() {
    let (manifest, fixtures) = fixtures();
    let misses = Arc::new(Mutex::new(Vec::new()));

    // What the server does at startup: venue fee tables, the router configs,
    // and the slot its ingest lane has seen.
    let startup = replay(manifest["startup_rpc"].as_array().unwrap(), &misses);
    flow_trades::execution::amms::pumpfun_amm::load_fee_tiers(&startup).await.unwrap();
    flow_trades::quote::pump_bonding::load_fee_tiers(&startup).await.unwrap();
    let mut routers = HashMap::new();
    for id in manifest["routers"].as_array().unwrap() {
        let cfg = RouterConfig::load(&startup, pk(id)).await.unwrap();
        routers.insert(pk(id), cfg);
    }
    let default_router = routers[&flow_trades::constants::FLOW_ROUTER_PROGRAM_ID].clone();
    flow_trades::quote::router::set_platform_fee_bps(default_router.fee_bps);
    flow_trades::stream::note_slot(manifest["slot"].as_u64().unwrap());

    let mut failures = Vec::new();
    for f in &fixtures {
        let name = f["name"].as_str().unwrap();
        let rpc = replay(f["rpc"].as_array().unwrap(), &misses);
        let pools: Vec<PoolEntry> = serde_json::from_value(f["pools"].clone()).unwrap();
        let cache = Arc::new(PoolCache::new(u64::MAX));
        let registry = Arc::new(PoolRegistry::from_entries(pools));

        // The quote that preceded the recorded /swap loaded these pools, their
        // tick and bin arrays and mint facts; replay it for the same state.
        let q = &f["quote_request"];
        let quoter = Quoter::with_mirror(Arc::clone(&registry), Arc::clone(&cache), Arc::clone(&rpc), Arc::new(AccountMirror::new()));
        let _ = quoter
            .quote(&QuoteRequest {
                input_mint: pk(&q["input_mint"]),
                output_mint: pk(&q["output_mint"]),
                amount: q["amount"].as_u64().unwrap(),
                slippage_bps: q["slippage_bps"].as_u64().unwrap() as u16,
                only_direct_routes: q["only_direct_routes"].as_bool().unwrap(),
                exclude_dexes: vec![],
                dexes: vec![],
                max_accounts: 64,
            })
            .await;
        let swap = &f["swap_request"];
        let quote: QuoteResponse = serde_json::from_value(swap["quote"].clone()).unwrap();
        for step in &quote.routes {
            let addr = Pubkey::from_str(&step.pool.pool_address).unwrap();
            if let Some(s) = cache.get(&addr) {
                cache.insert(addr, s);
            }
        }

        let router = RouterConfig { referral_wallet: f["referral_wallet"].as_str().map(|r| Pubkey::from_str(r).unwrap()), ..routers[&pk(&f["router_program_id"])].clone() };
        let builder = RouteBuilder::new(Arc::clone(&rpc), Arc::clone(&cache), Arc::clone(&registry), Some(router));
        let params = BuildParams {
            priority_fee: swap["priority_fee"].as_u64(),
            compute_limit: swap["compute_limit"].as_u64().map(|c| c as u32),
            tip: swap["tip"].as_object().map(|t| Tip { address: pk(&t["address"]), lamports: t["lamports"].as_u64().unwrap() }),
            tx_version: swap["tx_version"].as_u64().map(|v| v as u8),
            blockhash: Some((Hash::from_str(f["blockhash"].as_str().unwrap()).unwrap(), f["last_valid_block_height"].as_u64().unwrap())),
            ..BuildParams::new(pk(&swap["wallet"]))
        };
        let route = match Route::from_quote(&quote) {
            Ok(r) => r,
            Err(e) => {
                failures.push(format!("{name}: route: {e}"));
                continue;
            }
        };
        let built = match builder.build(&route, &params).await {
            Ok(b) => b,
            Err(e) => {
                failures.push(format!("{name}: build: {e}"));
                continue;
            }
        };
        let expected = &f["expected"];
        let tx = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &built.transaction);
        if tx != expected["transaction"].as_str().unwrap() {
            failures.push(format!("{name}: transaction bytes differ ({} bytes built)", built.transaction.len()));
        }
        let got = (built.tx_version as u64, built.last_valid_block_height, built.compute_limit as u64, built.priority_fee);
        let want = (
            expected["tx_version"].as_u64().unwrap(),
            expected["block_height"].as_u64().unwrap(),
            expected["compute_limit"].as_u64().unwrap(),
            expected["priority_fee"].as_u64().unwrap(),
        );
        if got != want {
            failures.push(format!("{name}: (tx_version, block_height, compute_limit, priority_fee) {got:?}, recorded {want:?}"));
        }
        if built.simulation.is_some() {
            failures.push(format!("{name}: simulated without being asked"));
        }
    }

    let misses = misses.lock().unwrap();
    assert!(failures.is_empty(), "{} mismatches over {} goldens:\n{}\nunrecorded RPC requests: {:#?}", failures.len(), fixtures.len(), failures.join("\n"), *misses);
}

// open-source/trades-solana/quote-and-swap-api.R47, R32-R34
#[test]
fn goldens_cover_every_live_venue_direct_and_multi_hop() {
    let (_, fixtures) = fixtures();
    let hops = |f: &Value| f["swap_request"]["quote"]["routes"].as_array().unwrap().len();
    let mut direct: Vec<String> = fixtures.iter().filter(|f| hops(f) == 1).map(|f| f["swap_request"]["quote"]["routes"][0]["pool"]["dex"].as_str().unwrap().to_string()).collect();
    direct.sort();
    direct.dedup();
    // every quotable venue with a live funded pool: all but Pumpup's AMM
    assert_eq!(direct.len(), 18, "{direct:?}");
    assert!(fixtures.iter().filter(|f| hops(f) == 2).count() >= 2);
    assert!(fixtures.iter().any(|f| hops(f) == 3));
    // open-source/trades-solana/quote-and-swap-api.R33, R34: the builder's own budget, at every
    // hop count, and R32: both versions pinned as well as chosen
    let unbudgeted = |f: &&Value| f["swap_request"]["compute_limit"].is_null() && f["swap_request"]["priority_fee"].is_null();
    for n in 1..=3 {
        assert!(fixtures.iter().filter(unbudgeted).any(|f| hops(f) == n), "no {n}-hop golden on the default budget");
    }
    // R33: a walk estimate raising the hop-count limit, on one hop and on several
    let by_hops = |n: usize| [400_000u64, 600_000, 800_000][n - 1];
    let walk_sized = |f: &&Value| unbudgeted(f) && f["expected"]["compute_limit"].as_u64().unwrap() > by_hops(hops(f));
    assert!(fixtures.iter().filter(walk_sized).any(|f| hops(f) == 1), "no single hop sized by its walk");
    assert!(fixtures.iter().filter(walk_sized).any(|f| hops(f) > 1), "no multi-hop route sized by its walk");
    // R32: with no version asked, a route over the v0 limit falls back to v1
    assert!(
        fixtures.iter().filter(unbudgeted).any(|f| hops(f) > 1 && f["swap_request"]["tx_version"].is_null() && f["expected"]["tx_version"] == 1),
        "no unpinned multi-hop route falling back to v1"
    );
    for v in [0, 1] {
        assert!(fixtures.iter().any(|f| f["swap_request"]["tx_version"].as_u64() == Some(v)), "no golden pinned to v{v}");
    }
    // each recorded transaction is a /swap build, so the route builder must give its bytes back
    for f in &fixtures {
        let quote: QuoteResponse = serde_json::from_value(f["swap_request"]["quote"].clone()).unwrap();
        let route = Route::from_quote(&quote).unwrap();
        assert_eq!(route.hops.len(), hops(f), "{}", f["name"]);
    }
}

// open-source/trades-solana/quote-and-swap-api.R43
#[test]
fn quoted_routes_become_typed_routes() {
    let (_, fixtures) = fixtures();
    for f in &fixtures {
        let name = f["name"].as_str().unwrap();
        let quote: QuoteResponse = serde_json::from_value(f["swap_request"]["quote"].clone()).unwrap();
        let pools: Vec<PoolEntry> = serde_json::from_value(f["pools"].clone()).unwrap();
        let route = Route::from_quote(&quote).unwrap();
        assert_eq!(route.input_mint.to_string(), quote.input_token, "{name}");
        assert_eq!(route.output_mint.to_string(), quote.output_token, "{name}");
        assert_eq!(route.amount_in.to_string(), quote.amount_in, "{name}");
        assert_eq!(route.minimum_out.to_string(), quote.minimum_out, "{name}");
        assert_eq!(route.slippage_bps, quote.slippage_bps, "{name}");
        assert_eq!(route.hops.len(), quote.routes.len(), "{name}");
        for (hop, step) in route.hops.iter().zip(&quote.routes) {
            let entry = pools.iter().find(|p| p.address == hop.pool).unwrap_or_else(|| panic!("{name}: hop pool {} not in the registry", hop.pool));
            assert_eq!(hop.pool.to_string(), step.pool.pool_address, "{name}");
            assert_eq!(hop.pool_type, entry.pool_type, "{name}: {}", step.pool.dex);
            assert_eq!(hop.input_mint.to_string(), step.pool.input_token, "{name}");
            assert_eq!(hop.output_mint.to_string(), step.pool.output_token, "{name}");
            assert_eq!(hop.amount_in.to_string(), step.pool.amount_in, "{name}");
            assert_eq!(hop.amount_out.to_string(), step.pool.amount_out, "{name}");
        }
    }
}
