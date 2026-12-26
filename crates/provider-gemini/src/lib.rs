//! Gemini API-key native wire codec.
//!
//! Reference: `CLIProxyAPI` 62c58a7480f3544d8cf08e7f3aadb1a1192a8949,
//! `internal/runtime/executor/gemini_executor.go` and translator/gemini.
//! MIT attribution is retained in `THIRD_PARTY_NOTICES.md`.
#![deny(unsafe_code)]

/// Antigravity OAuth and native Cloud Code wire boundary.
pub mod antigravity;
mod request;
mod response;
use gateway_core::{ErrorScope, GatewayError, GatewayErrorCode};
pub use request::{
    GeminiEndpoint, build_count_request, build_request, decode_count, parse_catalog,
};
pub use response::GeminiDecoder;
#[cfg(test)]
mod tests;

fn invalid() -> GatewayError {
    GatewayError::new(GatewayErrorCode::ClientRequestError, ErrorScope::Request)
}
fn protocol_error() -> GatewayError {
    GatewayError::new(GatewayErrorCode::UpstreamProtocolError, ErrorScope::Stream)
}
