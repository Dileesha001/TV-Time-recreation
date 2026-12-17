//! Contract tests ensuring `cue-api` responses match `cue-tmdb` types and uniform error shapes.

use cue_api::error::{ApiError, OwnedErrorBody};
use cue_api::trim::{
    trim_find_response, trim_movie_details, trim_search_response, trim_season_details,
    trim_trending_response, trim_tv_details, trim_watch_providers_response,
};
use cue_core::{TitleId, TitleKind, TitleStatus};
use cue_tmdb::{
    TmdbFindResponse, TmdbMovieDetails, TmdbSearchMultiResponse, TmdbSeasonDetails,
    TmdbTrendingResponse, TmdbTvDetails, TmdbWatchProvidersResponse, map_find_match,
    map_movie_details, map_movie_summary, map_season_episodes, map_tv_details, map_tv_summary,
    map_watch_providers_response,
};

const SEARCH_MULTI_FIXTURE: &str = include_str!("../../cue-tmdb/tests/fixtures/search_multi.json");
const TV_DETAILS_FIXTURE: &str = include_str!("../../cue-tmdb/tests/fixtures/tv_details.json");
const MOVIE_DETAILS_FIXTURE: &str =
    include_str!("../../cue-tmdb/tests/fixtures/movie_details.json");
const SEASON_DETAILS_FIXTURE: &str =
    include_str!("../../cue-tmdb/tests/fixtures/season_details.json");
const TRENDING_FIXTURE: &str = include_str!("../../cue-tmdb/tests/fixtures/trending.json");
const WATCH_PROVIDERS_FIXTURE: &str =
    include_str!("../../cue-tmdb/tests/fixtures/watch_providers.json");
const FIND_EXTERNAL_FIXTURE: &str =
    include_str!("../../cue-tmdb/tests/fixtures/find_external.json");

#[test]
fn trimmed_search_response_matches_cue_tmdb_and_maps_to_core() {
    let trimmed = trim_search_response(SEARCH_MULTI_FIXTURE).expect("trim search fixture");
    let parsed: TmdbSearchMultiResponse = serde_json::from_str(&trimmed)
        .expect("deserialize trimmed search as TmdbSearchMultiResponse");

    // Person item is filtered out by the API trimmer.
    assert_eq!(parsed.results.len(), 2);
    assert!(parsed.results.iter().all(|item| item.overview.is_none()));

    let tv = map_tv_summary(&parsed.results[0]).expect("map TV summary");
    assert_eq!(tv.id(), TitleId::tv(1001));
    assert_eq!(tv.name, "Harbor Light");

    let movie = map_movie_summary(&parsed.results[1]).expect("map movie summary");
    assert_eq!(movie.id(), TitleId::movie(2001));
    assert_eq!(movie.name, "Midnight Signal");
}

#[test]
fn trimmed_tv_and_movie_details_match_cue_tmdb_and_map_to_core() {
    let trimmed_tv = trim_tv_details(TV_DETAILS_FIXTURE).expect("trim TV details");
    let tv_details: TmdbTvDetails =
        serde_json::from_str(&trimmed_tv).expect("deserialize trimmed TmdbTvDetails");
    let tv_title = map_tv_details(&tv_details).expect("map TV details");
    assert_eq!(tv_title.id(), TitleId::tv(1001));
    assert_eq!(tv_title.status, TitleStatus::ReturningSeries);
    assert!(tv_title.details.overview.is_some());
    assert_eq!(tv_title.details.imdb_id.as_deref(), Some("tt1234567"));
    assert_eq!(tv_title.details.directors, vec!["Maya Lin".to_string()]);
    assert_eq!(tv_title.details.creators, vec!["Nadia Solis".to_string()]);
    assert_eq!(tv_title.details.networks[0].name, "Harbor Broadcast");
    assert_eq!(tv_title.details.cast.len(), 2);
    assert!(!tv_title.details.watch_providers.is_empty());

    let trimmed_movie = trim_movie_details(MOVIE_DETAILS_FIXTURE).expect("trim movie details");
    let movie_details: TmdbMovieDetails =
        serde_json::from_str(&trimmed_movie).expect("deserialize trimmed TmdbMovieDetails");
    let movie_title = map_movie_details(&movie_details).expect("map movie details");
    assert_eq!(movie_title.id(), TitleId::movie(2001));
    assert_eq!(movie_title.status, TitleStatus::Released);
    assert!(movie_title.details.overview.is_some());
    assert_eq!(
        movie_title.details.directors,
        vec!["Kenji Sato".to_string()]
    );
    assert_eq!(movie_title.details.networks[0].name, "Northstar Pictures");
    assert_eq!(movie_title.details.cast.len(), 1);
}

#[test]
fn trimmed_season_and_trending_match_cue_tmdb_and_map_to_core() {
    let trimmed_season = trim_season_details(SEASON_DETAILS_FIXTURE).expect("trim season details");
    let season: TmdbSeasonDetails =
        serde_json::from_str(&trimmed_season).expect("deserialize trimmed TmdbSeasonDetails");
    assert_eq!(season.episodes[0].crew.len(), 2);
    assert!(
        season.episodes[0]
            .crew
            .iter()
            .all(|m| m.job.as_deref() != Some("Gaffer"))
    );
    assert_eq!(season.episodes[0].guest_stars.len(), 2);
    let episodes = map_season_episodes(&season, 1001).expect("map season episodes");
    assert_eq!(episodes.len(), 3);
    assert_eq!(episodes[0].name, "Low Tide");
    assert_eq!(episodes[0].tmdb_rating_tenths, Some(85));
    assert_eq!(episodes[2].name, "Untitled episode");

    let trimmed_trending = trim_trending_response(TRENDING_FIXTURE).expect("trim trending");
    let trending: TmdbTrendingResponse =
        serde_json::from_str(&trimmed_trending).expect("deserialize trimmed TmdbTrendingResponse");
    assert_eq!(trending.results.len(), 2);
    assert_eq!(
        map_tv_summary(&trending.results[0])
            .expect("map trending TV")
            .name,
        "Northbound"
    );

    let trimmed_wp =
        trim_watch_providers_response(WATCH_PROVIDERS_FIXTURE).expect("trim watch providers");
    let parsed_wp: TmdbWatchProvidersResponse =
        serde_json::from_str(&trimmed_wp).expect("deserialize trimmed watch providers");
    let mapped_wp = map_watch_providers_response(&parsed_wp);
    assert!(mapped_wp.contains_key("US"));
    assert!(!mapped_wp.contains_key("GB"));

    let trimmed_find = trim_find_response(FIND_EXTERNAL_FIXTURE).expect("trim find external");
    let parsed_find: TmdbFindResponse =
        serde_json::from_str(&trimmed_find).expect("deserialize TmdbFindResponse");
    assert_eq!(parsed_find.tv_results.len(), 1);
    assert!(parsed_find.tv_results[0].overview.is_none());
    let find_titles = map_find_match(&parsed_find, Some(TitleKind::Tv));
    assert_eq!(find_titles[0].id(), TitleId::tv(1001));
}

#[test]
fn all_api_errors_serialize_to_uniform_code_and_message_shape() {
    let errors = [
        ApiError::request_too_large(),
        ApiError::invalid_query(),
        ApiError::missing_query(),
        ApiError::query_too_long(),
        ApiError::invalid_kind(),
        ApiError::invalid_id(),
        ApiError::invalid_season(),
        ApiError::invalid_external_source(),
        ApiError::invalid_external_id(),
        ApiError::invalid_batch_ids(),
        ApiError::origin_not_allowed(),
        ApiError::unauthorized(),
        ApiError::forbidden(),
        ApiError::payload_too_large(),
        ApiError::quota_exceeded(),
        ApiError::invalid_sync_payload(),
        ApiError::pairing_expired(),
        ApiError::sync_not_configured(),
        ApiError::not_found(),
        ApiError::method_not_allowed(),
        ApiError::rate_limited(10),
        ApiError::missing_secret(),
        ApiError::internal(),
        ApiError::upstream_unavailable(),
        ApiError::upstream_invalid_json(),
        ApiError::cache_only(),
        ApiError::budget_exhausted(),
    ];

    for err in errors {
        let json = serde_json::to_string(&err.body()).expect("serialize error body");
        let parsed: OwnedErrorBody =
            serde_json::from_str(&json).expect("deserialize OwnedErrorBody");
        assert!(!parsed.code.is_empty());
        assert!(!parsed.message.is_empty());

        let value: serde_json::Value = serde_json::from_str(&json).expect("JSON value");
        let keys: Vec<&String> = value.as_object().expect("object").keys().collect();
        assert_eq!(keys.len(), 2);
    }
}
