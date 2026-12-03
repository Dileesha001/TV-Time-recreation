//! Cloudflare Worker caching proxy for the TMDB API (Phase 0 Spike B).

use serde::{Deserialize, Serialize};
use worker::{
    Cache, Context, Cors, Env, Fetch, Headers, Method, Request, RequestInit, Response, Result,
    RouteContext, Router, Url, console_error, event,
};

const MAX_QUERY_LEN: usize = 100;
const SEARCH_CACHE_TTL_SECS: u32 = 300;

/// Returns the crate name for smoke testing.
pub fn crate_name() -> &'static str {
    "cue-api"
}

#[derive(Serialize)]
struct ErrorBody<'a> {
    code: &'a str,
    message: &'a str,
}

#[derive(Serialize)]
struct HealthResponse {
    ok: bool,
}

#[derive(Deserialize)]
struct SearchParams {
    #[serde(default)]
    q: String,
}

#[derive(Deserialize)]
struct TmdbSearchResponse {
    #[serde(default)]
    results: Vec<TmdbSearchItem>,
}

#[derive(Deserialize)]
struct TmdbSearchItem {
    id: u64,
    #[serde(default)]
    media_type: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    first_air_date: Option<String>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    poster_path: Option<String>,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
struct TrimmedSearchResponse {
    query: String,
    results: Vec<TrimmedSearchItem>,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
struct TrimmedSearchItem {
    id: u64,
    kind: &'static str,
    name: String,
    year: Option<String>,
    poster_path: Option<String>,
}

fn json_error(status: u16, code: &str, message: &str) -> Result<Response> {
    let body = ErrorBody { code, message };
    Ok(Response::from_json(&body)?.with_status(status))
}

fn normalize_query(raw: &str) -> std::result::Result<String, (&'static str, &'static str)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(("missing_query", "Query parameter 'q' is required."));
    }
    if trimmed.chars().count() > MAX_QUERY_LEN {
        return Err((
            "query_too_long",
            "Query parameter 'q' must be at most 100 characters.",
        ));
    }
    Ok(trimmed.to_string())
}

fn trim_tmdb_search(query: String, payload: TmdbSearchResponse) -> TrimmedSearchResponse {
    let results = payload
        .results
        .into_iter()
        .filter_map(|item| {
            let media_type = item.media_type.as_deref()?;
            let (kind, raw_name, raw_date) = match media_type {
                "tv" => ("tv", item.name.or(item.title), item.first_air_date),
                "movie" => ("movie", item.title.or(item.name), item.release_date),
                _ => return None,
            };
            let name = raw_name?.trim().to_string();
            if name.is_empty() {
                return None;
            }
            let year = raw_date
                .as_deref()
                .and_then(|d| d.get(0..4))
                .filter(|y| y.len() == 4 && y.chars().all(|c| c.is_ascii_digit()))
                .map(ToOwned::to_owned);
            Some(TrimmedSearchItem {
                id: item.id,
                kind,
                name,
                year,
                poster_path: item.poster_path,
            })
        })
        .take(20)
        .collect();

    TrimmedSearchResponse { query, results }
}

fn cors_policy() -> Cors {
    Cors::default()
        .with_origins(["*"])
        .with_methods([Method::Get, Method::Options])
        .with_allowed_headers(["Content-Type"])
}

#[event(fetch)]
async fn fetch(req: Request, env: Env, ctx: Context) -> Result<Response> {
    console_error_panic_hook::set_once();

    let cors = cors_policy();
    if req.method() == Method::Options {
        return Response::empty()?.with_cors(&cors);
    }

    let router = Router::with_data(ctx);
    let resp = router
        .get("/api/health", |_, _| {
            Response::from_json(&HealthResponse { ok: true })
        })
        .get_async("/api/search", handle_search)
        .run(req, env)
        .await?;

    resp.with_cors(&cors)
}

async fn handle_search(req: Request, ctx: RouteContext<Context>) -> Result<Response> {
    let params: SearchParams = match req.query() {
        Ok(p) => p,
        Err(_) => return json_error(400, "invalid_query", "Could not parse query parameters."),
    };

    let query = match normalize_query(&params.q) {
        Ok(q) => q,
        Err((code, msg)) => return json_error(400, code, msg),
    };

    let canonical_key = match Url::parse_with_params(
        "https://cue-api.cache/v1/search",
        &[("q", query.to_lowercase().as_str())],
    ) {
        Ok(u) => u.to_string(),
        Err(_) => return json_error(500, "internal_error", "Failed to build cache key."),
    };

    let cache = Cache::default();
    if let Ok(Some(mut cached)) = cache.get(&canonical_key, false).await {
        let bytes = cached.bytes().await?;
        return build_cached_json_response(bytes, "HIT-EDGE");
    }

    let kv = ctx.kv("CACHE").ok();
    let kv_key = format!("search:v1:{}", query.to_lowercase());
    if let Some(ref kv_store) = kv
        && let Ok(Some(cached_json)) = kv_store
            .get(&kv_key)
            .cache_ttl(u64::from(SEARCH_CACHE_TTL_SECS))
            .text()
            .await
    {
        return build_cached_json_response(cached_json.into_bytes(), "HIT-KV");
    }

    let token = match ctx.secret("TMDB_READ_ACCESS_TOKEN") {
        Ok(secret) => secret.to_string(),
        Err(err) => {
            console_error!("Missing TMDB_READ_ACCESS_TOKEN secret: {err}");
            return json_error(500, "missing_secret", "Server configuration is incomplete.");
        }
    };

    let tmdb_url = match Url::parse_with_params(
        "https://api.themoviedb.org/3/search/multi",
        &[
            ("query", query.as_str()),
            ("include_adult", "false"),
            ("language", "en-US"),
            ("page", "1"),
        ],
    ) {
        Ok(u) => u,
        Err(_) => return json_error(500, "internal_error", "Failed to build upstream URL."),
    };

    let headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {token}"))?;
    headers.set("Accept", "application/json")?;
    headers.set("User-Agent", "Cue/0.1")?;

    let mut init = RequestInit::new();
    init.with_method(Method::Get).with_headers(headers);

    let upstream_req = Request::new_with_init(tmdb_url.as_str(), &init)?;
    let mut upstream_resp = match Fetch::Request(upstream_req).send().await {
        Ok(r) => r,
        Err(err) => {
            console_error!("TMDB fetch error: {err}");
            return json_error(502, "upstream_unavailable", "Could not reach TMDB.");
        }
    };

    if upstream_resp.status_code() >= 400 {
        let status = upstream_resp.status_code();
        console_error!("TMDB returned status {status}");
        return json_error(502, "upstream_error", "TMDB returned an error response.");
    }

    let tmdb_payload: TmdbSearchResponse = match upstream_resp.json().await {
        Ok(data) => data,
        Err(err) => {
            console_error!("Failed to parse TMDB JSON: {err}");
            return json_error(
                502,
                "upstream_invalid_json",
                "TMDB returned an unexpected response.",
            );
        }
    };

    let trimmed = trim_tmdb_search(query, tmdb_payload);
    let json_text = match serde_json::to_string(&trimmed) {
        Ok(s) => s,
        Err(_) => return json_error(500, "internal_error", "Failed to serialize search results."),
    };
    let mut resp = build_cached_json_response(json_text.clone().into_bytes(), "MISS")?;

    let edge_resp = resp.cloned().ok();
    ctx.data.wait_until(async move {
        if let Some(resp_to_cache) = edge_resp
            && let Err(err) = cache.put(canonical_key, resp_to_cache).await
        {
            console_error!("Failed to store edge cache entry: {err}");
        }
        if let Some(kv_store) = kv {
            match kv_store.put(&kv_key, json_text) {
                Ok(builder) => {
                    if let Err(err) = builder
                        .expiration_ttl(u64::from(SEARCH_CACHE_TTL_SECS))
                        .execute()
                        .await
                    {
                        console_error!("Failed to store KV cache entry: {err}");
                    }
                }
                Err(err) => console_error!("Failed to prepare KV put: {err}"),
            }
        }
    });

    Ok(resp)
}

fn build_cached_json_response(bytes: Vec<u8>, cache_status: &str) -> Result<Response> {
    let headers = Headers::new();
    headers.set("Content-Type", "application/json")?;
    headers.set(
        "Cache-Control",
        &format!("public, max-age={SEARCH_CACHE_TTL_SECS}"),
    )?;
    headers.set("X-Cue-Cache", cache_status)?;
    Ok(Response::from_bytes(bytes)?.with_headers(headers))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_test() {
        assert_eq!(crate_name(), "cue-api");
    }

    #[test]
    fn rejects_empty_and_oversized_queries() {
        assert_eq!(normalize_query("   ").unwrap_err().0, "missing_query");
        let long = "a".repeat(101);
        assert_eq!(normalize_query(&long).unwrap_err().0, "query_too_long");
        assert_eq!(normalize_query("  severance  ").unwrap(), "severance");
    }

    #[test]
    fn trims_tmdb_search_results_and_ignores_people() {
        let raw = r#"{
            "results": [
                {
                    "id": 95396,
                    "media_type": "tv",
                    "name": "Severance",
                    "first_air_date": "2022-02-18",
                    "poster_path": "/p1.jpg"
                },
                {
                    "id": 42,
                    "media_type": "person",
                    "name": "Adam Scott"
                },
                {
                    "id": 100,
                    "media_type": "movie",
                    "title": "Example Movie",
                    "release_date": ""
                }
            ]
        }"#;
        let parsed: TmdbSearchResponse = serde_json::from_str(raw).unwrap();
        let trimmed = trim_tmdb_search("severance".to_string(), parsed);
        assert_eq!(
            trimmed,
            TrimmedSearchResponse {
                query: "severance".to_string(),
                results: vec![
                    TrimmedSearchItem {
                        id: 95396,
                        kind: "tv",
                        name: "Severance".to_string(),
                        year: Some("2022".to_string()),
                        poster_path: Some("/p1.jpg".to_string()),
                    },
                    TrimmedSearchItem {
                        id: 100,
                        kind: "movie",
                        name: "Example Movie".to_string(),
                        year: None,
                        poster_path: None,
                    },
                ],
            }
        );
    }
}
