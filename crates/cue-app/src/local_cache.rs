//! Local browser `localStorage` caches for Discover trending, offline Search, and refresh logs.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use cue_core::{Title, TitleId, TitleKind};
use cue_tmdb::TmdbMediaSummary;

const KEY_TRENDING_CACHE: &str = "cue_discover_trending_v1";
const KEY_RECENT_SEARCHES: &str = "cue_recent_searches_v1";
const KEY_SEARCH_CACHE: &str = "cue_search_cache_v1";
const KEY_REFRESH_LOG: &str = "cue_refresh_log_v1";
const KEY_EXTERNAL_ID_CACHE: &str = "cue_external_id_cache_v1";

const MAX_EXTERNAL_ID_CACHE_ENTRIES: usize = 1_000;

const TRENDING_FRESH_MS: i64 = 6 * 3_600 * 1_000;
const MAX_RECENT_SEARCHES: usize = 10;
const MAX_CACHED_SEARCH_QUERIES: usize = 12;

/// Media type filter used in Search and Discover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchMediaFilter {
    #[default]
    All,
    Tv,
    Movie,
}

impl SearchMediaFilter {
    pub fn matches_kind(self, kind: TitleKind) -> bool {
        match self {
            Self::All => true,
            Self::Tv => kind == TitleKind::Tv,
            Self::Movie => kind == TitleKind::Movie,
        }
    }

    pub fn matches_media_type(self, media_type: Option<&str>) -> bool {
        match self {
            Self::All => matches!(media_type, Some("tv" | "movie")),
            Self::Tv => media_type == Some("tv"),
            Self::Movie => media_type == Some("movie"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CachedTrending {
    pub fetched_at_ms: i64,
    pub items: Vec<TmdbMediaSummary>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CachedSearchEntry {
    pub query: String,
    pub cached_at_ms: i64,
    pub results: Vec<TmdbMediaSummary>,
}

/// Returns `true` when cached Discover trending data is still within its 6-hour freshness window.
pub const fn is_trending_fresh(fetched_at_ms: i64, now_ms: i64) -> bool {
    now_ms.saturating_sub(fetched_at_ms) < TRENDING_FRESH_MS
}

/// Filters TMDB summary items by `filter` while dropping non-TV/movie entries.
pub fn filter_summaries_by_kind(
    items: &[TmdbMediaSummary],
    filter: SearchMediaFilter,
) -> Vec<TmdbMediaSummary> {
    items
        .iter()
        .filter(|item| filter.matches_media_type(item.media_type.as_deref()))
        .cloned()
        .collect()
}

/// Prepends `query` to recent searches (case-insensitive dedup, capped at 10).
pub fn push_recent_search(mut history: Vec<String>, query: &str) -> Vec<String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return history;
    }
    let lower = trimmed.to_lowercase();
    history.retain(|entry| entry.to_lowercase() != lower);
    history.insert(0, trimmed.to_string());
    history.truncate(MAX_RECENT_SEARCHES);
    history
}

/// Inserts or updates a cached search response, keeping at most 12 recent queries.
pub fn upsert_search_cache(
    mut entries: Vec<CachedSearchEntry>,
    query: &str,
    results: Vec<TmdbMediaSummary>,
    now_ms: i64,
) -> Vec<CachedSearchEntry> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return entries;
    }
    let lower = trimmed.to_lowercase();
    entries.retain(|entry| entry.query.to_lowercase() != lower);
    entries.insert(
        0,
        CachedSearchEntry {
            query: trimmed.to_string(),
            cached_at_ms: now_ms,
            results,
        },
    );
    entries.truncate(MAX_CACHED_SEARCH_QUERIES);
    entries
}

/// Looks up matching cached results and locally stored [`Title`] records when offline.
pub fn lookup_offline_search(
    query: &str,
    filter: SearchMediaFilter,
    cached_entries: &[CachedSearchEntry],
    local_titles: &BTreeMap<TitleId, Title>,
) -> Vec<TmdbMediaSummary> {
    let trimmed = query.trim().to_lowercase();
    if trimmed.is_empty() {
        return Vec::new();
    }

    if let Some(exact) = cached_entries
        .iter()
        .find(|entry| entry.query.to_lowercase() == trimmed)
    {
        return filter_summaries_by_kind(&exact.results, filter);
    }

    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();

    for entry in cached_entries {
        for item in &entry.results {
            if !filter.matches_media_type(item.media_type.as_deref()) {
                continue;
            }
            let title_text = item
                .name
                .as_deref()
                .or(item.title.as_deref())
                .or(item.original_name.as_deref())
                .or(item.original_title.as_deref())
                .unwrap_or_default()
                .to_lowercase();
            let media_str = item.media_type.as_deref().unwrap_or_default().to_string();
            if title_text.contains(&trimmed) && seen.insert((media_str, item.id)) {
                out.push(item.clone());
            }
        }
    }

    for title in local_titles.values() {
        if !filter.matches_kind(title.kind) {
            continue;
        }
        if title.name.to_lowercase().contains(&trimmed) {
            let media_str = match title.kind {
                TitleKind::Tv => "tv",
                TitleKind::Movie => "movie",
            };
            if seen.insert((media_str.to_string(), title.tmdb_id)) {
                let year_date = title.first_air_date.map(|d| d.to_string());
                out.push(TmdbMediaSummary {
                    id: title.tmdb_id,
                    media_type: Some(media_str.to_string()),
                    name: (title.kind == TitleKind::Tv).then(|| title.name.clone()),
                    title: (title.kind == TitleKind::Movie).then(|| title.name.clone()),
                    poster_path: title.poster_path.clone(),
                    first_air_date: (title.kind == TitleKind::Tv)
                        .then_some(year_date.clone())
                        .flatten(),
                    release_date: (title.kind == TitleKind::Movie)
                        .then_some(year_date)
                        .flatten(),
                    ..TmdbMediaSummary::default()
                });
            }
        }
    }

    out
}

#[cfg(target_arch = "wasm32")]
fn ls_get(key: &str) -> Option<String> {
    let storage = web_sys::window()?.local_storage().ok()??;
    storage.get_item(key).ok()?
}

#[cfg(not(target_arch = "wasm32"))]
fn ls_get(_key: &str) -> Option<String> {
    None
}

#[cfg(target_arch = "wasm32")]
fn ls_set(key: &str, value: &str) {
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.set_item(key, value);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn ls_set(_key: &str, _value: &str) {}

#[cfg(target_arch = "wasm32")]
fn ls_remove(key: &str) {
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.remove_item(key);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn ls_remove(_key: &str) {}

pub fn load_cached_trending() -> Option<CachedTrending> {
    let raw = ls_get(KEY_TRENDING_CACHE)?;
    serde_json::from_str(&raw).ok()
}

pub fn save_cached_trending(cache: &CachedTrending) {
    if let Ok(json) = serde_json::to_string(cache) {
        ls_set(KEY_TRENDING_CACHE, &json);
    }
}

pub fn load_recent_searches() -> Vec<String> {
    ls_get(KEY_RECENT_SEARCHES)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_recent_searches(history: &[String]) {
    if let Ok(json) = serde_json::to_string(history) {
        ls_set(KEY_RECENT_SEARCHES, &json);
    }
}

pub fn clear_recent_searches_storage() {
    ls_remove(KEY_RECENT_SEARCHES);
}

pub fn load_search_cache() -> Vec<CachedSearchEntry> {
    ls_get(KEY_SEARCH_CACHE)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_search_cache(entries: &[CachedSearchEntry]) {
    if let Ok(json) = serde_json::to_string(entries) {
        ls_set(KEY_SEARCH_CACHE, &json);
    }
}

#[derive(Serialize, Deserialize)]
struct StoredRefreshItem {
    id: TitleId,
    at: DateTime<Utc>,
}

pub fn load_refresh_log() -> BTreeMap<TitleId, DateTime<Utc>> {
    let Some(raw) = ls_get(KEY_REFRESH_LOG) else {
        return BTreeMap::new();
    };
    let Ok(items) = serde_json::from_str::<Vec<StoredRefreshItem>>(&raw) else {
        return BTreeMap::new();
    };
    items.into_iter().map(|i| (i.id, i.at)).collect()
}

pub fn save_refresh_log(log: &BTreeMap<TitleId, DateTime<Utc>>) {
    let items: Vec<StoredRefreshItem> = log
        .iter()
        .map(|(&id, &at)| StoredRefreshItem { id, at })
        .collect();
    if let Ok(json) = serde_json::to_string(&items) {
        ls_set(KEY_REFRESH_LOG, &json);
    }
}

/// Cached external ID (`imdb:tt...` or `tvdb:123`) -> resolved TMDB summaries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CachedExternalResolution {
    pub movie_results: Vec<TmdbMediaSummary>,
    pub tv_results: Vec<TmdbMediaSummary>,
}

pub fn load_external_id_cache() -> BTreeMap<String, CachedExternalResolution> {
    ls_get(KEY_EXTERNAL_ID_CACHE)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_external_id_cache(mut cache: BTreeMap<String, CachedExternalResolution>) {
    while cache.len() > MAX_EXTERNAL_ID_CACHE_ENTRIES {
        if let Some(first_key) = cache.keys().next().cloned() {
            cache.remove(&first_key);
        } else {
            break;
        }
    }
    if let Ok(json) = serde_json::to_string(&cache) {
        ls_set(KEY_EXTERNAL_ID_CACHE, &json);
    }
}

#[cfg(test)]
mod tests {
    use cue_core::{TitleDetails, TitleStatus};

    use super::*;

    fn tv_summary(id: u64, name: &str) -> TmdbMediaSummary {
        TmdbMediaSummary {
            id,
            media_type: Some("tv".to_string()),
            name: Some(name.to_string()),
            ..TmdbMediaSummary::default()
        }
    }

    fn movie_summary(id: u64, title: &str) -> TmdbMediaSummary {
        TmdbMediaSummary {
            id,
            media_type: Some("movie".to_string()),
            title: Some(title.to_string()),
            ..TmdbMediaSummary::default()
        }
    }

    #[test]
    fn recent_searches_deduplicate_and_cap_at_10() {
        let mut h = Vec::new();
        for i in 1..=12 {
            h = push_recent_search(h, &format!("Query {i}"));
        }
        assert_eq!(h.len(), 10);
        assert_eq!(h[0], "Query 12");

        h = push_recent_search(h, "  query 5 ");
        assert_eq!(h.len(), 10);
        assert_eq!(h[0], "query 5");
    }

    #[test]
    fn offline_search_and_kind_filters_work_against_cached_results() {
        let cached = upsert_search_cache(
            Vec::new(),
            "signal",
            vec![
                tv_summary(10, "Signal TV"),
                movie_summary(20, "Midnight Signal"),
            ],
            1_000,
        );
        let mut titles = BTreeMap::new();
        titles.insert(
            TitleId::tv(30),
            Title {
                tmdb_id: 30,
                kind: TitleKind::Tv,
                name: "Lost Signal".to_string(),
                poster_path: None,
                status: TitleStatus::ReturningSeries,
                first_air_date: None,
                tint: None,
                details: TitleDetails::default(),
            },
        );

        let all_exact = lookup_offline_search("signal", SearchMediaFilter::All, &cached, &titles);
        assert_eq!(all_exact.len(), 2);

        let movies_only =
            lookup_offline_search("signal", SearchMediaFilter::Movie, &cached, &titles);
        assert_eq!(movies_only.len(), 1);
        assert_eq!(movies_only[0].id, 20);

        let partial_tv = lookup_offline_search("lost", SearchMediaFilter::Tv, &cached, &titles);
        assert_eq!(partial_tv.len(), 1);
        assert_eq!(partial_tv[0].id, 30);
    }

    #[test]
    fn trending_freshness_respects_6_hour_window() {
        assert!(is_trending_fresh(1_000_000, 1_000_000 + 3_600_000));
        assert!(!is_trending_fresh(1_000_000, 1_000_000 + 6 * 3_600 * 1_000));
    }
}
