use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

pub use flow_trades_core::error::{TradeError, TradeResult};

/// A handler error: a [`TradeError`] mapped onto its HTTP status and JSON body.
#[derive(Debug)]
pub struct ApiError(pub TradeError);

impl From<TradeError> for ApiError {
    fn from(e: TradeError) -> Self {
        ApiError(e)
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for ApiError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let e = self.0;
        let (status, msg) = match &e {
            // Safe to expose: user-facing validation errors
            TradeError::Validation(_) => (StatusCode::BAD_REQUEST, e.to_string()),
            TradeError::PoolNotFound(_) => (StatusCode::NOT_FOUND, e.to_string()),
            TradeError::NoRoute { .. } => (StatusCode::NOT_FOUND, e.to_string()),
            TradeError::SlippageExceeded { .. } => (StatusCode::BAD_REQUEST, e.to_string()),
            // Internal errors: sanitize to prevent leaking RPC URLs, stack traces, etc.
            TradeError::Rpc(_) => {
                tracing::warn!(error = %e, "RPC error in request handler");
                (StatusCode::INTERNAL_SERVER_ERROR, "RPC error".to_string())
            }
            TradeError::Execution(_) => {
                tracing::warn!(error = %e, "execution error in request handler");
                (StatusCode::INTERNAL_SERVER_ERROR, "execution error".to_string())
            }
            TradeError::SimulationFailed { .. } => {
                tracing::warn!(error = %e, "simulation failed in request handler");
                (StatusCode::BAD_REQUEST, "simulation failed".to_string())
            }
            TradeError::Internal(_) => {
                tracing::error!(error = %e, "internal error in request handler");
                (StatusCode::INTERNAL_SERVER_ERROR, "internal error".to_string())
            }
            TradeError::PriceUnavailable(_) => {
                tracing::warn!(error = %e, "price unavailable");
                (StatusCode::SERVICE_UNAVAILABLE, "price unavailable".to_string())
            }
        };
        (status, axum::Json(serde_json::json!({ "error": msg }))).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validation_is_400() {
        let e = ApiError(TradeError::Validation("test".into()));
        let resp = e.into_response();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn test_pool_not_found_is_404() {
        let e = ApiError(TradeError::PoolNotFound("abc".into()));
        let resp = e.into_response();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn test_internal_is_500() {
        let e = ApiError(TradeError::Internal("crash".into()));
        let resp = e.into_response();
        assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }
}
