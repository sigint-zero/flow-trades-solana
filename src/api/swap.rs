use std::str::FromStr;
use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};
use solana_sdk::pubkey::Pubkey;

use crate::build::{BuildParams, Route, Tip};
use crate::error::{ApiError, TradeError};
use crate::quote::QuoteResponse;

use super::AppState;

pub use crate::build::{Simulation as SimulationResponse, MAX_TX_BYTES};

/// POST /swap request body.
#[derive(Debug, Deserialize)]
pub struct SwapRequest {
    pub wallet: String,
    pub quote: QuoteResponse,
    pub auto_wrap_sol: Option<bool>,
    pub compute_price: Option<u64>,
    pub priority_fee: Option<u64>,
    /// Explicit compute unit limit. Takes priority over simulation and defaults.
    pub compute_limit: Option<u32>,
    /// Simulate the transaction via RPC before returning it.
    /// When true, the response includes a `simulation` field with CU consumed, logs, etc.
    /// Also sets compute_limit to the simulated value (+ headroom) unless `compute_limit` is set.
    pub simulate: Option<bool>,
    /// Deprecated alias for `simulate`. Use `simulate` instead.
    pub dynamic_cu: Option<bool>,
    /// Optional tip: appended as the last instruction (SOL transfer to the given address).
    /// Used for Jito bundles, MEV tips, or any destination. Must be last instruction.
    pub tip: Option<TipRequest>,
    /// Transaction format: `0` = v0 with lookup tables, legacy fallback,
    /// 1,232-byte limit; `1` = SIMD-0385 v1 — 4,096 bytes, every account inline
    /// (no lookup tables), compute budget in the header. Omitted: v0, or v1 when
    /// the route does not fit v0 (the response's `tx_version` says which). The
    /// signer must support v1 (first byte 0x81).
    pub tx_version: Option<u8>,
}

/// Tip configuration — appended as a SOL transfer as the very last instruction.
#[derive(Debug, Deserialize)]
pub struct TipRequest {
    /// Destination address (base58).
    pub address: String,
    /// Amount in lamports.
    pub lamports: u64,
}

/// POST /swap response body.
#[derive(Debug, Serialize)]
pub struct SwapResponse {
    pub transaction: String,
    /// 0 (legacy/v0) or 1 — what `transaction` decodes as.
    pub tx_version: u8,
    pub block_height: u64,
    pub compute_limit: u32,
    pub priority_fee: u64,
    /// Simulation result, present only when `simulate: true` was requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub simulation: Option<SimulationResponse>,
}

/// POST /swap — build an unsigned transaction from a quote. The route
/// builder does all of it; this only reads the request and the blockhash cache.
pub async fn handle_swap(
    State(state): State<Arc<AppState>>,
    Json(req): Json<SwapRequest>,
) -> Result<Json<SwapResponse>, ApiError> {
    let wallet = Pubkey::from_str(&req.wallet)
        .map_err(|_| TradeError::Validation(format!("invalid wallet: {}", req.wallet)))?;
    let route = Route::from_quote(&req.quote)?;
    let tip = match &req.tip {
        Some(t) => Some(Tip {
            address: Pubkey::from_str(&t.address)
                .map_err(|_| TradeError::Validation(format!("invalid tip address: {}", t.address)))?,
            lamports: t.lamports,
        }),
        None => None,
    };
    // Recent blockhash from the cache (refreshed by Geyser or the RPC poller);
    // the builder reads one over RPC on a miss or a default hash.
    let blockhash = match state.blockhash_cache.get().await {
        Some((hash, height)) if hash != solana_sdk::hash::Hash::default() => Some((hash, height)),
        _ => {
            tracing::warn!("blockhash cache miss or invalid — falling back to RPC");
            None
        }
    };
    let params = BuildParams {
        priority_fee: req.priority_fee,
        compute_limit: req.compute_limit,
        simulate: req.simulate.unwrap_or(false) || req.dynamic_cu.unwrap_or(false),
        tip,
        tx_version: req.tx_version,
        blockhash,
        ..BuildParams::new(wallet)
    };
    let built = state.builder.build(&route, &params).await?;
    Ok(Json(SwapResponse {
        transaction: base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &built.transaction),
        tx_version: built.tx_version,
        block_height: built.last_valid_block_height,
        compute_limit: built.compute_limit,
        priority_fee: built.priority_fee,
        simulation: built.simulation,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_swap_request_deserialization() {
        let json = r#"{
            "wallet": "6TwqjGNQ8c2aUHvbpAjMd4bdHdone9CTrz3c8S71E2WW",
            "quote": {
                "input_token": "So11111111111111111111111111111111111111112",
                "amount_in": "1000000000",
                "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                "amount_out": "162500000",
                "minimum_out": "161687500",
                "mode": "ExactIn",
                "slippage_bps": 50,
                "price_impact": "0.05",
                "routes": [{
                    "pool": {
                        "pool_address": "HJPjoWUrhoZBKRNbtr3PFQHoMTmLLGmpvdnVaAe3KXGV",
                        "dex": "Raydium CPMM",
                        "input_token": "So11111111111111111111111111111111111111112",
                        "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                        "amount_in": "1000000000",
                        "amount_out": "162500000",
                        "fee": "250000",
                        "fee_token": "So11111111111111111111111111111111111111112"
                    },
                    "percent": 100
                }],
                "slot": 408947310,
                "quote_time_ms": 0.012
            },
            "auto_wrap_sol": true,
            "priority_fee": 5000
        }"#;

        let req: SwapRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.wallet, "6TwqjGNQ8c2aUHvbpAjMd4bdHdone9CTrz3c8S71E2WW");
        assert_eq!(req.quote.amount_out, "162500000");
        assert_eq!(req.auto_wrap_sol, Some(true));
        assert_eq!(req.priority_fee, Some(5000));
    }

    #[test]
    fn test_swap_request_two_hop_deserialization() {
        let json = r#"{
            "wallet": "6TwqjGNQ8c2aUHvbpAjMd4bdHdone9CTrz3c8S71E2WW",
            "quote": {
                "input_token": "TokenA111111111111111111111111111111111111111",
                "amount_in": "1000000",
                "output_token": "TokenB111111111111111111111111111111111111111",
                "amount_out": "950000",
                "minimum_out": "940000",
                "mode": "ExactIn",
                "slippage_bps": 100,
                "price_impact": "0.15",
                "routes": [
                    {
                        "pool": {
                            "pool_address": "Pool1111111111111111111111111111111111111111",
                            "dex": "PumpFun AMM",
                            "input_token": "TokenA111111111111111111111111111111111111111",
                            "output_token": "So11111111111111111111111111111111111111112",
                            "amount_in": "1000000",
                            "amount_out": "500000",
                            "fee": "2500",
                            "fee_token": "TokenA111111111111111111111111111111111111111"
                        },
                        "percent": 100
                    },
                    {
                        "pool": {
                            "pool_address": "Pool2222222222222222222222222222222222222222",
                            "dex": "Meteora",
                            "input_token": "So11111111111111111111111111111111111111112",
                            "output_token": "TokenB111111111111111111111111111111111111111",
                            "amount_in": "500000",
                            "amount_out": "950000",
                            "fee": "1250",
                            "fee_token": "So11111111111111111111111111111111111111112"
                        },
                        "percent": 100
                    }
                ],
                "slot": 0,
                "quote_time_ms": 0.025
            }
        }"#;

        let req: SwapRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.quote.routes.len(), 2);
        assert_eq!(req.quote.routes[0].pool.dex, "PumpFun AMM");
        assert_eq!(req.quote.routes[1].pool.dex, "Meteora");
        assert_eq!(req.quote.amount_out, "950000");
    }

    #[test]
    fn test_swap_request_three_hop_deserialization() {
        let json = r#"{
            "wallet": "6TwqjGNQ8c2aUHvbpAjMd4bdHdone9CTrz3c8S71E2WW",
            "quote": {
                "input_token": "TokenA111111111111111111111111111111111111111",
                "amount_in": "1000000",
                "output_token": "TokenD111111111111111111111111111111111111111",
                "amount_out": "880000",
                "minimum_out": "871200",
                "mode": "ExactIn",
                "slippage_bps": 100,
                "price_impact": "0.25",
                "routes": [
                    {
                        "pool": {
                            "pool_address": "Pool1111111111111111111111111111111111111111",
                            "dex": "PumpFun AMM",
                            "input_token": "TokenA111111111111111111111111111111111111111",
                            "output_token": "So11111111111111111111111111111111111111112",
                            "amount_in": "1000000",
                            "amount_out": "950000",
                            "fee": "2500",
                            "fee_token": "TokenA111111111111111111111111111111111111111"
                        },
                        "percent": 100
                    },
                    {
                        "pool": {
                            "pool_address": "Pool2222222222222222222222222222222222222222",
                            "dex": "Meteora",
                            "input_token": "So11111111111111111111111111111111111111112",
                            "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                            "amount_in": "950000",
                            "amount_out": "920000",
                            "fee": "2375",
                            "fee_token": "So11111111111111111111111111111111111111112"
                        },
                        "percent": 100
                    },
                    {
                        "pool": {
                            "pool_address": "Pool3333333333333333333333333333333333333333",
                            "dex": "Raydium CPMM",
                            "input_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                            "output_token": "TokenD111111111111111111111111111111111111111",
                            "amount_in": "920000",
                            "amount_out": "880000",
                            "fee": "2300",
                            "fee_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v"
                        },
                        "percent": 100
                    }
                ],
                "slot": 0,
                "quote_time_ms": 0.035
            }
        }"#;

        let req: SwapRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.quote.routes.len(), 3);
        assert_eq!(req.quote.routes[0].pool.dex, "PumpFun AMM");
        assert_eq!(req.quote.routes[1].pool.dex, "Meteora");
        assert_eq!(req.quote.routes[2].pool.dex, "Raydium CPMM");
        assert_eq!(req.quote.amount_out, "880000");

        // Verify bridge continuity in deserialized data
        assert_eq!(
            req.quote.routes[0].pool.output_token,
            req.quote.routes[1].pool.input_token,
            "hop1 output must match hop2 input"
        );
        assert_eq!(
            req.quote.routes[1].pool.output_token,
            req.quote.routes[2].pool.input_token,
            "hop2 output must match hop3 input"
        );
    }

    #[test]
    fn test_swap_request_with_simulate_flag() {
        let json = r#"{
            "wallet": "6TwqjGNQ8c2aUHvbpAjMd4bdHdone9CTrz3c8S71E2WW",
            "quote": {
                "input_token": "So11111111111111111111111111111111111111112",
                "amount_in": "1000000000",
                "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                "amount_out": "162500000",
                "minimum_out": "161687500",
                "mode": "ExactIn",
                "slippage_bps": 50,
                "price_impact": "0.05",
                "routes": [{"pool": {"pool_address": "HJPjoWUrhoZBKRNbtr3PFQHoMTmLLGmpvdnVaAe3KXGV", "dex": "Raydium CPMM", "input_token": "So11111111111111111111111111111111111111112", "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v", "amount_in": "1000000000", "amount_out": "162500000", "fee": "250000", "fee_token": "So11111111111111111111111111111111111111112"}, "percent": 100}],
                "slot": 0,
                "quote_time_ms": 0.01
            },
            "simulate": true,
            "compute_limit": 200000,
            "priority_fee": 10000
        }"#;

        let req: SwapRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.simulate, Some(true));
        assert_eq!(req.compute_limit, Some(200_000));
        assert_eq!(req.priority_fee, Some(10_000));
        // dynamic_cu not set
        assert_eq!(req.dynamic_cu, None);
    }

    #[test]
    fn test_swap_request_defaults_new_fields() {
        let json = r#"{
            "wallet": "6TwqjGNQ8c2aUHvbpAjMd4bdHdone9CTrz3c8S71E2WW",
            "quote": {
                "input_token": "So11111111111111111111111111111111111111112",
                "amount_in": "1000",
                "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                "amount_out": "900",
                "minimum_out": "850",
                "mode": "ExactIn",
                "slippage_bps": 50,
                "price_impact": "0.05",
                "routes": [{"pool": {"pool_address": "HJPjoWUrhoZBKRNbtr3PFQHoMTmLLGmpvdnVaAe3KXGV", "dex": "Raydium CPMM", "input_token": "So11111111111111111111111111111111111111112", "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v", "amount_in": "1000", "amount_out": "900", "fee": "25", "fee_token": "So11111111111111111111111111111111111111112"}, "percent": 100}],
                "slot": 0,
                "quote_time_ms": 0.01
            }
        }"#;

        let req: SwapRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.simulate, None);
        assert_eq!(req.compute_limit, None);
        assert_eq!(req.dynamic_cu, None);
        assert_eq!(req.priority_fee, None);
    }

    #[test]
    fn test_swap_response_simulation_serialization() {
        let resp = SwapResponse {
            tx_version: 0,
            transaction: "base64data".to_string(),
            block_height: 12345,
            compute_limit: 89_000,
            priority_fee: 5_000,
            simulation: Some(SimulationResponse {
                success: true,
                units_consumed: 80_000,
                error: None,
                logs: vec!["Program log: Transfer 12345".to_string()],
            }),
        };

        let json = serde_json::to_string(&resp).unwrap();
        assert!(json.contains("\"simulation\""));
        assert!(json.contains("\"success\":true"));
        assert!(json.contains("\"units_consumed\":80000"));
        assert!(json.contains("\"logs\""));
    }

    #[test]
    fn test_swap_response_no_simulation_skipped() {
        let resp = SwapResponse {
            tx_version: 0,
            transaction: "base64data".to_string(),
            block_height: 12345,
            compute_limit: 400_000,
            priority_fee: 5_000,
            simulation: None,
        };

        let json = serde_json::to_string(&resp).unwrap();
        // simulation field should be absent (skip_serializing_if)
        assert!(!json.contains("simulation"));
    }

    // ── Slippage enforcement: multi-hop minimum_out in deserialized quotes ──

    #[test]
    fn test_minimum_out_parsed_from_quote_correctly() {
        // Verify that minimum_out field round-trips through JSON serialization
        let json = r#"{
            "wallet": "6TwqjGNQ8c2aUHvbpAjMd4bdHdone9CTrz3c8S71E2WW",
            "quote": {
                "input_token": "So11111111111111111111111111111111111111112",
                "amount_in": "1000000",
                "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                "amount_out": "950000",
                "minimum_out": "999",
                "mode": "ExactIn",
                "slippage_bps": 100,
                "price_impact": "0.05",
                "routes": [{"pool": {"pool_address": "HJPjoWUrhoZBKRNbtr3PFQHoMTmLLGmpvdnVaAe3KXGV", "dex": "Raydium CPMM", "input_token": "So11111111111111111111111111111111111111112", "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v", "amount_in": "1000000", "amount_out": "950000", "fee": "2500", "fee_token": "So11111111111111111111111111111111111111112"}, "percent": 100}],
                "slot": 0,
                "quote_time_ms": 0.01
            }
        }"#;

        let req: SwapRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.quote.minimum_out, "999");
    }

    #[test]
    fn test_minimum_out_zero_is_valid_for_intermediate_hops() {
        // minimum_out=0 is valid — used for intermediate hops in multi-hop swaps
        let json = r#"{
            "wallet": "6TwqjGNQ8c2aUHvbpAjMd4bdHdone9CTrz3c8S71E2WW",
            "quote": {
                "input_token": "So11111111111111111111111111111111111111112",
                "amount_in": "1000000",
                "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                "amount_out": "950000",
                "minimum_out": "0",
                "mode": "ExactIn",
                "slippage_bps": 10000,
                "price_impact": "0.05",
                "routes": [{"pool": {"pool_address": "HJPjoWUrhoZBKRNbtr3PFQHoMTmLLGmpvdnVaAe3KXGV", "dex": "Raydium CPMM", "input_token": "So11111111111111111111111111111111111111112", "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v", "amount_in": "1000000", "amount_out": "950000", "fee": "2500", "fee_token": "So11111111111111111111111111111111111111112"}, "percent": 100}],
                "slot": 0,
                "quote_time_ms": 0.01
            }
        }"#;

        let req: SwapRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.quote.minimum_out, "0");
        // This should parse as a valid u64
        let min_out: u64 = req.quote.minimum_out.parse().unwrap();
        assert_eq!(min_out, 0);
    }

    #[test]
    fn test_two_hop_quote_minimum_out_applies_to_final_output() {
        // In a 2-hop swap:
        // - hop1 has min_amount_out=0 (intermediate, no enforcement)
        // - hop2 has the real minimum_out from the quote
        // This test verifies the quote structure correctly carries minimum_out
        let json = r#"{
            "wallet": "6TwqjGNQ8c2aUHvbpAjMd4bdHdone9CTrz3c8S71E2WW",
            "quote": {
                "input_token": "TokenA111111111111111111111111111111111111111",
                "amount_in": "1000000",
                "output_token": "TokenB111111111111111111111111111111111111111",
                "amount_out": "950000",
                "minimum_out": "940500",
                "mode": "ExactIn",
                "slippage_bps": 100,
                "price_impact": "0.15",
                "routes": [
                    {
                        "pool": {
                            "pool_address": "Pool1111111111111111111111111111111111111111",
                            "dex": "PumpFun AMM",
                            "input_token": "TokenA111111111111111111111111111111111111111",
                            "output_token": "So11111111111111111111111111111111111111112",
                            "amount_in": "1000000",
                            "amount_out": "500000",
                            "fee": "2500",
                            "fee_token": "TokenA111111111111111111111111111111111111111"
                        },
                        "percent": 100
                    },
                    {
                        "pool": {
                            "pool_address": "Pool2222222222222222222222222222222222222222",
                            "dex": "Meteora",
                            "input_token": "So11111111111111111111111111111111111111112",
                            "output_token": "TokenB111111111111111111111111111111111111111",
                            "amount_in": "500000",
                            "amount_out": "950000",
                            "fee": "1250",
                            "fee_token": "So11111111111111111111111111111111111111112"
                        },
                        "percent": 100
                    }
                ],
                "slot": 0,
                "quote_time_ms": 0.025
            }
        }"#;

        let req: SwapRequest = serde_json::from_str(json).unwrap();
        let min_out: u64 = req.quote.minimum_out.parse().unwrap();

        // Verify minimum_out = compute_threshold(950000, 100) = 950000 * 9900 / 10000 = 940500
        use crate::quote::types::compute_threshold;
        let expected = compute_threshold(950_000, 100);
        assert_eq!(expected, 940_500);
        assert_eq!(min_out, expected);

        // Verify route structure: 2 hops
        assert_eq!(req.quote.routes.len(), 2);
        // hop1 output == hop2 input (bridge continuity)
        assert_eq!(
            req.quote.routes[0].pool.output_token,
            req.quote.routes[1].pool.input_token,
        );
    }

    #[test]
    fn test_three_hop_quote_minimum_out_structure() {
        // In a 3-hop swap:
        // - hop1 has min_amount_out=0 (intermediate)
        // - hop2 has min_amount_out=0 (intermediate)
        // - hop3 has the real minimum_out from the quote
        let json = r#"{
            "wallet": "6TwqjGNQ8c2aUHvbpAjMd4bdHdone9CTrz3c8S71E2WW",
            "quote": {
                "input_token": "TokenA111111111111111111111111111111111111111",
                "amount_in": "1000000",
                "output_token": "TokenD111111111111111111111111111111111111111",
                "amount_out": "880000",
                "minimum_out": "871200",
                "mode": "ExactIn",
                "slippage_bps": 100,
                "price_impact": "0.25",
                "routes": [
                    {
                        "pool": {
                            "pool_address": "Pool1111111111111111111111111111111111111111",
                            "dex": "PumpFun AMM",
                            "input_token": "TokenA111111111111111111111111111111111111111",
                            "output_token": "So11111111111111111111111111111111111111112",
                            "amount_in": "1000000",
                            "amount_out": "950000",
                            "fee": "2500",
                            "fee_token": "TokenA111111111111111111111111111111111111111"
                        },
                        "percent": 100
                    },
                    {
                        "pool": {
                            "pool_address": "Pool2222222222222222222222222222222222222222",
                            "dex": "Meteora",
                            "input_token": "So11111111111111111111111111111111111111112",
                            "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                            "amount_in": "950000",
                            "amount_out": "920000",
                            "fee": "2375",
                            "fee_token": "So11111111111111111111111111111111111111112"
                        },
                        "percent": 100
                    },
                    {
                        "pool": {
                            "pool_address": "Pool3333333333333333333333333333333333333333",
                            "dex": "Raydium CPMM",
                            "input_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                            "output_token": "TokenD111111111111111111111111111111111111111",
                            "amount_in": "920000",
                            "amount_out": "880000",
                            "fee": "2300",
                            "fee_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v"
                        },
                        "percent": 100
                    }
                ],
                "slot": 0,
                "quote_time_ms": 0.035
            }
        }"#;

        let req: SwapRequest = serde_json::from_str(json).unwrap();
        let min_out: u64 = req.quote.minimum_out.parse().unwrap();

        // minimum_out = compute_threshold(880000, 100) = 880000 * 9900 / 10000 = 871200
        use crate::quote::types::compute_threshold;
        let expected = compute_threshold(880_000, 100);
        assert_eq!(expected, 871_200);
        assert_eq!(min_out, expected);

        // 3 hops with bridge continuity
        assert_eq!(req.quote.routes.len(), 3);
        assert_eq!(
            req.quote.routes[0].pool.output_token,
            req.quote.routes[1].pool.input_token,
            "hop1 output must match hop2 input"
        );
        assert_eq!(
            req.quote.routes[1].pool.output_token,
            req.quote.routes[2].pool.input_token,
            "hop2 output must match hop3 input"
        );
    }

    #[test]
    fn test_large_minimum_out_parses_correctly() {
        // Ensure large u64 values parse through the JSON roundtrip
        let json = r#"{
            "wallet": "6TwqjGNQ8c2aUHvbpAjMd4bdHdone9CTrz3c8S71E2WW",
            "quote": {
                "input_token": "So11111111111111111111111111111111111111112",
                "amount_in": "18446744073709551615",
                "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                "amount_out": "18446744073709551615",
                "minimum_out": "18262276473072696151",
                "mode": "ExactIn",
                "slippage_bps": 100,
                "price_impact": "0.0",
                "routes": [{"pool": {"pool_address": "HJPjoWUrhoZBKRNbtr3PFQHoMTmLLGmpvdnVaAe3KXGV", "dex": "Raydium CPMM", "input_token": "So11111111111111111111111111111111111111112", "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v", "amount_in": "18446744073709551615", "amount_out": "18446744073709551615", "fee": "0", "fee_token": "So11111111111111111111111111111111111111112"}, "percent": 100}],
                "slot": 0,
                "quote_time_ms": 0.01
            }
        }"#;

        let req: SwapRequest = serde_json::from_str(json).unwrap();
        let min_out: u64 = req.quote.minimum_out.parse().unwrap();
        // u64::MAX * 9900 / 10000 = 18262276473072696150.8... → truncated to 18262276473072696150
        // But the JSON has the pre-computed value
        assert_eq!(min_out, 18_262_276_473_072_696_151);
    }

    // ── Tip field tests ──

    #[test]
    fn test_swap_request_no_tip_field() {
        let json = r#"{
            "wallet": "6TwqjGNQ8c2aUHvbpAjMd4bdHdone9CTrz3c8S71E2WW",
            "quote": {
                "input_token": "So11111111111111111111111111111111111111112",
                "amount_in": "1000",
                "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                "amount_out": "900",
                "minimum_out": "895",
                "mode": "ExactIn",
                "slippage_bps": 50,
                "price_impact": "0.01",
                "routes": [{"pool": {"pool_address": "HJPjoWUrhoZBKRNbtr3PFQHoMTmLLGmpvdnVaAe3KXGV", "dex": "Raydium CPMM", "input_token": "So11111111111111111111111111111111111111112", "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v", "amount_in": "1000", "amount_out": "900", "fee": "25", "fee_token": "So11111111111111111111111111111111111111112"}, "percent": 100}],
                "slot": 1,
                "quote_time_ms": 0.1
            }
        }"#;
        let req: SwapRequest = serde_json::from_str(json).unwrap();
        assert!(req.tip.is_none());
    }

    #[test]
    fn test_swap_request_tip_null() {
        let json = r#"{
            "wallet": "6TwqjGNQ8c2aUHvbpAjMd4bdHdone9CTrz3c8S71E2WW",
            "tip": null,
            "quote": {
                "input_token": "So11111111111111111111111111111111111111112",
                "amount_in": "1000",
                "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                "amount_out": "900",
                "minimum_out": "895",
                "mode": "ExactIn",
                "slippage_bps": 50,
                "price_impact": "0.01",
                "routes": [{"pool": {"pool_address": "HJPjoWUrhoZBKRNbtr3PFQHoMTmLLGmpvdnVaAe3KXGV", "dex": "Raydium CPMM", "input_token": "So11111111111111111111111111111111111111112", "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v", "amount_in": "1000", "amount_out": "900", "fee": "25", "fee_token": "So11111111111111111111111111111111111111112"}, "percent": 100}],
                "slot": 1,
                "quote_time_ms": 0.1
            }
        }"#;
        let req: SwapRequest = serde_json::from_str(json).unwrap();
        assert!(req.tip.is_none());
    }

    #[test]
    fn test_swap_request_with_tip() {
        let json = r#"{
            "wallet": "6TwqjGNQ8c2aUHvbpAjMd4bdHdone9CTrz3c8S71E2WW",
            "tip": {
                "address": "96gYZGLnJYVFmbjzopPSU6QiEV5fGqZNyN9nmNhvrZU5",
                "lamports": 10000
            },
            "quote": {
                "input_token": "So11111111111111111111111111111111111111112",
                "amount_in": "1000",
                "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                "amount_out": "900",
                "minimum_out": "895",
                "mode": "ExactIn",
                "slippage_bps": 50,
                "price_impact": "0.01",
                "routes": [{"pool": {"pool_address": "HJPjoWUrhoZBKRNbtr3PFQHoMTmLLGmpvdnVaAe3KXGV", "dex": "Raydium CPMM", "input_token": "So11111111111111111111111111111111111111112", "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v", "amount_in": "1000", "amount_out": "900", "fee": "25", "fee_token": "So11111111111111111111111111111111111111112"}, "percent": 100}],
                "slot": 1,
                "quote_time_ms": 0.1
            }
        }"#;
        let req: SwapRequest = serde_json::from_str(json).unwrap();
        let tip = req.tip.unwrap();
        assert_eq!(tip.address, "96gYZGLnJYVFmbjzopPSU6QiEV5fGqZNyN9nmNhvrZU5");
        assert_eq!(tip.lamports, 10000);
    }

    #[test]
    fn test_swap_request_tip_is_optional_with_other_fields() {
        // All optional fields set EXCEPT tip — should deserialize fine
        let json = r#"{
            "wallet": "6TwqjGNQ8c2aUHvbpAjMd4bdHdone9CTrz3c8S71E2WW",
            "auto_wrap_sol": true,
            "priority_fee": 5000,
            "compute_limit": 400000,
            "simulate": true,
            "quote": {
                "input_token": "So11111111111111111111111111111111111111112",
                "amount_in": "1000",
                "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                "amount_out": "900",
                "minimum_out": "895",
                "mode": "ExactIn",
                "slippage_bps": 50,
                "price_impact": "0.01",
                "routes": [{"pool": {"pool_address": "HJPjoWUrhoZBKRNbtr3PFQHoMTmLLGmpvdnVaAe3KXGV", "dex": "Raydium CPMM", "input_token": "So11111111111111111111111111111111111111112", "output_token": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v", "amount_in": "1000", "amount_out": "900", "fee": "25", "fee_token": "So11111111111111111111111111111111111111112"}, "percent": 100}],
                "slot": 1,
                "quote_time_ms": 0.1
            }
        }"#;
        let req: SwapRequest = serde_json::from_str(json).unwrap();
        assert!(req.tip.is_none());
        assert_eq!(req.auto_wrap_sol, Some(true));
        assert_eq!(req.priority_fee, Some(5000));
        assert_eq!(req.compute_limit, Some(400000));
        assert_eq!(req.simulate, Some(true));
    }
}
