//! Cache TTL policies, freshness evaluation, and edge/KV cache helpers with stale fallback.

use serde::{Deserialize, Serialize};
use worker::{Cache, Headers, KvStore, Response, console_error};

use crate::routes::ApiRoute;

const SEARCH_FRESH_TTL_SECS: u64 = 300; // 5 minutes
const SEARCH_STALE_WINDOW_SECS: u64 = 3_600; // 1 hour
const TITLE_FRESH_TTL_SECS: u64 = 86_400; // 24 hours
const SEASON_FRESH_TTL_SECS: u64 = 21_600; // 6 hours
const TRENDING_FRESH_TTL_SECS: u64 = 21_600; // 6 hours
const LONG_STALE_WINDOW_SECS: u64 = 604_800; // 7 days

/// Per-route caching rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CachePolicy {
    pub fresh_ttl_secs: u64,
    pub stale_window_secs: u64,
    pub use_kv: bool,
}

impl CachePolicy {
    /// Resolves the cache policy for a route, optionally overriding `fresh_ttl_secs` for testing.
    pub fn for_route(route: &ApiRoute, fresh_override_secs: Option<u64>) -> Option<Self> {
        let mut policy = match route {
            ApiRoute::Search { .. } => Self {
                fresh_ttl_secs: SEARCH_FRESH_TTL_SECS,
                stale_window_secs: SEARCH_STALE_WINDOW_SECS,
                use_kv: false,
            },
            ApiRoute::Title { .. } | ApiRoute::Providers { .. } | ApiRoute::Find { .. } => Self {
                fresh_ttl_secs: TITLE_FRESH_TTL_SECS,
                stale_window_secs: LONG_STALE_WINDOW_SECS,
                use_kv: true,
            },
            ApiRoute::Season { .. } => Self {
                fresh_ttl_secs: SEASON_FRESH_TTL_SECS,
                stale_window_secs: LONG_STALE_WINDOW_SECS,
                use_kv: true,
            },
            ApiRoute::Trending => Self {
                fresh_ttl_secs: TRENDING_FRESH_TTL_SECS,
                stale_window_secs: LONG_STALE_WINDOW_SECS,
                use_kv: true,
            },
            ApiRoute::Health | ApiRoute::ResolveBatch { .. } => return None,
        };
        if let Some(override_secs) = fresh_override_secs {
            policy.fresh_ttl_secs = override_secs.max(1);
        }
        Some(policy)
    }

    /// Total storage retention window (`fresh + stale`), clamped to Cloudflare KV's 60 s minimum.
    pub fn storage_ttl_secs(&self) -> u64 {
        self.fresh_ttl_secs
            .saturating_add(self.stale_window_secs)
            .max(60)
    }
}

/// Envelope stored in Cloudflare Edge Cache and Workers KV so stale entries remain inspectable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedEntry {
    pub stored_at_ms: u64,
    pub body: String,
}

/// Result of comparing a [`CachedEntry`] timestamp against the active [`CachePolicy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheFreshness {
    Fresh { remaining_secs: u64 },
    Stale,
}

/// Evaluates whether a cached entry is still fresh or stale (usable as fallback on upstream error).
pub fn evaluate_freshness(
    entry: &CachedEntry,
    now_ms: u64,
    policy: &CachePolicy,
) -> CacheFreshness {
    let age_secs = now_ms.saturating_sub(entry.stored_at_ms) / 1_000;
    if age_secs < policy.fresh_ttl_secs {
        CacheFreshness::Fresh {
            remaining_secs: policy.fresh_ttl_secs - age_secs,
        }
    } else {
        CacheFreshness::Stale
    }
}

/// Looks up a cached entry in `Cache::default()`, then KV if enabled by `policy`.
pub async fn lookup_cache(
    edge_key: &str,
    kv_key: Option<&str>,
    kv: Option<&KvStore>,
    policy: &CachePolicy,
) -> Option<(CachedEntry, &'static str)> {
    let cache = Cache::default();
    if let Ok(Some(mut cached_resp)) = cache.get(edge_key, false).await
        && let Ok(text) = cached_resp.text().await
        && let Ok(entry) = serde_json::from_str::<CachedEntry>(&text)
    {
        return Some((entry, "EDGE"));
    }

    if policy.use_kv
        && let (Some(kv_store), Some(key)) = (kv, kv_key)
        && let Ok(Some(text)) = kv_store.get(key).text().await
        && let Ok(entry) = serde_json::from_str::<CachedEntry>(&text)
    {
        return Some((entry, "KV"));
    }

    None
}

/// Writes a [`CachedEntry`] to `Cache::default()` and (when enabled) to KV.
pub async fn store_cache(
    edge_key: String,
    kv_key: Option<String>,
    kv: Option<KvStore>,
    policy: CachePolicy,
    entry: CachedEntry,
) {
    let serialized = match serde_json::to_string(&entry) {
        Ok(json) => json,
        Err(err) => {
            console_error!("Failed to serialize cache envelope: {err}");
            return;
        }
    };

    let storage_ttl = policy.storage_ttl_secs();
    if let Ok(headers) = Headers::new()
        .into_ok_with_cache_control(storage_ttl)
        .and_then(|headers| {
            Response::from_bytes(serialized.as_bytes().to_vec())
                .map(|resp| resp.with_headers(headers))
        })
        && let Err(err) = Cache::default().put(edge_key, headers).await
    {
        console_error!("Failed to write edge cache entry: {err}");
    }

    if policy.use_kv
        && let (Some(kv_store), Some(key)) = (kv, kv_key)
    {
        match kv_store.put(&key, serialized) {
            Ok(builder) => {
                if let Err(err) = builder.expiration_ttl(storage_ttl).execute().await {
                    console_error!("Failed to write KV cache entry: {err}");
                }
            }
            Err(err) => console_error!("Failed to prepare KV cache entry: {err}"),
        }
    }
}

trait HeadersCacheExt {
    fn into_ok_with_cache_control(self, max_age_secs: u64) -> worker::Result<Headers>;
}

impl HeadersCacheExt for Headers {
    fn into_ok_with_cache_control(self, max_age_secs: u64) -> worker::Result<Headers> {
        self.set("Content-Type", "application/json")?;
        self.set("Cache-Control", &format!("public, max-age={max_age_secs}"))?;
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routes::TitleKindParam;

    #[test]
    fn route_cache_policies_match_blueprint_ttls() {
        let search = CachePolicy::for_route(
            &ApiRoute::Search {
                query: "severance".into(),
            },
            None,
        )
        .expect("search policy");
        assert_eq!(search.fresh_ttl_secs, 300);
        assert!(!search.use_kv);

        let title = CachePolicy::for_route(
            &ApiRoute::Title {
                kind: TitleKindParam::Tv,
                id: 1,
            },
            None,
        )
        .expect("title policy");
        assert_eq!(title.fresh_ttl_secs, 86_400);
        assert!(title.use_kv);

        let season = CachePolicy::for_route(&ApiRoute::Season { id: 1, season: 1 }, None)
            .expect("season policy");
        assert_eq!(season.fresh_ttl_secs, 21_600);
        assert!(season.use_kv);

        let trending = CachePolicy::for_route(&ApiRoute::Trending, None).expect("trending policy");
        assert_eq!(trending.fresh_ttl_secs, 21_600);
        assert!(trending.use_kv);

        assert!(CachePolicy::for_route(&ApiRoute::Health, None).is_none());
    }

    #[test]
    fn freshness_transitions_from_fresh_to_stale() {
        let policy = CachePolicy::for_route(&ApiRoute::Trending, Some(10)).expect("policy");
        let entry = CachedEntry {
            stored_at_ms: 1_000_000,
            body: "{}".into(),
        };
        assert_eq!(
            evaluate_freshness(&entry, 1_004_500, &policy),
            CacheFreshness::Fresh { remaining_secs: 6 }
        );
        assert_eq!(
            evaluate_freshness(&entry, 1_010_000, &policy),
            CacheFreshness::Stale
        );
    }
}
