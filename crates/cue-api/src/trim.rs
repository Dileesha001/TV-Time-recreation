//! Trims raw TMDB v3 JSON payloads down to the `cue-tmdb` contract types.

use cue_tmdb::{
    TmdbCompany, TmdbCredits, TmdbFindResponse, TmdbMediaSummary, TmdbMovieDetails,
    TmdbSearchMultiResponse, TmdbSeasonDetails, TmdbTrendingResponse, TmdbTvDetails,
    TmdbWatchProvider, TmdbWatchProvidersResponse,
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

fn trim_companies(companies: &mut Vec<TmdbCompany>) {
    companies.retain(|c| c.name.as_deref().is_some_and(|n| !n.trim().is_empty()));
    companies.truncate(6);
}

fn trim_credits(credits: &mut Option<TmdbCredits>) {
    if let Some(c) = credits.as_mut() {
        c.cast.sort_by_key(|m| m.order.unwrap_or(i32::MAX));
        c.cast
            .retain(|m| m.name.as_deref().is_some_and(|n| !n.trim().is_empty()));
        c.cast.truncate(10);

        c.crew.retain(|m| {
            m.job.as_deref().map(str::trim) == Some("Director")
                && m.name.as_deref().is_some_and(|n| !n.trim().is_empty())
        });
        c.crew.truncate(5);
    }
}

fn trim_provider_vec(items: &mut Vec<TmdbWatchProvider>, cap: usize) {
    items.sort_by_key(|p| p.display_priority.unwrap_or(i32::MAX));
    items.retain(|p| {
        p.provider_name
            .as_deref()
            .is_some_and(|n| !n.trim().is_empty())
    });
    items.truncate(cap);
}

fn trim_watch_providers(wp: &mut Option<TmdbWatchProvidersResponse>) {
    if let Some(resp) = wp.as_mut() {
        resp.results.retain(|region, entry| {
            if region.trim().is_empty() {
                return false;
            }
            trim_provider_vec(&mut entry.flatrate, 6);
            trim_provider_vec(&mut entry.rent, 4);
            trim_provider_vec(&mut entry.buy, 4);
            !(entry.flatrate.is_empty() && entry.rent.is_empty() && entry.buy.is_empty())
        });
    }
}

fn is_valid_imdb_id(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.starts_with("tt")
        && trimmed.len() >= 4
        && trimmed[2..].bytes().all(|b| b.is_ascii_digit())
}

/// Extracts a validated IMDb ID (`tt...`) from a trimmed TV or movie payload.
pub fn extract_imdb_id(trimmed_json: &str, kind: TitleKindParam) -> Option<String> {
    let candidate = match kind {
        TitleKindParam::Tv => {
            let parsed: TmdbTvDetails = serde_json::from_str(trimmed_json).ok()?;
            parsed.external_ids.and_then(|e| e.imdb_id)
        }
        TitleKindParam::Movie => {
            let parsed: TmdbMovieDetails = serde_json::from_str(trimmed_json).ok()?;
            parsed
                .imdb_id
                .or_else(|| parsed.external_ids.and_then(|e| e.imdb_id))
        }
    }?;
    let trimmed = candidate.trim();
    is_valid_imdb_id(trimmed).then(|| trimmed.to_string())
}

/// Attaches an optional OMDb IMDb rating and vote count to a trimmed title payload.
pub fn attach_omdb_rating(
    trimmed_json: &str,
    kind: TitleKindParam,
    imdb_rating: f64,
    imdb_votes: Option<u32>,
) -> Option<String> {
    if !imdb_rating.is_finite() || imdb_rating <= 0.0 || imdb_rating > 10.0 {
        return None;
    }
    match kind {
        TitleKindParam::Tv => {
            let mut parsed: TmdbTvDetails = serde_json::from_str(trimmed_json).ok()?;
            parsed.imdb_rating = Some(imdb_rating);
            parsed.imdb_votes = imdb_votes.filter(|&v| v > 0);
            serde_json::to_string(&parsed).ok()
        }
        TitleKindParam::Movie => {
            let mut parsed: TmdbMovieDetails = serde_json::from_str(trimmed_json).ok()?;
            parsed.imdb_rating = Some(imdb_rating);
            parsed.imdb_votes = imdb_votes.filter(|&v| v > 0);
            serde_json::to_string(&parsed).ok()
        }
    }
}

/// Trims a TMDB `/3/tv/{id}` response via `cue_tmdb::TmdbTvDetails`.
pub fn trim_tv_details(raw_json: &str) -> Result<String, ApiError> {
    let mut parsed: TmdbTvDetails =
        serde_json::from_str(raw_json).map_err(|_| ApiError::upstream_invalid_json())?;
    parsed
        .created_by
        .retain(|c| c.name.as_deref().is_some_and(|n| !n.trim().is_empty()));
    parsed.created_by.truncate(5);
    trim_companies(&mut parsed.networks);
    trim_companies(&mut parsed.production_companies);
    trim_credits(&mut parsed.credits);
    trim_watch_providers(&mut parsed.watch_providers);
    serde_json::to_string(&parsed).map_err(|_| ApiError::internal())
}

/// Trims a TMDB `/3/movie/{id}` response via `cue_tmdb::TmdbMovieDetails`.
pub fn trim_movie_details(raw_json: &str) -> Result<String, ApiError> {
    let mut parsed: TmdbMovieDetails =
        serde_json::from_str(raw_json).map_err(|_| ApiError::upstream_invalid_json())?;
    trim_companies(&mut parsed.production_companies);
    trim_credits(&mut parsed.credits);
    trim_watch_providers(&mut parsed.watch_providers);
    serde_json::to_string(&parsed).map_err(|_| ApiError::internal())
}

/// Trims a TMDB `/3/{kind}/{id}/watch/providers` response via `cue_tmdb::TmdbWatchProvidersResponse`.
pub fn trim_watch_providers_response(raw_json: &str) -> Result<String, ApiError> {
    let parsed: TmdbWatchProvidersResponse =
        serde_json::from_str(raw_json).map_err(|_| ApiError::upstream_invalid_json())?;
    let mut wrapped = Some(parsed);
    trim_watch_providers(&mut wrapped);
    let cleaned = wrapped.unwrap_or_default();
    serde_json::to_string(&cleaned).map_err(|_| ApiError::internal())
}

/// Trims a TMDB `/3/find/{external_id}` response into a compact `cue_tmdb::TmdbFindResponse`.
pub fn trim_find_response(raw_json: &str) -> Result<String, ApiError> {
    let mut parsed: TmdbFindResponse =
        serde_json::from_str(raw_json).map_err(|_| ApiError::upstream_invalid_json())?;
    for item in &mut parsed.movie_results {
        if item.media_type.is_none() {
            item.media_type = Some("movie".to_string());
        }
    }
    for item in &mut parsed.tv_results {
        if item.media_type.is_none() {
            item.media_type = Some("tv".to_string());
        }
    }
    parsed.movie_results = trim_media_summaries(parsed.movie_results);
    parsed.tv_results = trim_media_summaries(parsed.tv_results);
    serde_json::to_string(&parsed).map_err(|_| ApiError::internal())
}

/// Trims a TMDB `/3/tv/{id}/season/{n}` response via `cue_tmdb::TmdbSeasonDetails`.
pub fn trim_season_details(raw_json: &str) -> Result<String, ApiError> {
    let mut parsed: TmdbSeasonDetails =
        serde_json::from_str(raw_json).map_err(|_| ApiError::upstream_invalid_json())?;
    for ep in &mut parsed.episodes {
        ep.crew.retain(|member| {
            matches!(
                member.job.as_deref().map(str::trim),
                Some("Director" | "Writer" | "Screenplay" | "Story" | "Teleplay")
            ) && member.name.as_deref().is_some_and(|n| !n.trim().is_empty())
        });
        ep.crew.truncate(8);

        ep.guest_stars.sort_by_key(|g| g.order.unwrap_or(i32::MAX));
        ep.guest_stars
            .retain(|g| g.name.as_deref().is_some_and(|n| !n.trim().is_empty()));
        ep.guest_stars.truncate(10);
    }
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
        ApiRoute::Providers { .. } => trim_watch_providers_response(raw_json),
        ApiRoute::Season { .. } => trim_season_details(raw_json),
        ApiRoute::Find { .. } => trim_find_response(raw_json),
        ApiRoute::Trending => trim_trending_response(raw_json),
        ApiRoute::Health | ApiRoute::ResolveBatch { .. } => Err(ApiError::internal()),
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

    #[test]
    fn trims_season_crew_to_creative_roles_and_caps_guest_stars() {
        let mut guest_stars = Vec::new();
        for i in (0..15).rev() {
            guest_stars.push(serde_json::json!({
                "name": format!("Guest {i}"),
                "character": format!("Role {i}"),
                "order": i
            }));
        }
        let raw = serde_json::json!({
            "id": 100,
            "season_number": 1,
            "episodes": [{
                "episode_number": 1,
                "name": "Pilot",
                "overview": "Plot summary.",
                "still_path": "/still.jpg",
                "episode_type": "standard",
                "vote_average": 8.2,
                "vote_count": 50,
                "crew": [
                    { "name": "Director One", "job": "Director" },
                    { "name": "Writer One", "job": "Writer" },
                    { "name": "Gaffer One", "job": "Gaffer" }
                ],
                "guest_stars": guest_stars
            }]
        })
        .to_string();

        let trimmed = trim_season_details(&raw).expect("trim season");
        let parsed: TmdbSeasonDetails = serde_json::from_str(&trimmed).expect("reparse season");
        let ep = &parsed.episodes[0];
        assert_eq!(ep.overview.as_deref(), Some("Plot summary."));
        assert_eq!(ep.still_path.as_deref(), Some("/still.jpg"));
        assert_eq!(ep.crew.len(), 2);
        assert!(ep.crew.iter().all(|m| m.job.as_deref() != Some("Gaffer")));
        assert_eq!(ep.guest_stars.len(), 10);
        assert_eq!(ep.guest_stars[0].name.as_deref(), Some("Guest 0"));
    }

    #[test]
    fn trims_title_details_and_attaches_omdb_rating() {
        let mut cast = Vec::new();
        for i in (0..14).rev() {
            cast.push(serde_json::json!({ "name": format!("Actor {i}"), "order": i }));
        }
        let raw = serde_json::json!({
            "id": 95396,
            "name": "Severance",
            "overview": "Office workers have surgically separated memories.",
            "external_ids": { "imdb_id": "tt11280740" },
            "credits": {
                "cast": cast,
                "crew": [
                    { "name": "Ben Stiller", "job": "Director" },
                    { "name": "Crew Grip", "job": "Grip" }
                ]
            },
            "watch/providers": {
                "results": {
                    "US": {
                        "flatrate": [{ "provider_name": "Apple TV+", "display_priority": 1 }]
                    },
                    "XX": {
                        "flatrate": []
                    }
                }
            }
        })
        .to_string();

        let trimmed = trim_tv_details(&raw).expect("trim tv");
        assert_eq!(
            extract_imdb_id(&trimmed, TitleKindParam::Tv).as_deref(),
            Some("tt11280740")
        );
        let parsed: TmdbTvDetails = serde_json::from_str(&trimmed).expect("parse trimmed tv");
        let credits = parsed.credits.as_ref().unwrap();
        assert_eq!(credits.cast.len(), 10);
        assert_eq!(credits.cast[0].name.as_deref(), Some("Actor 0"));
        assert_eq!(credits.crew.len(), 1);
        assert_eq!(credits.crew[0].name.as_deref(), Some("Ben Stiller"));
        let wp = parsed.watch_providers.as_ref().unwrap();
        assert!(wp.results.contains_key("US"));
        assert!(!wp.results.contains_key("XX"));

        let enriched = attach_omdb_rating(&trimmed, TitleKindParam::Tv, 8.7, Some(320_000))
            .expect("attach omdb");
        let parsed_enriched: TmdbTvDetails =
            serde_json::from_str(&enriched).expect("parse enriched tv");
        assert_eq!(parsed_enriched.imdb_rating, Some(8.7));
        assert_eq!(parsed_enriched.imdb_votes, Some(320_000));
    }
}
