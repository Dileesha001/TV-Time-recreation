//! Browser HTTP client for `cue-api` with timeouts, single retry, offline detection, and typed errors.

use std::fmt;

use cue_core::{EncryptedSyncRecord, SyncDeviceInfo, TitleKind, WrappedPairingRendezvous};
use cue_tmdb::{
    BatchResolveResponse, TmdbMovieDetails, TmdbSearchMultiResponse, TmdbSeasonDetails,
    TmdbTrendingResponse, TmdbTvDetails, TmdbWatchProvidersResponse,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const DEFAULT_API_BASE_URL: &str = "https://cue-api.cue-api.workers.dev";
pub const TMDB_IMAGE_BASE_URL: &str = "https://image.tmdb.org/t/p";
#[cfg(target_arch = "wasm32")]
const REQUEST_TIMEOUT_MS: i32 = 10_000;
#[cfg(target_arch = "wasm32")]
const RETRY_DELAY_MS: i32 = 300;

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
#[derive(Debug, Deserialize)]
struct ApiErrorPayload {
    code: String,
    message: String,
}

/// Typed errors produced by [`ApiClient`].
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiClientError {
    Offline,
    Timeout,
    RateLimited {
        retry_after_secs: Option<u64>,
    },
    CacheOnly,
    NotFound,
    Api {
        status: u16,
        code: String,
        message: String,
    },
    Network(String),
    Decode(String),
}

impl ApiClientError {
    /// Returns calm, sentence-case copy explaining what happened and what to do.
    pub fn user_message(&self) -> String {
        match self {
            Self::Offline => {
                "You’re offline. Your list is available; reconnect to search or load new episodes."
                    .to_string()
            }
            Self::Timeout => {
                "The request timed out. Try again, or open your saved copy.".to_string()
            }
            Self::RateLimited {
                retry_after_secs: Some(secs),
            } => format!("Too many requests right now. Wait {secs} seconds and try again."),
            Self::RateLimited {
                retry_after_secs: None,
            } => "Too many requests right now. Wait a moment and try again.".to_string(),
            Self::CacheOnly => {
                "Live catalog lookups are paused right now. Cached titles remain available."
                    .to_string()
            }
            Self::NotFound => "Couldn’t find that title on TMDB.".to_string(),
            Self::Api { message, .. } if !message.trim().is_empty() => message.clone(),
            Self::Api { .. } | Self::Network(_) | Self::Decode(_) => {
                "Couldn’t load data from the server. Try again, or open your saved copy."
                    .to_string()
            }
        }
    }

    /// Returns `true` when one automatic retry is appropriate.
    pub fn is_retryable(&self) -> bool {
        match self {
            Self::Timeout | Self::Network(_) => true,
            Self::Api { status, .. } => *status == 502 || *status == 503,
            Self::Offline
            | Self::RateLimited { .. }
            | Self::CacheOnly
            | Self::NotFound
            | Self::Decode(_) => false,
        }
    }
}

impl fmt::Display for ApiClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.user_message())
    }
}

impl std::error::Error for ApiClientError {}

/// Builds a TMDB poster/still URL for `size` (e.g. `"w185"` or `"w342"`).
pub fn tmdb_image_url(size: &str, path: Option<&str>) -> Option<String> {
    let raw = path?.trim().trim_start_matches('/');
    let size = size.trim().trim_matches('/');
    if raw.is_empty() || size.is_empty() {
        return None;
    }
    Some(format!("{TMDB_IMAGE_BASE_URL}/{size}/{raw}"))
}

/// Percent-encodes a search query parameter cleanly for UTF-8 input.
pub fn encode_query_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            b' ' => out.push_str("%20"),
            _ => {
                use std::fmt::Write as _;
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

/// Parses a non-2xx HTTP status + optional JSON error body into [`ApiClientError`].
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn parse_http_error(
    status: u16,
    retry_after_header: Option<&str>,
    body: &str,
) -> ApiClientError {
    let parsed = serde_json::from_str::<ApiErrorPayload>(body).ok();
    let code = parsed.as_ref().map(|p| p.code.as_str()).unwrap_or_default();
    let message = parsed
        .as_ref()
        .map(|p| p.message.clone())
        .unwrap_or_else(|| format!("Server returned status {status}."));

    if status == 404 || code == "not_found" {
        return ApiClientError::NotFound;
    }
    if status == 429 || code == "rate_limited" {
        let retry_after_secs = retry_after_header.and_then(|raw| raw.trim().parse::<u64>().ok());
        return ApiClientError::RateLimited { retry_after_secs };
    }
    if code == "cache_only" {
        return ApiClientError::CacheOnly;
    }

    ApiClientError::Api {
        status,
        code: code.to_string(),
        message,
    }
}

/// Client for the `cue-api` Cloudflare Worker.
#[derive(Debug, Clone)]
pub struct ApiClient {
    base_url: String,
}

impl Default for ApiClient {
    fn default() -> Self {
        let base = option_env!("CUE_API_BASE_URL")
            .unwrap_or(DEFAULT_API_BASE_URL)
            .trim()
            .trim_end_matches('/')
            .to_string();
        Self { base_url: base }
    }
}

impl ApiClient {
    #[cfg(test)]
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim().trim_end_matches('/').to_string(),
        }
    }

    pub fn search_url(&self, query: &str) -> String {
        format!(
            "{}/api/search?q={}",
            self.base_url,
            encode_query_component(query.trim())
        )
    }

    pub fn title_url(&self, kind: TitleKind, id: u64) -> String {
        let kind_str = match kind {
            TitleKind::Tv => "tv",
            TitleKind::Movie => "movie",
        };
        format!("{}/api/title/{kind_str}/{id}", self.base_url)
    }

    pub fn season_url(&self, tv_id: u64, season: u32) -> String {
        format!("{}/api/season/{tv_id}/{season}", self.base_url)
    }

    pub fn trending_url(&self) -> String {
        format!("{}/api/trending", self.base_url)
    }

    pub fn providers_url(&self, kind: TitleKind, id: u64) -> String {
        let kind_str = match kind {
            TitleKind::Tv => "tv",
            TitleKind::Movie => "movie",
        };
        format!("{}/api/providers/{kind_str}/{id}", self.base_url)
    }

    #[cfg(test)]
    pub fn find_url(&self, source: &str, external_id: &str) -> String {
        format!(
            "{}/api/find/{}/{}",
            self.base_url,
            encode_query_component(source.trim()),
            encode_query_component(external_id.trim())
        )
    }

    pub fn resolve_batch_url(&self, tokens: &[String]) -> String {
        let joined = tokens.join(",");
        format!(
            "{}/api/resolve?ids={}",
            self.base_url,
            encode_query_component(&joined)
        )
    }

    pub async fn search(&self, query: &str) -> Result<TmdbSearchMultiResponse, ApiClientError> {
        let url = self.search_url(query);
        self.get_json_with_retry(&url).await
    }

    pub async fn get_tv_details(&self, id: u64) -> Result<TmdbTvDetails, ApiClientError> {
        let url = self.title_url(TitleKind::Tv, id);
        self.get_json_with_retry(&url).await
    }

    pub async fn get_movie_details(&self, id: u64) -> Result<TmdbMovieDetails, ApiClientError> {
        let url = self.title_url(TitleKind::Movie, id);
        self.get_json_with_retry(&url).await
    }

    pub async fn get_season(
        &self,
        tv_id: u64,
        season: u32,
    ) -> Result<TmdbSeasonDetails, ApiClientError> {
        let url = self.season_url(tv_id, season);
        self.get_json_with_retry(&url).await
    }

    pub async fn get_trending(&self) -> Result<TmdbTrendingResponse, ApiClientError> {
        let url = self.trending_url();
        self.get_json_with_retry(&url).await
    }

    pub async fn get_watch_providers(
        &self,
        kind: TitleKind,
        id: u64,
    ) -> Result<TmdbWatchProvidersResponse, ApiClientError> {
        let url = self.providers_url(kind, id);
        self.get_json_with_retry(&url).await
    }

    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub async fn resolve_external_ids(
        &self,
        tokens: &[String],
    ) -> Result<BatchResolveResponse, ApiClientError> {
        let url = self.resolve_batch_url(tokens);
        self.get_json_with_retry(&url).await
    }

    pub async fn sync_create_group(
        &self,
        sync_id: &str,
        device_id: &str,
        device_token: &str,
    ) -> Result<(), ApiClientError> {
        #[derive(Serialize)]
        struct Body<'a> {
            sync_id: &'a str,
            device_id: &'a str,
            device_token: &'a str,
        }
        let _: serde_json::Value = self
            .send_json(
                "POST",
                &format!("{}/api/sync/group", self.base_url),
                None,
                Some(&Body {
                    sync_id,
                    device_id,
                    device_token,
                }),
            )
            .await?;
        Ok(())
    }

    pub async fn sync_push(
        &self,
        bearer: &str,
        records: &[EncryptedSyncRecord],
    ) -> Result<SyncPushApiResponse, ApiClientError> {
        #[derive(Serialize)]
        struct Body<'a> {
            records: &'a [EncryptedSyncRecord],
        }
        self.send_json(
            "POST",
            &format!("{}/api/sync/push", self.base_url),
            Some(bearer),
            Some(&Body { records }),
        )
        .await
    }

    pub async fn sync_pull(
        &self,
        bearer: &str,
        since: u64,
        limit: u32,
    ) -> Result<SyncPullApiResponse, ApiClientError> {
        let url = format!(
            "{}/api/sync/pull?since={since}&limit={limit}",
            self.base_url
        );
        self.send_json::<(), _>("GET", &url, Some(bearer), None)
            .await
    }

    pub async fn sync_list_devices(
        &self,
        bearer: &str,
    ) -> Result<Vec<SyncDeviceInfo>, ApiClientError> {
        #[derive(Deserialize)]
        struct Out {
            devices: Vec<SyncDeviceInfo>,
        }
        let out: Out = self
            .send_json::<(), _>(
                "GET",
                &format!("{}/api/sync/devices", self.base_url),
                Some(bearer),
                None,
            )
            .await?;
        Ok(out.devices)
    }

    pub async fn sync_revoke_device(
        &self,
        bearer: &str,
        device_id: &str,
    ) -> Result<(), ApiClientError> {
        #[derive(Serialize)]
        struct Body<'a> {
            device_id: &'a str,
        }
        let _: serde_json::Value = self
            .send_json(
                "POST",
                &format!("{}/api/sync/devices/revoke", self.base_url),
                Some(bearer),
                Some(&Body { device_id }),
            )
            .await?;
        Ok(())
    }

    pub async fn sync_pair_grant(
        &self,
        bearer: &str,
        grant_id: &str,
        bootstrap_token: &str,
    ) -> Result<(), ApiClientError> {
        #[derive(Serialize)]
        struct Body<'a> {
            grant_id: &'a str,
            bootstrap_token: &'a str,
        }
        let _: serde_json::Value = self
            .send_json(
                "POST",
                &format!("{}/api/sync/pair/grant", self.base_url),
                Some(bearer),
                Some(&Body {
                    grant_id,
                    bootstrap_token,
                }),
            )
            .await?;
        Ok(())
    }

    pub async fn sync_pair_create(
        &self,
        bearer: &str,
        wrapped: &WrappedPairingRendezvous,
    ) -> Result<(), ApiClientError> {
        let _: serde_json::Value = self
            .send_json(
                "POST",
                &format!("{}/api/sync/pair/create", self.base_url),
                Some(bearer),
                Some(wrapped),
            )
            .await?;
        Ok(())
    }

    pub async fn sync_pair_fetch(
        &self,
        rendezvous_id: &str,
        mark_failed: bool,
    ) -> Result<WrappedPairingRendezvous, ApiClientError> {
        #[derive(Serialize)]
        struct Body<'a> {
            rendezvous_id: &'a str,
            mark_failed: bool,
        }
        self.send_json(
            "POST",
            &format!("{}/api/sync/pair/fetch", self.base_url),
            None,
            Some(&Body {
                rendezvous_id,
                mark_failed,
            }),
        )
        .await
    }

    pub async fn sync_pair_complete(
        &self,
        sync_id: &str,
        grant_id: &str,
        bootstrap_token: &str,
        device_id: &str,
        device_token: &str,
    ) -> Result<(), ApiClientError> {
        #[derive(Serialize)]
        struct Body<'a> {
            sync_id: &'a str,
            grant_id: &'a str,
            bootstrap_token: &'a str,
            device_id: &'a str,
            device_token: &'a str,
        }
        let _: serde_json::Value = self
            .send_json(
                "POST",
                &format!("{}/api/sync/pair/complete", self.base_url),
                None,
                Some(&Body {
                    sync_id,
                    grant_id,
                    bootstrap_token,
                    device_id,
                    device_token,
                }),
            )
            .await?;
        Ok(())
    }

    pub async fn sync_delete_group(&self, bearer: &str) -> Result<(), ApiClientError> {
        let _: serde_json::Value = self
            .send_json::<(), _>(
                "DELETE",
                &format!("{}/api/sync/group", self.base_url),
                Some(bearer),
                None,
            )
            .await?;
        Ok(())
    }

    async fn send_json<B: Serialize, T: DeserializeOwned>(
        &self,
        method: &str,
        url: &str,
        bearer: Option<&str>,
        body: Option<&B>,
    ) -> Result<T, ApiClientError> {
        #[cfg(target_arch = "wasm32")]
        {
            let body_json = body
                .map(serde_json::to_string)
                .transpose()
                .map_err(|err| ApiClientError::Decode(err.to_string()))?;
            let text = wasm_impl::request_text(method, url, bearer, body_json.as_deref()).await?;
            serde_json::from_str(&text).map_err(|err| ApiClientError::Decode(err.to_string()))
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (method, url, bearer, body);
            Err(ApiClientError::Offline)
        }
    }

    async fn get_json_with_retry<T: DeserializeOwned>(
        &self,
        url: &str,
    ) -> Result<T, ApiClientError> {
        match self.get_json_once(url).await {
            Ok(data) => Ok(data),
            Err(first_err) if first_err.is_retryable() => {
                #[cfg(target_arch = "wasm32")]
                wasm_impl::sleep_ms(RETRY_DELAY_MS).await;
                self.get_json_once(url).await
            }
            Err(err) => Err(err),
        }
    }

    async fn get_json_once<T: DeserializeOwned>(&self, url: &str) -> Result<T, ApiClientError> {
        #[cfg(target_arch = "wasm32")]
        {
            let text = wasm_impl::request_text("GET", url, None, None).await?;
            serde_json::from_str(&text).map_err(|err| ApiClientError::Decode(err.to_string()))
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = url;
            Err(ApiClientError::Offline)
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
pub struct SyncPushApiResponse {
    pub accepted: usize,
    pub next_seq: i64,
    pub total_bytes: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub struct SyncPullApiResponse {
    pub next_seq: i64,
    #[serde(default)]
    pub records: Vec<EncryptedSyncRecord>,
}

#[cfg(target_arch = "wasm32")]
mod wasm_impl {
    use std::cell::Cell;
    use std::rc::Rc;

    use wasm_bindgen::JsCast;
    use wasm_bindgen::JsValue;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{AbortController, Request, RequestInit, RequestMode, Response, Window};

    use super::{ApiClientError, REQUEST_TIMEOUT_MS, parse_http_error};

    struct TimeoutGuard {
        window: Window,
        handle: Option<i32>,
        _cb: Closure<dyn FnMut()>,
    }

    impl Drop for TimeoutGuard {
        fn drop(&mut self) {
            if let Some(handle) = self.handle.take() {
                self.window.clear_timeout_with_handle(handle);
            }
        }
    }

    pub async fn sleep_ms(ms: i32) {
        let promise = js_sys::Promise::new(&mut |resolve, _reject| {
            if let Some(window) = web_sys::window() {
                let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
            } else {
                let _ = resolve.call0(&JsValue::UNDEFINED);
            }
        });
        let _ = JsFuture::from(promise).await;
    }

    pub async fn request_text(
        method: &str,
        url: &str,
        bearer: Option<&str>,
        json_body: Option<&str>,
    ) -> Result<String, ApiClientError> {
        let window = web_sys::window()
            .ok_or_else(|| ApiClientError::Network("browser window unavailable".into()))?;
        if !window.navigator().on_line() {
            return Err(ApiClientError::Offline);
        }

        let controller = AbortController::new()
            .map_err(|_| ApiClientError::Network("could not initialize request abort".into()))?;
        let signal = controller.signal();

        let timed_out = Rc::new(Cell::new(false));
        let timed_out_flag = timed_out.clone();
        let ctrl_clone = controller.clone();
        let timeout_cb = Closure::once(move || {
            timed_out_flag.set(true);
            ctrl_clone.abort();
        });
        let handle = window
            .set_timeout_with_callback_and_timeout_and_arguments_0(
                timeout_cb.as_ref().unchecked_ref(),
                REQUEST_TIMEOUT_MS,
            )
            .ok();
        let _guard = TimeoutGuard {
            window: window.clone(),
            handle,
            _cb: timeout_cb,
        };

        let init = RequestInit::new();
        init.set_method(method);
        init.set_mode(RequestMode::Cors);
        init.set_signal(Some(&signal));

        if bearer.is_some() || json_body.is_some() {
            let headers = web_sys::Headers::new()
                .map_err(|_| ApiClientError::Network("could not construct headers".into()))?;
            if let Some(tok) = bearer {
                let _ = headers.set("Authorization", &format!("Bearer {tok}"));
            }
            if json_body.is_some() {
                let _ = headers.set("Content-Type", "application/json");
            }
            init.set_headers(&headers);
        }

        if let Some(body) = json_body {
            init.set_body(&JsValue::from_str(body));
        }

        let request = Request::new_with_str_and_init(url, &init)
            .map_err(|_| ApiClientError::Network("could not build HTTP request".into()))?;

        let resp_val = match JsFuture::from(window.fetch_with_request(&request)).await {
            Ok(v) => v,
            Err(_) => {
                if !window.navigator().on_line() {
                    return Err(ApiClientError::Offline);
                }
                if timed_out.get() {
                    return Err(ApiClientError::Timeout);
                }
                return Err(ApiClientError::Network(
                    "network request failed before receiving a response".into(),
                ));
            }
        };

        let resp: Response = resp_val
            .dyn_into()
            .map_err(|_| ApiClientError::Network("invalid fetch response object".into()))?;
        let status = resp.status();
        let retry_after = resp.headers().get("Retry-After").ok().flatten();

        let text_promise = resp
            .text()
            .map_err(|_| ApiClientError::Decode("could not read response body".into()))?;
        let text_val = JsFuture::from(text_promise).await.map_err(|_| {
            if timed_out.get() {
                ApiClientError::Timeout
            } else {
                ApiClientError::Network("interrupted while reading response".into())
            }
        })?;
        let body = text_val.as_string().unwrap_or_default();

        if !(200..300).contains(&status) {
            return Err(parse_http_error(status, retry_after.as_deref(), &body));
        }

        Ok(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_encoded_urls_and_image_urls() {
        let client = ApiClient::new("https://api.example/");
        assert_eq!(
            client.search_url("  Severance S2 & More  "),
            "https://api.example/api/search?q=Severance%20S2%20%26%20More"
        );
        assert_eq!(
            client.title_url(TitleKind::Tv, 95396),
            "https://api.example/api/title/tv/95396"
        );
        assert_eq!(
            client.title_url(TitleKind::Movie, 5072),
            "https://api.example/api/title/movie/5072"
        );
        assert_eq!(
            client.season_url(95396, 1),
            "https://api.example/api/season/95396/1"
        );
        assert_eq!(client.trending_url(), "https://api.example/api/trending");
        assert_eq!(
            client.providers_url(TitleKind::Tv, 95396),
            "https://api.example/api/providers/tv/95396"
        );
        assert_eq!(
            client.find_url("imdb_id", "tt0903747"),
            "https://api.example/api/find/imdb_id/tt0903747"
        );
        assert_eq!(
            client.resolve_batch_url(&["imdb:tt0903747".to_string(), "tvdb:81189".to_string()]),
            "https://api.example/api/resolve?ids=imdb%3Att0903747%2Ctvdb%3A81189"
        );

        assert_eq!(
            tmdb_image_url("w185", Some("/poster.jpg")),
            Some("https://image.tmdb.org/t/p/w185/poster.jpg".to_string())
        );
        assert_eq!(tmdb_image_url("w185", Some("")), None);
    }

    #[test]
    fn parses_error_responses_and_retry_eligibility() {
        let rate_limited = parse_http_error(
            429,
            Some("15"),
            r#"{"code":"rate_limited","message":"Slow down"}"#,
        );
        assert_eq!(
            rate_limited,
            ApiClientError::RateLimited {
                retry_after_secs: Some(15)
            }
        );
        assert!(!rate_limited.is_retryable());
        assert!(rate_limited.user_message().contains("15 seconds"));

        let upstream = parse_http_error(
            502,
            None,
            r#"{"code":"upstream_error","message":"Catalog error"}"#,
        );
        assert!(upstream.is_retryable());

        let cache_only = parse_http_error(503, None, r#"{"code":"cache_only","message":"Paused"}"#);
        assert_eq!(cache_only, ApiClientError::CacheOnly);
        assert!(!cache_only.is_retryable());

        assert!(ApiClientError::Timeout.is_retryable());
        assert!(!ApiClientError::Offline.is_retryable());
        assert!(!ApiClientError::NotFound.is_retryable());
    }
}
