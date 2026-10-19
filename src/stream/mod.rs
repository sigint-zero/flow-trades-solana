pub mod block_refresh;
pub mod block_scanner;
pub mod blockhash;
pub mod geyser;
pub mod swap_stream;
pub mod types;

pub use flow_trades_core::clock::{chain_unix_time, latest_slot, note_block_time, note_slot, LATEST_SLOT};
pub use flow_trades_core::pool::{account_mirror, observed_fees};
pub use flow_trades_core::tx_version;

use std::sync::Arc;

use solana_client::nonblocking::rpc_client::RpcClient;

use crate::pool::cache::PoolCache;
use crate::pool::registry::PoolRegistry;

pub use types::{StreamConfig, StreamStats};

/// Optional swap-stream context. When present on `StreamManager`, every
/// block update fed by Yellowstone is also passed through the swap parser
/// and resulting swaps go into the broadcast channel. Lossy by design —
/// slow consumers drop, never block.
#[derive(Clone)]
pub struct SwapStreamCtx {
    pub tx: tokio::sync::broadcast::Sender<std::sync::Arc<swap_stream::Swap>>,
    pub oracle: Arc<crate::enrichment::PriceOracle>,
}

/// Central manager for Geyser pool state streaming.
///
/// Owns references to the cache, registry, and RPC client.
/// Streams real-time pool state and vault balance updates via Geyser gRPC.
pub struct StreamManager {
    pub cache: Arc<PoolCache>,
    pub registry: Arc<PoolRegistry>,
    pub rpc: Arc<RpcClient>,
    pub config: StreamConfig,
    pub stats: Arc<StreamStats>,
    pub pool_db: Option<Arc<crate::storage::sqlite::PoolDb>>,
    pub mirror: Arc<account_mirror::AccountMirror>,
    pub swap_stream: Option<SwapStreamCtx>,
}

impl StreamManager {
    pub fn new(
        cache: Arc<PoolCache>,
        registry: Arc<PoolRegistry>,
        rpc: Arc<RpcClient>,
        config: StreamConfig,
        stats: Arc<StreamStats>,
        pool_db: Option<Arc<crate::storage::sqlite::PoolDb>>,
        mirror: Arc<account_mirror::AccountMirror>,
    ) -> Self {
        Self {
            cache,
            registry,
            rpc,
            config,
            stats,
            pool_db,
            mirror,
            swap_stream: None,
        }
    }

    /// Attach an active swap-stream context — enables per-block swap parsing.
    pub fn with_swap_stream(mut self, ctx: SwapStreamCtx) -> Self {
        self.swap_stream = Some(ctx);
        self
    }

    /// Start Geyser gRPC streaming. Runs forever (or until cancelled).
    pub async fn spawn(self: Arc<Self>) {
        geyser::run(Arc::clone(&self)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use solana_sdk::commitment_config::CommitmentConfig;

    fn make_test_stream_manager() -> Arc<StreamManager> {
        let rpc = Arc::new(RpcClient::new_with_commitment(
            "http://localhost:8899".to_string(),
            CommitmentConfig::confirmed(),
        ));
        let cache = Arc::new(PoolCache::new(2000));
        let registry = Arc::new(PoolRegistry::new());
        let stats = Arc::new(StreamStats::new());
        let config = StreamConfig {
            geyser_endpoint: None,
            geyser_token: None,
        };
        let mirror = Arc::new(account_mirror::AccountMirror::new());
        Arc::new(StreamManager::new(cache, registry, rpc, config, stats, None, mirror))
    }

    #[test]
    fn test_stream_manager_creation() {
        let mgr = make_test_stream_manager();
        assert!(mgr.registry.is_empty());
        assert!(mgr.cache.is_empty());
    }

    #[test]
    fn test_stream_manager_with_geyser_config() {
        let rpc = Arc::new(RpcClient::new_with_commitment(
            "http://localhost:8899".to_string(),
            CommitmentConfig::confirmed(),
        ));
        let config = StreamConfig {
            geyser_endpoint: Some("http://geyser.example.com:10000".to_string()),
            geyser_token: Some("secret-token".to_string()),
        };
        let mgr = StreamManager::new(
            Arc::new(PoolCache::new(2000)),
            Arc::new(PoolRegistry::new()),
            rpc,
            config,
            Arc::new(StreamStats::new()),
            None,
            Arc::new(account_mirror::AccountMirror::new()),
        );
        assert!(mgr.config.geyser_endpoint.is_some());
        assert!(mgr.config.geyser_token.is_some());
    }

    /// The transaction version is declared only in the core's `tx_version`: a stray
    /// `max_supported_transaction_version` in the server blinds that ingest path the moment a
    /// newer transaction lands in a block. Scans the server's `src/` and `tests/`.
    #[test]
    fn no_stray_version_literals() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        walk(&root.join("src"), &mut files);
        walk(&root.join("tests"), &mut files);
        let mut offenders = Vec::new();
        for f in files {
            let src = std::fs::read_to_string(&f).unwrap();
            for (i, line) in src.lines().enumerate() {
                let l = line.trim();
                if l.starts_with("//") {
                    continue;
                }
                if l.contains("max_supported_transaction_version") && !l.contains("MAX_SUPPORTED_TX_VERSION") {
                    offenders.push(format!("{}:{}: {}", f.display(), i + 1, l));
                }
            }
        }
        assert!(offenders.is_empty(), "version declared outside tx_version.rs:\n{}", offenders.join("\n"));
    }
}
