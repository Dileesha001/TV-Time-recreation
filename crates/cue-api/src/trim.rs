//! Trims raw TMDB v3 JSON payloads down to the `cue-tmdb` contract types.

use cue_tmdb::{
    TmdbMediaSummary, TmdbMovieDetails, TmdbSearchMultiResponse, TmdbSeasonDetails,
    TmdbTrendingResponse, TmdbTvDetails,
};

use crate::error::ApiError;
use crate::routes::{ApiRoute, TitleKindParam};

const MAX_LIST_ITEMS: usize = 20;

fn has_non_empty_name(primary: Option<&str>, fallback: Option<&str>) -> bool {
    [primary, fallback]
        .into_iter()
        .flatten()
        .any(|s| !s.trim().is_empty())
}

fn trim_media_summaries(items: Vec<TmdbMediaSummary>) -> Vec<TmdbMediaSummary> {
    items
        .into_iter()
        .filter_map(|mut item| {
            let valid = match item.media_type.as_deref() {
                Some("tv") => {
                    has_non_empty_name(item.name.as_deref(), item.original_name.as_deref())
                }
                Some("movie") => {
                    has_non_empty_name(item.title.as_deref(), item.original_title.as_deref())
                }
                _ => false,
            };
            if !valid {
                return None;
            }
            // Strip bulky list fields the client search/trending UI does not use.
            item.overview = None;
            item.backdrop_path = None;
            Some(item)
        })
        .take(MAX_LIST_ITEMS)
        .collect()
}

/// Trims a TMDB `/3/search/multi` response into a compact `cue_tmdb::TmdbSearchMultiResponse`.
pub fn trim_search_response(raw_json: &str) -> Result<String, ApiError> {
    let mut parsed: TmdbSearchMultiResponse =
        serde_json::from_str(raw_json).map_err(|_| ApiError::upstream_invalid_json())?;
    parsed.results = trim_media_summaries(parsed.results);
    serde_json::to_string(&parsed).map_err(|_| ApiError::internal())
}

/// Trims a TMDB `/3/trending/all/week` response into a compact `cue_tmdb::TmdbTrendingResponse`.
pub fn trim_trending_response(raw_json: &str) -> Result<String, ApiError> {
    let mut parsed: TmdbTrendingResponse =
        serde_json::from_str(raw_json).map_err(|_| ApiError::upstream_invalid_json())?;
    parsed.results = trim_media_summaries(parsed.results);
    serde_json::to_string(&parsed).map_err(|_| ApiError::internal())
}

/// Trims a TMDB `/3/tv/{id}` response via `cue_tmdb::TmdbTvDetails`.
pub fn trim_tv_details(raw_json: &str) -> Result<String, ApiError> {
    let parsed: TmdbTvDetails =
        serde_json::from_str(raw_json).map_err(|_| ApiError::upstream_invalid_json())?;
    serde_json::to_string(&parsed).map_err(|_| ApiError::internal())
}

/// Trims a TMDB `/3/movie/{id}` response via `cue_tmdb::TmdbMovieDetails`.
pub fn trim_movie_details(raw_json: &str) -> Result<String, ApiError> {
    let parsed: TmdbMovieDetails =
        serde_json::from_str(raw_json).map_err(|_| ApiError::upstream_invalid_json())?;
    serde_json::to_string(&parsed).map_err(|_| ApiError::internal())
}

/// Trims a TMDB `/3/tv/{id}/season/{n}` response via `cue_tmdb::TmdbSeasonDetails`.
pub fn trim_season_details(raw_json: &str) -> Result<String, ApiError> {
    let parsed: TmdbSeasonDetails =
        serde_json::from_str(raw_json).map_err(|_| ApiError::upstream_invalid_json())?;
    serde_json::to_string(&parsed).map_err(|_| ApiError::internal())
}

/// Dispatches trimming based on the validated [`ApiRoute`].
pub fn trim_for_route(route: &ApiRoute, raw_json: &str) -> Result<String, ApiError> {
    match route {
        ApiRoute::Search { .. } => trim_search_response(raw_json),
        ApiRoute::Title {
            kind: TitleKindParam::Tv,
            ..
        } => trim_tv_details(raw_json),
        ApiRoute::Title {
            kind: TitleKindParam::Movie,
            ..
        } => trim_movie_details(raw_json),
        ApiRoute::Season { .. } => trim_season_details(raw_json),
        ApiRoute::Trending => trim_trending_response(raw_json),
        ApiRoute::Health => Err(ApiError::internal()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_search_drops_people_and_caps_at_20() {
        let mut results = vec![serde_json::json!({
            "id": 999,
            "media_type": "person",
            "name": "Actor"
        })];
        for i in 1..=25 {
            results.push(serde_json::json!({
                "id": i,
                "media_type": "tv",
                "name": format!("Show {i}"),
                "overview": "Long unused overview",
                "backdrop_path": "/big-backdrop.jpg",
                "first_air_date": "2024-01-01"
            }));
        }
        let raw = serde_json::json!({
            "page": 1,
            "total_pages": 2,
            "total_results": 26,
            "results": results
        })
        .to_string();

        let trimmed_json = trim_search_response(&raw).expect("trim search");
        let parsed: TmdbSearchMultiResponse =
            serde_json::from_str(&trimmed_json).expect("re-parse trimmed search");
        assert_eq!(parsed.results.len(), 20);
        assert!(
            parsed
                .results
                .iter()
                .all(|item| item.media_type.as_deref() == Some("tv"))
        );
        assert!(parsed.results.iter().all(|item| item.overview.is_none()));
        assert!(
            parsed
                .results
                .iter()
                .all(|item| item.backdrop_path.is_none())
        );
    }

    #[test]
    fn rejects_invalid_json_with_502() {
        let err = trim_tv_details("{not-json").unwrap_err();
        assert_eq!(err.status, 502);
        assert_eq!(err.code, "upstream_invalid_json");
    }
}
