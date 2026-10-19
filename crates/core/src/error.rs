/// Core error type for flow-trades.
#[derive(Debug, thiserror::Error)]
pub enum TradeError {
    #[error("Validation error: {0}")]
    Validation(String),

    #[error("RPC error: {0}")]
    Rpc(String),

    #[error("Execution error: {0}")]
    Execution(String),

    #[error("Simulation failed: {error}")]
    SimulationFailed {
        error: String,
        logs: Vec<String>,
    },

    #[error("Slippage exceeded: expected {expected}, simulated {simulated}")]
    SlippageExceeded {
        expected: u64,
        simulated: u64,
    },

    #[error("Pool not found: {0}")]
    PoolNotFound(String),

    #[error("No route found for {input_mint} -> {output_mint}")]
    NoRoute {
        input_mint: String,
        output_mint: String,
    },

    #[error("Internal error: {0}")]
    Internal(String),

    #[error("Price unavailable: {0}")]
    PriceUnavailable(String),
}

pub type TradeResult<T> = Result<T, TradeError>;

impl From<solana_client::client_error::ClientError> for TradeError {
    fn from(e: solana_client::client_error::ClientError) -> Self {
        TradeError::Rpc(e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validation_error_display() {
        let e = TradeError::Validation("bad input".into());
        assert!(e.to_string().contains("bad input"));
    }

    #[test]
    fn test_no_route_display() {
        let e = TradeError::NoRoute {
            input_mint: "SOL".into(),
            output_mint: "USDC".into(),
        };
        assert!(e.to_string().contains("SOL"));
        assert!(e.to_string().contains("USDC"));
    }
}
