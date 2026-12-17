//! Uniform JSON error payloads and upstream status mapping for `cue-api`.

use serde::{Deserialize, Serialize};
use worker::{Headers, Response, Result};

/// Wire format returned by every error response: `{ "code": "...", "message": "..." }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ErrorBody<'a> {
    pub code: &'a str,
    pub message: &'a str,
}

/// Owned representation of [`ErrorBody`] used by contract and integration tests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedErrorBody {
    pub code: String,
    pub message: String,
}

/// Structured API error mapped into a safe HTTP JSON response without leaking internals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApiError {
    pub status: u16,
    pub code: &'static str,
    pub message: &'static str,
    pub retry_after_secs: Option<u64>,
}

impl ApiError {
    pub const fn new(status: u16, code: &'static str, message: &'static str) -> Self {
        Self {
            status,
            code,
            message,
            retry_after_secs: None,
        }
    }

    pub const fn with_retry_after(mut self, secs: u64) -> Self {
        self.retry_after_secs = Some(secs);
        self
    }

    pub const fn request_too_large() -> Self {
        Self::new(
            400,
            "request_too_large",
            "Request URL exceeds the 512-byte limit.",
        )
    }

    pub const fn invalid_query() -> Self {
        Self::new(400, "invalid_query", "Query parameter 'q' is invalid.")
    }

    pub const fn missing_query() -> Self {
        Self::new(400, "missing_query", "Query parameter 'q' is required.")
    }

    pub const fn query_too_long() -> Self {
        Self::new(
            400,
            "query_too_long",
            "Query parameter 'q' must be at most 100 characters.",
        )
    }

    pub const fn invalid_kind() -> Self {
        Self::new(400, "invalid_kind", "Title kind must be 'tv' or 'movie'.")
    }

    pub const fn invalid_id() -> Self {
        Self::new(400, "invalid_id", "Title ID must be a positive integer.")
    }

    pub const fn invalid_season() -> Self {
        Self::new(
            400,
            "invalid_season",
            "Season number must be a non-negative integer.",
        )
    }

    pub const fn invalid_external_source() -> Self {
        Self::new(
            400,
            "invalid_external_source",
            "External source must be 'imdb_id' or 'tvdb_id'.",
        )
    }

    pub const fn invalid_external_id() -> Self {
        Self::new(
            400,
            "invalid_external_id",
            "External ID must be a valid IMDb ('tt...') or positive TVDB integer ID.",
        )
    }

    pub const fn invalid_batch_ids() -> Self {
        Self::new(
            400,
            "invalid_batch_ids",
            "Query parameter 'ids' must contain 1 to 10 comma-separated 'imdb:tt...' or 'tvdb:...' entries.",
        )
    }

    pub const fn origin_not_allowed() -> Self {
        Self::new(403, "origin_not_allowed", "Origin is not allowed.")
    }

    pub const fn unauthorized() -> Self {
        Self::new(
            401,
            "unauthorized",
            "Sync device credentials are missing, invalid, or revoked.",
        )
    }

    pub const fn forbidden() -> Self {
        Self::new(
            403,
            "forbidden",
            "This sync group has reached the maximum device limit.",
        )
    }

    pub const fn payload_too_large() -> Self {
        Self::new(
            413,
            "payload_too_large",
            "Encrypted sync record exceeds the 16 KiB limit.",
        )
    }

    pub const fn quota_exceeded() -> Self {
        Self::new(
            413,
            "sync_quota_exceeded",
            "Sync group has reached its 10 MiB storage limit.",
        )
    }

    pub const fn invalid_sync_payload() -> Self {
        Self::new(
            400,
            "invalid_sync_payload",
            "Sync request body is malformed or missing required fields.",
        )
    }

    pub const fn pairing_expired() -> Self {
        Self::new(
            410,
            "pairing_expired",
            "Pairing code or grant is invalid, expired, or used up.",
        )
    }

    pub const fn sync_not_configured() -> Self {
        Self::new(
            503,
            "sync_not_configured",
            "Encrypted sync database is not configured on this server yet.",
        )
    }

    pub const fn not_found() -> Self {
        Self::new(404, "not_found", "The requested resource was not found.")
    }

    pub const fn method_not_allowed() -> Self {
        Self::new(
            405,
            "method_not_allowed",
            "Only GET and OPTIONS requests are supported.",
        )
    }

    pub const fn rate_limited(retry_after_secs: u64) -> Self {
        Self::new(
            429,
            "rate_limited",
            "Too many requests. Please wait a moment and try again.",
        )
        .with_retry_after(retry_after_secs)
    }

    pub const fn missing_secret() -> Self {
        Self::new(500, "missing_secret", "Server configuration is incomplete.")
    }

    pub const fn internal() -> Self {
        Self::new(
            500,
            "internal_error",
            "An unexpected server error occurred.",
        )
    }

    pub const fn upstream_unavailable() -> Self {
        Self::new(
            502,
            "upstream_unavailable",
            "Could not reach the catalog provider.",
        )
    }

    pub const fn upstream_invalid_json() -> Self {
        Self::new(
            502,
            "upstream_invalid_json",
            "Catalog provider returned an unexpected response.",
        )
    }

    pub const fn cache_only() -> Self {
        Self::new(
            503,
            "cache_only",
            "Live catalog lookups are temporarily paused. Cached items remain available.",
        )
    }

    pub const fn budget_exhausted() -> Self {
        Self::new(
            503,
            "budget_exhausted",
            "Daily catalog lookup budget reached. Cached items remain available.",
        )
        .with_retry_after(60)
    }

    /// Returns true when a cached stale entry may be served instead of this upstream error.
    pub fn is_stale_eligible(&self) -> bool {
        matches!(
            self.code,
            "upstream_unavailable"
                | "upstream_error"
                | "upstream_invalid_json"
                | "upstream_rate_limited"
                | "upstream_auth_error"
        )
    }

    /// Serializes this error as `{ "code": "...", "message": "..." }`.
    pub fn body(&self) -> ErrorBody<'static> {
        ErrorBody {
            code: self.code,
            message: self.message,
        }
    }

    /// Converts this error into an HTTP JSON response with `Cache-Control: no-store`.
    pub fn to_response(&self) -> Result<Response> {
        let json = serde_json::to_string(&self.body()).unwrap_or_else(|_| {
            r#"{"code":"internal_error","message":"Internal error."}"#.to_string()
        });
        let headers = Headers::new();
        headers.set("Content-Type", "application/json")?;
        headers.set("Cache-Control", "no-store")?;
        if let Some(secs) = self.retry_after_secs {
            headers.set("Retry-After", &secs.max(1).to_string())?;
        }
        Ok(Response::from_bytes(json.into_bytes())?
            .with_status(self.status)
            .with_headers(headers))
    }
}

/// Maps a non-2xx upstream TMDB HTTP status into a safe [`ApiError`].
pub const fn map_upstream_status(status: u16) -> ApiError {
    match status {
        404 => ApiError::new(
            404,
            "not_found",
            "The requested title or season was not found.",
        ),
        401 | 403 => ApiError::new(
            502,
            "upstream_auth_error",
            "Catalog provider authentication failed.",
        ),
        429 => ApiError::new(
            503,
            "upstream_rate_limited",
            "Catalog provider is temporarily busy. Try again shortly.",
        )
        .with_retry_after(30),
        500..=599 => ApiError::new(
            502,
            "upstream_error",
            "Catalog provider returned an error. Try again shortly.",
        ),
        _ => ApiError::new(
            502,
            "upstream_error",
            "Catalog provider rejected the request.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_upstream_statuses_without_leaking_details() {
        let not_found = map_upstream_status(404);
        assert_eq!(not_found.status, 404);
        assert_eq!(not_found.code, "not_found");
        assert!(!not_found.is_stale_eligible());

        let auth = map_upstream_status(401);
        assert_eq!(auth.status, 502);
        assert_eq!(auth.code, "upstream_auth_error");
        assert!(auth.is_stale_eligible());

        let rate_limited = map_upstream_status(429);
        assert_eq!(rate_limited.status, 503);
        assert_eq!(rate_limited.code, "upstream_rate_limited");
        assert_eq!(rate_limited.retry_after_secs, Some(30));
        assert!(rate_limited.is_stale_eligible());

        let server_err = map_upstream_status(503);
        assert_eq!(server_err.status, 502);
        assert_eq!(server_err.code, "upstream_error");
        assert!(server_err.is_stale_eligible());
    }

    #[test]
    fn serializes_error_body_to_expected_two_field_shape() {
        let err = ApiError::invalid_id();
        let value = serde_json::to_value(err.body()).expect("serialize error body");
        let obj = value.as_object().expect("JSON object");
        assert_eq!(obj.len(), 2);
        assert_eq!(obj.get("code").and_then(|v| v.as_str()), Some("invalid_id"));
        assert!(obj.get("message").and_then(|v| v.as_str()).is_some());
    }
}
