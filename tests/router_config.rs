//! The router config reader, on config accounts recorded from mainnet: the
//! first-generation deployment and one that speaks the `TransferChecked`
//! layout. Offline: the recorded RPC responses are replayed.
//!
//! ```bash
//! cargo test --test router_config
//! ```

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Mutex;

use async_trait::async_trait;
use serde_json::Value;
use solana_client::client_error::{ClientError, ClientErrorKind, Result as ClientResult};
use solana_client::nonblocking::rpc_client::RpcClient;
use solana_client::rpc_request::{RpcError, RpcRequest};
use solana_client::rpc_sender::{RpcSender, RpcTransportStats};
use solana_rpc_client::rpc_client::RpcClientConfig;
use solana_sdk::commitment_config::CommitmentConfig;
use solana_sdk::pubkey::Pubkey;

use flow_trades::execution::router::{config_pda, RouterConfig, RouterLayout};

const FIRST_GENERATION: &str = "FLoWxxKoBrZtNj5NTPuy1tZcSU6Nnjtz7v5snrrUsNqm";
const TRANSFER_CHECKED: &str = "FLorgvPfcfirXaKvuFTDgeqZoDAMXAymZcnfNDK4mmGj";

/// Answers each request with the result recorded for the same method and
/// first parameter; anything else is an error.
struct Replay(Mutex<HashMap<String, Value>>);

fn key(method: &str, params: &Value) -> String {
    format!("{method} {}", params.get(0).map(Value::to_string).unwrap_or_default())
}

#[async_trait]
impl RpcSender for Replay {
    async fn send(&self, request: RpcRequest, params: Value) -> ClientResult<Value> {
        let k = key(&request.to_string(), &params);
        self.0.lock().unwrap().get(&k).cloned().ok_or_else(|| {
            ClientError::from(ClientErrorKind::RpcError(RpcError::ForUser(format!("no recorded response for {k}"))))
        })
    }
    fn get_transport_stats(&self) -> RpcTransportStats {
        RpcTransportStats::default()
    }
    fn url(&self) -> String {
        "replay".into()
    }
}

fn pk(s: &str) -> Pubkey {
    Pubkey::from_str(s).unwrap()
}

fn fixture() -> Value {
    serde_json::from_str(&std::fs::read_to_string("tests/fixtures/router_configs.json").unwrap()).unwrap()
}

/// An RPC client that serves the recorded config accounts.
fn replay() -> RpcClient {
    let mut map = HashMap::new();
    for cfg in fixture()["configs"].as_array().unwrap() {
        for x in cfg["rpc"].as_array().unwrap() {
            map.insert(key(x["method"].as_str().unwrap(), &x["params"]), x["result"].clone());
        }
    }
    RpcClient::new_sender(Replay(Mutex::new(map)), RpcClientConfig::with_commitment(CommitmentConfig::confirmed()))
}

/// The recorded bytes of a deployment's config account.
async fn account_data(program: &str) -> Vec<u8> {
    replay().get_account(&config_pda(&pk(program))).await.unwrap().data
}

// open-source/trades-solana/quote-and-swap-api.R45, R24, R23
#[tokio::test]
async fn first_generation_config_parses_to_fee_treasury_and_legacy_layout() {
    let data = account_data(FIRST_GENERATION).await;
    let cfg = RouterConfig::from_account_data(pk(FIRST_GENERATION), &data).unwrap();
    assert_eq!(cfg.program_id, pk(FIRST_GENERATION));
    assert_eq!(cfg.fee_bps, 50);
    assert_eq!(cfg.treasury_wallet, pk("2yL7tWs2TULhicDtdDV7A8P8Agh79EwCFLKeyKL5fMr3"));
    assert_eq!(cfg.referral_wallet, None);
    assert_eq!(cfg.layout(), RouterLayout::Legacy);
}

// open-source/trades-solana/quote-and-swap-api.R45, R24, R23
#[tokio::test]
async fn transfer_checked_config_parses_to_fee_treasury_and_its_layout() {
    let data = account_data(TRANSFER_CHECKED).await;
    let cfg = RouterConfig::from_account_data(pk(TRANSFER_CHECKED), &data).unwrap();
    assert_eq!(cfg.program_id, pk(TRANSFER_CHECKED));
    assert_eq!(cfg.fee_bps, 50);
    assert_eq!(cfg.treasury_wallet, pk("6QqWD4pWu5YhMfMPdWpa9QSDC3qUyXHLvHeLKvCsJ3dy"));
    assert_eq!(cfg.layout(), RouterLayout::TransferChecked);
}

// open-source/trades-solana/quote-and-swap-api.R45
#[tokio::test]
async fn load_reads_each_deployments_config_pda() {
    let rpc = replay();
    for program in [FIRST_GENERATION, TRANSFER_CHECKED] {
        let loaded = RouterConfig::load(&rpc, pk(program)).await.unwrap();
        let parsed = RouterConfig::from_account_data(pk(program), &account_data(program).await).unwrap();
        assert_eq!(loaded.program_id, pk(program));
        assert_eq!((loaded.fee_bps, loaded.treasury_wallet), (parsed.fee_bps, parsed.treasury_wallet));
        assert_ne!(loaded.treasury_wallet, Pubkey::default(), "{program}: treasury read from chain");
    }
}

// open-source/trades-solana/quote-and-swap-api.R45, R22
#[tokio::test]
async fn a_config_account_too_short_to_hold_fee_and_treasury_is_refused() {
    let data = account_data(FIRST_GENERATION).await;
    assert!(RouterConfig::from_account_data(pk(FIRST_GENERATION), &data[..75]).is_err());
    assert!(RouterConfig::from_account_data(pk(FIRST_GENERATION), &[]).is_err());
}

// open-source/trades-solana/quote-and-swap-api.R45, R22
#[tokio::test]
async fn load_fails_for_a_deployment_without_a_config_account() {
    // nothing recorded for this program's config PDA: the read fails
    assert!(RouterConfig::load(&replay(), Pubkey::new_unique()).await.is_err());
}
