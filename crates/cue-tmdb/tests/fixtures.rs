//! Offline integration tests backed by small, hand-written TMDB JSON fixtures.

use chrono::NaiveDate;
use cue_core::{TitleId, TitleKind, TitleStatus};
use cue_tmdb::{
    TmdbConfiguration, TmdbFindResponse, TmdbMovieDetails, TmdbSearchMultiResponse,
    TmdbSeasonDetails, TmdbTrendingResponse, TmdbTvDetails, TmdbWatchProvidersResponse,
    map_find_match, map_movie_details, map_movie_summary, map_season_episodes, map_tv_details,
    map_tv_summary, map_watch_providers_response,
};

const SEARCH_MULTI_JSON: &str = include_str!("fixtures/search_multi.json");
const TV_DETAILS_JSON: &str = include_str!("fixtures/tv_details.json");
const MOVIE_DETAILS_JSON: &str = include_str!("fixtures/movie_details.json");
const SEASON_DETAILS_JSON: &str = include_str!("fixtures/season_details.json");
const SEASON_SPECIALS_JSON: &str = include_str!("fixtures/season_specials.json");
const TRENDING_JSON: &str = include_str!("fixtures/trending.json");
const WATCH_PROVIDERS_JSON: &str = include_str!("fixtures/watch_providers.json");
const FIND_EXTERNAL_JSON: &str = include_str!("fixtures/find_external.json");
const CONFIGURATION_JSON: &str = include_str!("fixtures/configuration.json");

#[test]
fn search_multi_fixture_deserializes_and_maps() {
    let response: TmdbSearchMultiResponse =
        serde_json::from_str(SEARCH_MULTI_JSON).expect("parse search_multi fixture");
    assert_eq!(response.page, Some(1));
    assert_eq!(response.total_pages, Some(1));
    assert_eq!(response.total_results, Some(3));
    assert_eq!(response.results.len(), 3);

    let tv_item = &response.results[0];
    assert_eq!(tv_item.genre_ids, vec![18, 9648]);
    let tv_title = map_tv_summary(tv_item).expect("map TV summary");
    assert_eq!(tv_title.id(), TitleId::tv(1001));
    assert_eq!(tv_title.name, "Harbor Light");
    assert_eq!(tv_title.poster_path.as_deref(), Some("/harbor-light.jpg"));
    assert_eq!(
        tv_title.first_air_date,
        NaiveDate::from_ymd_opt(2024, 3, 15)
    );

    let movie_item = &response.results[1];
    assert!(movie_item.genre_ids.is_empty());
    let movie_title = map_movie_summary(movie_item).expect("map movie summary");
    assert_eq!(movie_title.id(), TitleId::movie(2001));
    assert_eq!(movie_title.name, "Midnight Signal");
    assert_eq!(movie_title.poster_path, None);
    assert_eq!(movie_title.first_air_date, None);

    let person_item = &response.results[2];
    assert!(map_tv_summary(person_item).is_err());
    assert!(map_movie_summary(person_item).is_err());
}

#[test]
fn tv_details_fixture_deserializes_and_maps() {
    let details: TmdbTvDetails =
        serde_json::from_str(TV_DETAILS_JSON).expect("parse tv_details fixture");
    assert!(details.episode_run_time.is_empty());
    assert_eq!(details.seasons.len(), 2);
    assert_eq!(details.seasons[0].season_number, Some(0));
    assert_eq!(details.seasons[1].season_number, Some(1));
    assert_eq!(
        details
            .last_episode_to_air
            .as_ref()
            .and_then(|episode| episode.episode_number),
        Some(1)
    );
    assert_eq!(
        details
            .next_episode_to_air
            .as_ref()
            .and_then(|episode| episode.air_date.as_deref()),
        Some("2027-01-10")
    );

    let title = map_tv_details(&details).expect("map TV details");
    assert_eq!(title.id(), TitleId::tv(1001));
    assert_eq!(title.name, "Harbor Light");
    assert_eq!(title.status, TitleStatus::ReturningSeries);
    assert_eq!(title.first_air_date, NaiveDate::from_ymd_opt(2024, 3, 15));
    assert_eq!(title.poster_path.as_deref(), Some("/harbor-light.jpg"));
    assert_eq!(
        title.details.overview.as_deref(),
        Some("A small coastal watchtower crew tracks mysterious offshore signals.")
    );
    assert_eq!(title.details.tmdb_rating_tenths, Some(84));
    assert_eq!(title.details.tmdb_vote_count, Some(320));
    assert_eq!(title.details.imdb_id.as_deref(), Some("tt1234567"));
    assert_eq!(title.details.creators, vec!["Nadia Solis".to_string()]);
    assert_eq!(title.details.directors, vec!["Maya Lin".to_string()]);
    assert_eq!(title.details.networks[0].name, "Harbor Broadcast");
    assert_eq!(title.details.cast.len(), 2);
    assert_eq!(title.details.cast[0].name, "Clara Reyes");
    assert_eq!(
        title.details.watch_providers["US"].stream[0].name,
        "Harbor+"
    );
}

#[test]
fn movie_details_fixture_deserializes_and_maps() {
    let details: TmdbMovieDetails =
        serde_json::from_str(MOVIE_DETAILS_JSON).expect("parse movie_details fixture");
    assert_eq!(details.runtime, Some(104));
    assert_eq!(details.genres.len(), 1);
    assert_eq!(details.genres[0].name.as_deref(), Some("Science Fiction"));

    let title = map_movie_details(&details).expect("map movie details");
    assert_eq!(title.id(), TitleId::movie(2001));
    assert_eq!(title.name, "Midnight Signal");
    assert_eq!(title.status, TitleStatus::Released);
    assert_eq!(title.first_air_date, NaiveDate::from_ymd_opt(2023, 10, 20));
    assert_eq!(title.poster_path.as_deref(), Some("/midnight-signal.jpg"));
    assert_eq!(title.details.tmdb_rating_tenths, Some(78));
    assert_eq!(title.details.imdb_id.as_deref(), Some("tt7654321"));
    assert_eq!(title.details.directors, vec!["Kenji Sato".to_string()]);
    assert_eq!(title.details.networks[0].name, "Northstar Pictures");
    assert_eq!(title.details.cast[0].name, "Aria Patel");
    assert_eq!(
        title.details.watch_providers["US"].rent[0].name,
        "Amazon Video"
    );
    assert_eq!(title.details.genres, vec!["Science Fiction".to_string()]);
    assert_eq!(title.details.runtime_minutes, Some(104));
}

#[test]
fn watch_providers_fixture_deserializes_and_maps_non_empty_regions() {
    let raw: TmdbWatchProvidersResponse =
        serde_json::from_str(WATCH_PROVIDERS_JSON).expect("parse watch_providers fixture");
    let mapped = map_watch_providers_response(&raw);
    assert!(mapped.contains_key("US"));
    assert!(!mapped.contains_key("GB"));
    assert_eq!(mapped["US"].stream[0].name, "Harbor+");
    assert_eq!(mapped["US"].rent[0].name, "Apple TV");
}

#[test]
fn find_external_fixture_deserializes_and_maps() {
    let raw: TmdbFindResponse =
        serde_json::from_str(FIND_EXTERNAL_JSON).expect("parse find_external fixture");
    let mapped = map_find_match(&raw, Some(TitleKind::Tv));
    assert_eq!(mapped.len(), 1);
    assert_eq!(mapped[0].id(), TitleId::tv(1001));
    assert_eq!(mapped[0].name, "Harbor Light");
}

#[test]
fn season_details_fixture_deserializes_and_maps() {
    let season: TmdbSeasonDetails =
        serde_json::from_str(SEASON_DETAILS_JSON).expect("parse season_details fixture");
    let episodes = map_season_episodes(&season, 1001).expect("map season episodes");
    assert_eq!(episodes.len(), 3);

    assert_eq!(episodes[0].title_id, TitleId::tv(1001));
    assert_eq!(episodes[0].season, 1);
    assert_eq!(episodes[0].number, 1);
    assert_eq!(episodes[0].name, "Low Tide");
    assert_eq!(episodes[0].air_date, NaiveDate::from_ymd_opt(2024, 3, 15));
    assert_eq!(episodes[0].runtime, Some(52));
    assert_eq!(
        episodes[0].overview.as_deref(),
        Some("A quiet coastal station picks up an unexplained transmission before dawn.")
    );
    assert_eq!(episodes[0].still_path.as_deref(), Some("/s1e1.jpg"));
    assert_eq!(episodes[0].episode_type.as_deref(), Some("standard"));
    assert_eq!(episodes[0].tmdb_rating_tenths, Some(85));
    assert_eq!(episodes[0].tmdb_vote_count, Some(142));
    assert_eq!(episodes[0].crew.len(), 2);
    assert_eq!(episodes[0].crew[0].name, "Maya Lin");
    assert_eq!(episodes[0].crew[1].name, "Samira Patel");
    assert_eq!(episodes[0].guest_stars.len(), 2);
    assert_eq!(episodes[0].guest_stars[0].name, "Jonas Reed");
    assert_eq!(episodes[0].guest_stars[1].name, "Elena Vance");

    assert_eq!(episodes[1].season, 1);
    assert_eq!(episodes[1].number, 2);
    assert_eq!(episodes[1].name, "Signal Lost");
    assert_eq!(episodes[1].air_date, None);
    assert_eq!(episodes[1].runtime, None);

    assert_eq!(episodes[2].season, 1);
    assert_eq!(episodes[2].number, 3);
    assert_eq!(episodes[2].name, "Untitled episode");
    assert_eq!(episodes[2].air_date, None);
    assert_eq!(episodes[2].runtime, None);
}

#[test]
fn season_specials_fixture_preserves_season_zero() {
    let specials: TmdbSeasonDetails =
        serde_json::from_str(SEASON_SPECIALS_JSON).expect("parse season_specials fixture");
    let episodes = map_season_episodes(&specials, 1001).expect("map specials");
    assert_eq!(episodes.len(), 1);
    assert_eq!(episodes[0].season, 0);
    assert!(episodes[0].is_special());
    assert_eq!(episodes[0].number, 1);
    assert_eq!(episodes[0].name, "Behind the Lighthouse");
    assert_eq!(episodes[0].air_date, None);
    assert_eq!(episodes[0].runtime, Some(18));
}

#[test]
fn trending_fixture_deserializes_and_maps() {
    let trending: TmdbTrendingResponse =
        serde_json::from_str(TRENDING_JSON).expect("parse trending fixture");
    assert_eq!(trending.page, Some(1));
    assert_eq!(trending.results.len(), 2);

    let tv_title = map_tv_summary(&trending.results[0]).expect("map trending TV");
    assert_eq!(tv_title.id(), TitleId::tv(1002));
    assert_eq!(tv_title.name, "Northbound");
    assert_eq!(tv_title.poster_path, None);
    assert_eq!(tv_title.first_air_date, NaiveDate::from_ymd_opt(2025, 5, 1));

    let movie_title = map_movie_summary(&trending.results[1]).expect("map trending movie");
    assert_eq!(movie_title.id(), TitleId::movie(2002));
    assert_eq!(movie_title.name, "Glass Harbor");
    assert_eq!(movie_title.first_air_date, None);
    assert_eq!(
        movie_title.poster_path.as_deref(),
        Some("/glass-harbor.jpg")
    );
}

#[test]
fn configuration_fixture_builds_image_urls() {
    let config: TmdbConfiguration =
        serde_json::from_str(CONFIGURATION_JSON).expect("parse configuration fixture");
    let tv_details: TmdbTvDetails =
        serde_json::from_str(TV_DETAILS_JSON).expect("parse tv_details fixture");

    let images = config.images.expect("images config present");
    let poster_path = tv_details
        .poster_path
        .as_deref()
        .expect("poster_path present");
    assert_eq!(
        images.image_url("w185", poster_path),
        Some("https://image.tmdb.org/t/p/w185/harbor-light.jpg".to_string())
    );
    assert_eq!(images.image_url("w185", ""), None);
}
