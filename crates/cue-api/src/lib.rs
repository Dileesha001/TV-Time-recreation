//! Cloudflare Worker caching proxy for the TMDB v3 API.

pub mod abuse;
pub mod cache;
pub mod error;
pub mod routes;
pub mod trim;

use std::sync::{Mutex, OnceLock};

use serde::Serialize;
use worker::{
    Context, Date, Env, Fetch, Headers, Method, Request, RequestInit, Response, Result,
    console_error, event,
};

use crate::abuse::{
    AbuseConfig, DEFAULT_DAILY_UPSTREAM_CAP, DEFAULT_MISS_RATE_LIMIT_PER_MIN,
    DEFAULT_RATE_LIMIT_PER_MIN, RateLimiter, UpstreamLimitReason, client_key_from_headers,
    is_truthy_flag, parse_positive_u32,
};
use crate::cache::{
    CacheFreshness, CachePolicy, CachedEntry, evaluate_freshness, lookup_cache, store_cache,
};
use crate::error::{ApiError, map_upstream_status};
use crate::routes::{
    ApiRoute, DEFAULT_ALLOWED_ORIGINS, TitleKindParam, cache_key_url, is_allowed_origin,
    kv_cache_key, parse_route, tmdb_url,
};
use crate::trim::{attach_omdb_rating, extract_imdb_id, trim_for_route};

const DEFAULT_TMDB_BASE_URL: &str = "https://api.themoviedb.org/3";
const STALE_CLIENT_MAX_AGE_SECS: u64 = 60;

static RATE_LIMITER: OnceLock<Mutex<RateLimiter>> = OnceLock::new();

fn limiter() -> &'static Mutex<RateLimiter> {
    RATE_LIMITER.get_or_init(|| Mutex::new(RateLimiter::new()))
}

/// Returns the crate name for smoke testing.
pub fn crate_name() -> &'static str {
    "cue-api"
}

#[derive(Serialize)]
struct HealthResponse {
    ok: bool,
}

fn env_var_string(env: &Env, name: &str) -> Option<String> {
    env.var(name).ok().map(|v| v.to_string())
}

fn read_abuse_config(env: &Env) -> AbuseConfig {
    AbuseConfig {
        cache_only: is_truthy_flag(env_var_string(env, "CACHE_ONLY").as_deref()),
        rate_limit_per_min: parse_positive_u32(
            env_var_string(env, "RATE_LIMIT_PER_MIN").as_deref(),
            DEFAULT_RATE_LIMIT_PER_MIN,
        ),
        miss_rate_limit_per_min: parse_positive_u32(
            env_var_string(env, "MISS_RATE_LIMIT_PER_MIN").as_deref(),
            DEFAULT_MISS_RATE_LIMIT_PER_MIN,
        ),
        daily_upstream_cap: parse_positive_u32(
            env_var_string(env, "DAILY_UPSTREAM_CAP").as_deref(),
            DEFAULT_DAILY_UPSTREAM_CAP,
        ),
    }
}

fn read_fresh_override_secs(env: &Env) -> Option<u64> {
    env_var_string(env, "CACHE_TTL_OVERRIDE_SECS")
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .filter(|&secs| secs > 0)
}

fn attach_cors_headers(
    resp: &mut Response,
    origin: Option<&str>,
    allowed_origins: &str,
) -> Result<()> {
    let headers = resp.headers_mut();
    headers.set("Vary", "Origin")?;
    if let Some(origin_value) = origin
        && is_allowed_origin(origin_value, allowed_origins)
    {
        headers.set("Access-Control-Allow-Origin", origin_value)?;
        headers.set("Access-Control-Allow-Methods", "GET, OPTIONS")?;
        headers.set("Access-Control-Allow-Headers", "Content-Type")?;
        headers.set("Access-Control-Max-Age", "86400")?;
    }
    Ok(())
}

fn build_json_response(
    bytes: Vec<u8>,
    cache_status: &str,
    cache_control: &str,
    is_stale: bool,
) -> std::result::Result<Response, ApiError> {
    let headers = Headers::new();
    headers
        .set("Content-Type", "application/json")
        .map_err(|_| ApiError::internal())?;
    headers
        .set("Cache-Control", cache_control)
        .map_err(|_| ApiError::internal())?;
    headers
        .set("X-Cue-Cache", cache_status)
        .map_err(|_| ApiError::internal())?;
    if is_stale {
        headers
            .set("Warning", "110 - \"Response is Stale\"")
            .map_err(|_| ApiError::internal())?;
    }
    Response::from_bytes(bytes)
        .map(|resp| resp.with_headers(headers))
        .map_err(|_| ApiError::internal())
}

#[derive(serde::Deserialize)]
struct OmdbPartial {
    #[serde(rename = "imdbRating")]
    imdb_rating: Option<String>,
    #[serde(rename = "imdbVotes")]
    imdb_votes: Option<String>,
}

async fn maybe_attach_omdb(env: &Env, kind: TitleKindParam, trimmed_json: String) -> String {
    let omdb_key = env
        .secret("OMDB_API_KEY")
        .map(|s| s.to_string())
        .ok()
        .or_else(|| env_var_string(env, "OMDB_API_KEY"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let Some(omdb_key) = omdb_key else {
        return trimmed_json;
    };
    let Some(imdb_id) = extract_imdb_id(&trimmed_json, kind) else {
        return trimmed_json;
    };
    let Ok(omdb_url) = worker::Url::parse_with_params(
        "https://www.omdbapi.com/",
        &[("i", imdb_id.as_str()), ("apikey", omdb_key.as_str())],
    ) else {
        return trimmed_json;
    };

    let headers = Headers::new();
    let _ = headers.set("Accept", "application/json");
    let mut init = RequestInit::new();
    init.with_method(Method::Get).with_headers(headers);
    let Ok(req) = Request::new_with_init(omdb_url.as_str(), &init) else {
        return trimmed_json;
    };
    let Ok(mut resp) = Fetch::Request(req).send().await else {
        return trimmed_json;
    };
    if resp.status_code() >= 400 {
        return trimmed_json;
    }
    let Ok(body) = resp.text().await else {
        return trimmed_json;
    };
    let Ok(parsed) = serde_json::from_str::<OmdbPartial>(&body) else {
        return trimmed_json;
    };
    let Some(rating) = parsed
        .imdb_rating
        .as_deref()
        .and_then(|s| s.trim().parse::<f64>().ok())
    else {
        return trimmed_json;
    };
    let votes = parsed
        .imdb_votes
        .as_deref()
        .and_then(|s| s.replace(',', "").trim().parse::<u32>().ok());

    attach_omdb_rating(&trimmed_json, kind, rating, votes).unwrap_or(trimmed_json)
}

async fn fetch_tmdb_trimmed(env: &Env, route: &ApiRoute) -> std::result::Result<String, ApiError> {
    let token = env
        .secret("TMDB_READ_ACCESS_TOKEN")
        .or_else(|_| env.secret("TMDB_TOKEN"))
        .map(|secret| secret.to_string())
        .map_err(|err| {
            console_error!("Missing TMDB read access token secret: {err}");
            ApiError::missing_secret()
        })?;

    let base_url = env_var_string(env, "TMDB_BASE_URL")
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_TMDB_BASE_URL.to_string());
    let upstream_url = tmdb_url(&base_url, route)?;

    let headers = Headers::new();
    headers
        .set("Authorization", &format!("Bearer {token}"))
        .map_err(|_| ApiError::internal())?;
    headers
        .set("Accept", "application/json")
        .map_err(|_| ApiError::internal())?;
    headers
        .set("User-Agent", "Cue/0.1")
        .map_err(|_| ApiError::internal())?;

    let mut init = RequestInit::new();
    init.with_method(Method::Get).with_headers(headers);

    let upstream_req =
        Request::new_with_init(upstream_url.as_str(), &init).map_err(|_| ApiError::internal())?;
    let mut upstream_resp = match Fetch::Request(upstream_req).send().await {
        Ok(resp) => resp,
        Err(err) => {
            console_error!("TMDB fetch error: {err}");
            return Err(ApiError::upstream_unavailable());
        }
    };

    let status = upstream_resp.status_code();
    if status >= 400 {
        console_error!("TMDB returned status {status}");
        return Err(map_upstream_status(status));
    }

    let raw_body = upstream_resp.text().await.map_err(|err| {
        console_error!("Failed to read TMDB response body: {err}");
        ApiError::upstream_invalid_json()
    })?;
    let trimmed = trim_for_route(route, &raw_body)?;
    if let ApiRoute::Title { kind, .. } = route {
        return Ok(maybe_attach_omdb(env, *kind, trimmed).await);
    }
    Ok(trimmed)
}

async fn handle_request(
    req: Request,
    env: &Env,
    ctx: &Context,
) -> std::result::Result<Response, ApiError> {
    let abuse_cfg = read_abuse_config(env);
    let now_ms = Date::now().as_millis();

    let cf_ip = req.headers().get("CF-Connecting-IP").ok().flatten();
    let xff = req.headers().get("X-Forwarded-For").ok().flatten();
    let client_key = client_key_from_headers(cf_ip.as_deref(), xff.as_deref());

    if let Ok(mut guard) = limiter().lock()
        && let Err(retry_after) =
            guard.check_request(&client_key, now_ms, abuse_cfg.rate_limit_per_min)
    {
        console_error!("Client rate limit exceeded");
        return Err(ApiError::rate_limited(retry_after));
    }

    let method_str = req.method().to_string();
    let full_url = req.url().map_err(|_| ApiError::invalid_query())?;
    let route = parse_route(&method_str, full_url.as_str())?;

    if matches!(route, ApiRoute::Health) {
        let body =
            serde_json::to_vec(&HealthResponse { ok: true }).map_err(|_| ApiError::internal())?;
        return build_json_response(body, "BYPASS", "no-store", false);
    }

    let fresh_override = read_fresh_override_secs(env);
    let policy = CachePolicy::for_route(&route, fresh_override).ok_or_else(ApiError::internal)?;
    let edge_key = cache_key_url(&route).ok_or_else(ApiError::internal)?;
    let kv_key = kv_cache_key(&route);
    let kv = if policy.use_kv {
        env.kv("CACHE").ok()
    } else {
        None
    };

    let mut stale_entry: Option<CachedEntry> = None;
    if let Some((entry, source)) =
        lookup_cache(&edge_key, kv_key.as_deref(), kv.as_ref(), &policy).await
    {
        match evaluate_freshness(&entry, now_ms, &policy) {
            CacheFreshness::Fresh { remaining_secs } => {
                let cache_control = format!(
                    "public, max-age={remaining_secs}, stale-while-revalidate={}",
                    policy.stale_window_secs
                );
                return build_json_response(
                    entry.body.into_bytes(),
                    &format!("HIT-{source}"),
                    &cache_control,
                    false,
                );
            }
            CacheFreshness::Stale => {
                stale_entry = Some(entry);
            }
        }
    }

    if abuse_cfg.cache_only {
        if let Some(stale) = stale_entry {
            return build_json_response(
                stale.body.into_bytes(),
                "STALE-CACHE-ONLY",
                &format!("public, max-age={STALE_CLIENT_MAX_AGE_SECS}"),
                true,
            );
        }
        return Err(ApiError::cache_only());
    }

    let miss_check = limiter().lock().map(|mut guard| {
        guard.check_upstream_miss(
            &client_key,
            now_ms,
            abuse_cfg.miss_rate_limit_per_min,
            abuse_cfg.daily_upstream_cap,
        )
    });

    if let Ok(result) = miss_check {
        match result {
            Ok(budget) => {
                if budget.crossed_alert_threshold {
                    console_error!(
                        "Alert: daily TMDB upstream calls reached {} (80% cap threshold)",
                        budget.daily_count
                    );
                }
            }
            Err(UpstreamLimitReason::ClientRateLimited { retry_after_secs }) => {
                console_error!("Client upstream miss rate limit exceeded");
                if let Some(stale) = stale_entry {
                    return build_json_response(
                        stale.body.into_bytes(),
                        "STALE",
                        &format!("public, max-age={STALE_CLIENT_MAX_AGE_SECS}"),
                        true,
                    );
                }
                return Err(ApiError::rate_limited(retry_after_secs));
            }
            Err(UpstreamLimitReason::DailyCapReached) => {
                console_error!("Daily TMDB upstream call cap reached");
                if let Some(stale) = stale_entry {
                    return build_json_response(
                        stale.body.into_bytes(),
                        "STALE",
                        &format!("public, max-age={STALE_CLIENT_MAX_AGE_SECS}"),
                        true,
                    );
                }
                return Err(ApiError::budget_exhausted());
            }
        }
    }

    match fetch_tmdb_trimmed(env, &route).await {
        Ok(trimmed_json) => {
            let cache_status = if stale_entry.is_some() {
                "REVALIDATED"
            } else {
                "MISS"
            };
            let cache_control = format!(
                "public, max-age={}, stale-while-revalidate={}",
                policy.fresh_ttl_secs, policy.stale_window_secs
            );
            let resp = build_json_response(
                trimmed_json.as_bytes().to_vec(),
                cache_status,
                &cache_control,
                false,
            )?;
            let entry = CachedEntry {
                stored_at_ms: now_ms,
                body: trimmed_json,
            };
            ctx.wait_until(store_cache(edge_key, kv_key, kv, policy, entry));
            Ok(resp)
        }
        Err(api_err) => {
            if api_err.is_stale_eligible()
                && let Some(stale) = stale_entry
            {
                console_error!(
                    "Serving stale cache entry for {} after upstream error ({})",
                    edge_key,
                    api_err.code
                );
                return build_json_response(
                    stale.body.into_bytes(),
                    "STALE",
                    &format!("public, max-age={STALE_CLIENT_MAX_AGE_SECS}"),
                    true,
                );
            }
            Err(api_err)
        }
    }
}

#[event(fetch)]
async fn fetch(req: Request, env: Env, ctx: Context) -> Result<Response> {
    console_error_panic_hook::set_once();

    let origin = req.headers().get("Origin").ok().flatten();
    let allowed_origins =
        env_var_string(&env, "ALLOWED_ORIGINS").unwrap_or_else(|| DEFAULT_ALLOWED_ORIGINS.into());

    let mut resp = if req.method() == Method::Options {
        match origin.as_deref() {
            Some(origin_value) if !is_allowed_origin(origin_value, &allowed_origins) => {
                ApiError::origin_not_allowed().to_response()?
            }
            _ => Response::empty()?.with_status(204),
        }
    } else {
        match handle_request(req, &env, &ctx).await {
            Ok(response) => response,
            Err(api_err) => api_err.to_response()?,
        }
    };

    attach_cors_headers(&mut resp, origin.as_deref(), &allowed_origins)?;
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_test() {
        assert_eq!(crate_name(), "cue-api");
    }
}
