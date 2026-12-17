//! Tolerant serde models for TMDB v3 endpoints.
//!
//! Nearly all fields are optional or default to empty collections (including when TMDB returns
//! explicit `null` for an array) so partial, trimmed, or community-edited responses never fail
//! deserialization.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

fn null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// Paginated wrapper used by TMDB `search/multi` and `trending` endpoints.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TmdbPagedResponse<T> {
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub total_pages: Option<u32>,
    #[serde(default)]
    pub total_results: Option<u64>,
    #[serde(
        default,
        deserialize_with = "null_default",
        bound(deserialize = "T: Deserialize<'de>")
    )]
    pub results: Vec<T>,
}

/// Response from `GET /3/search/multi`.
pub type TmdbSearchMultiResponse = TmdbPagedResponse<TmdbMediaSummary>;

/// Response from `GET /3/trending/all/{time_window}`.
pub type TmdbTrendingResponse = TmdbPagedResponse<TmdbMediaSummary>;

/// Summary item returned inside `search/multi` and `trending` lists.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TmdbMediaSummary {
    pub id: u64,
    #[serde(default)]
    pub media_type: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub original_name: Option<String>,
    #[serde(default)]
    pub original_title: Option<String>,
    #[serde(default)]
    pub overview: Option<String>,
    #[serde(default)]
    pub poster_path: Option<String>,
    #[serde(default)]
    pub backdrop_path: Option<String>,
    #[serde(default)]
    pub first_air_date: Option<String>,
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default, deserialize_with = "null_default")]
    pub genre_ids: Vec<u64>,
    #[serde(default)]
    pub vote_average: Option<f64>,
    #[serde(default)]
    pub popularity: Option<f64>,
}

/// Genre entry attached to TV and movie detail payloads.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TmdbGenre {
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(default)]
    pub name: Option<String>,
}

/// Season summary nested inside `GET /3/tv/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TmdbSeasonSummary {
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(default)]
    pub season_number: Option<i32>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub overview: Option<String>,
    #[serde(default)]
    pub air_date: Option<String>,
    #[serde(default)]
    pub episode_count: Option<u32>,
    #[serde(default)]
    pub poster_path: Option<String>,
}

/// Crew entry attached to a TMDB episode (`GET /3/tv/{id}/season/{n}`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TmdbCrewMember {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub job: Option<String>,
    #[serde(default)]
    pub department: Option<String>,
}

/// Guest star entry attached to a TMDB episode (`GET /3/tv/{id}/season/{n}`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TmdbGuestStar {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub profile_path: Option<String>,
    #[serde(default)]
    pub order: Option<i32>,
}

/// Episode entry returned in `GET /3/tv/{id}/season/{n}` and `next_episode_to_air`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TmdbEpisode {
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(default)]
    pub season_number: Option<i32>,
    #[serde(default)]
    pub episode_number: Option<i32>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub overview: Option<String>,
    #[serde(default)]
    pub air_date: Option<String>,
    #[serde(default)]
    pub runtime: Option<i32>,
    #[serde(default)]
    pub still_path: Option<String>,
    #[serde(default)]
    pub episode_type: Option<String>,
    #[serde(default)]
    pub vote_average: Option<f64>,
    #[serde(default)]
    pub vote_count: Option<u32>,
    #[serde(default, deserialize_with = "null_default")]
    pub crew: Vec<TmdbCrewMember>,
    #[serde(default, deserialize_with = "null_default")]
    pub guest_stars: Vec<TmdbGuestStar>,
}

/// External IDs attached via `append_to_response=external_ids`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TmdbExternalIds {
    #[serde(default)]
    pub imdb_id: Option<String>,
}

/// Series creator entry on `GET /3/tv/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TmdbCreator {
    #[serde(default)]
    pub name: Option<String>,
}

/// Broadcasting network or production company entry on TMDB TV/movie details.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TmdbCompany {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub logo_path: Option<String>,
}

/// Cast member entry attached via `append_to_response=credits`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TmdbCastMember {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub profile_path: Option<String>,
    #[serde(default)]
    pub order: Option<i32>,
}

/// Credits payload attached via `append_to_response=credits`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TmdbCredits {
    #[serde(default, deserialize_with = "null_default")]
    pub cast: Vec<TmdbCastMember>,
    #[serde(default, deserialize_with = "null_default")]
    pub crew: Vec<TmdbCrewMember>,
}

/// Single streaming / rent / buy provider entry from TMDB `watch/providers`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TmdbWatchProvider {
    #[serde(default)]
    pub provider_name: Option<String>,
    #[serde(default)]
    pub logo_path: Option<String>,
    #[serde(default)]
    pub display_priority: Option<i32>,
}

/// Per-region watch provider availability from TMDB `watch/providers`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TmdbRegionWatchProviders {
    #[serde(default)]
    pub link: Option<String>,
    #[serde(default, deserialize_with = "null_default")]
    pub flatrate: Vec<TmdbWatchProvider>,
    #[serde(default, deserialize_with = "null_default")]
    pub rent: Vec<TmdbWatchProvider>,
    #[serde(default, deserialize_with = "null_default")]
    pub buy: Vec<TmdbWatchProvider>,
}

/// Watch providers wrapper attached via `append_to_response=watch/providers`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TmdbWatchProvidersResponse {
    #[serde(default, deserialize_with = "null_default")]
    pub results: BTreeMap<String, TmdbRegionWatchProviders>,
}

/// Response from `GET /3/tv/{id}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TmdbTvDetails {
    pub id: u64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub original_name: Option<String>,
    #[serde(default)]
    pub overview: Option<String>,
    #[serde(default)]
    pub tagline: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub first_air_date: Option<String>,
    #[serde(default)]
    pub last_air_date: Option<String>,
    #[serde(default)]
    pub poster_path: Option<String>,
    #[serde(default)]
    pub backdrop_path: Option<String>,
    #[serde(default)]
    pub in_production: Option<bool>,
    #[serde(default)]
    pub number_of_seasons: Option<u32>,
    #[serde(default)]
    pub number_of_episodes: Option<u32>,
    #[serde(default)]
    pub vote_average: Option<f64>,
    #[serde(default)]
    pub vote_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imdb_rating: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imdb_votes: Option<u32>,
    #[serde(default, deserialize_with = "null_default")]
    pub episode_run_time: Vec<i32>,
    #[serde(default, deserialize_with = "null_default")]
    pub genres: Vec<TmdbGenre>,
    #[serde(default, deserialize_with = "null_default")]
    pub created_by: Vec<TmdbCreator>,
    #[serde(default, deserialize_with = "null_default")]
    pub networks: Vec<TmdbCompany>,
    #[serde(default, deserialize_with = "null_default")]
    pub production_companies: Vec<TmdbCompany>,
    #[serde(default, deserialize_with = "null_default")]
    pub seasons: Vec<TmdbSeasonSummary>,
    #[serde(default)]
    pub next_episode_to_air: Option<TmdbEpisode>,
    #[serde(default)]
    pub last_episode_to_air: Option<TmdbEpisode>,
    #[serde(default)]
    pub external_ids: Option<TmdbExternalIds>,
    #[serde(default)]
    pub credits: Option<TmdbCredits>,
    #[serde(default, rename = "watch/providers")]
    pub watch_providers: Option<TmdbWatchProvidersResponse>,
}

/// Response from `GET /3/movie/{id}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TmdbMovieDetails {
    pub id: u64,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub original_title: Option<String>,
    #[serde(default)]
    pub overview: Option<String>,
    #[serde(default)]
    pub tagline: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub runtime: Option<i32>,
    #[serde(default)]
    pub poster_path: Option<String>,
    #[serde(default)]
    pub backdrop_path: Option<String>,
    #[serde(default)]
    pub vote_average: Option<f64>,
    #[serde(default)]
    pub vote_count: Option<u32>,
    #[serde(default)]
    pub imdb_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imdb_rating: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imdb_votes: Option<u32>,
    #[serde(default, deserialize_with = "null_default")]
    pub genres: Vec<TmdbGenre>,
    #[serde(default, deserialize_with = "null_default")]
    pub production_companies: Vec<TmdbCompany>,
    #[serde(default)]
    pub external_ids: Option<TmdbExternalIds>,
    #[serde(default)]
    pub credits: Option<TmdbCredits>,
    #[serde(default, rename = "watch/providers")]
    pub watch_providers: Option<TmdbWatchProvidersResponse>,
}

/// Response from `GET /3/tv/{id}/season/{season_number}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TmdbSeasonDetails {
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(default)]
    pub season_number: Option<i32>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub overview: Option<String>,
    #[serde(default)]
    pub air_date: Option<String>,
    #[serde(default)]
    pub poster_path: Option<String>,
    #[serde(default, deserialize_with = "null_default")]
    pub episodes: Vec<TmdbEpisode>,
}

/// Response from `GET /3/find/{external_id}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TmdbFindResponse {
    #[serde(default, deserialize_with = "null_default")]
    pub movie_results: Vec<TmdbMediaSummary>,
    #[serde(default, deserialize_with = "null_default")]
    pub tv_results: Vec<TmdbMediaSummary>,
}

/// Single item returned in `GET /api/resolve?ids=...`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ExternalResolveItem {
    pub query: String,
    pub source: String,
    pub external_id: String,
    #[serde(default, deserialize_with = "null_default")]
    pub movie_results: Vec<TmdbMediaSummary>,
    #[serde(default, deserialize_with = "null_default")]
    pub tv_results: Vec<TmdbMediaSummary>,
    #[serde(default)]
    pub cached: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Batched resolution response returned by `GET /api/resolve`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BatchResolveResponse {
    #[serde(default, deserialize_with = "null_default")]
    pub results: Vec<ExternalResolveItem>,
}

/// Response from `GET /3/configuration`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TmdbConfiguration {
    #[serde(default)]
    pub images: Option<TmdbImageConfig>,
    #[serde(default, deserialize_with = "null_default")]
    pub change_keys: Vec<String>,
}

/// Image base URL and supported size tokens returned in `GET /3/configuration`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TmdbImageConfig {
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub secure_base_url: Option<String>,
    #[serde(default, deserialize_with = "null_default")]
    pub poster_sizes: Vec<String>,
    #[serde(default, deserialize_with = "null_default")]
    pub backdrop_sizes: Vec<String>,
    #[serde(default, deserialize_with = "null_default")]
    pub still_sizes: Vec<String>,
    #[serde(default, deserialize_with = "null_default")]
    pub logo_sizes: Vec<String>,
}

impl TmdbImageConfig {
    /// Builds a full image URL from `secure_base_url` (falling back to `base_url`), `size`
    /// (e.g. `"w185"`), and `path` (e.g. `"/p1.jpg"`).
    pub fn image_url(&self, size: &str, path: &str) -> Option<String> {
        let base = self
            .secure_base_url
            .as_deref()
            .or(self.base_url.as_deref())?
            .trim();
        let size = size.trim().trim_matches('/');
        let path = path.trim().trim_start_matches('/');
        if base.is_empty() || size.is_empty() || path.is_empty() {
            return None;
        }
        let base = base.trim_end_matches('/');
        Some(format!("{base}/{size}/{path}"))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        TmdbConfiguration, TmdbMovieDetails, TmdbSearchMultiResponse, TmdbSeasonDetails,
        TmdbTrendingResponse, TmdbTvDetails,
    };

    #[test]
    fn deserializes_search_multi_trimmed_and_sparse_entries() {
        let raw = r#"{
            "page": 1,
            "total_pages": 2,
            "total_results": 3,
            "results": [
                {
                    "id": 95396,
                    "media_type": "tv",
                    "name": "Severance",
                    "first_air_date": "2022-02-18",
                    "poster_path": "/p1.jpg",
                    "genre_ids": [18, 9648]
                },
                {
                    "id": 5072,
                    "media_type": "movie",
                    "title": "Severance",
                    "release_date": "",
                    "poster_path": null,
                    "genre_ids": null
                },
                {
                    "id": 42,
                    "media_type": "person",
                    "name": "Adam Scott"
                }
            ]
        }"#;

        let parsed: TmdbSearchMultiResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.page, Some(1));
        assert_eq!(parsed.results.len(), 3);
        assert_eq!(parsed.results[0].name.as_deref(), Some("Severance"));
        assert_eq!(parsed.results[0].genre_ids, vec![18, 9648]);
        assert!(parsed.results[1].genre_ids.is_empty());
        assert_eq!(parsed.results[2].media_type.as_deref(), Some("person"));
    }

    #[test]
    fn deserializes_tv_details_with_missing_and_null_collections() {
        let raw = r#"{
            "id": 95396,
            "name": "Severance",
            "status": "Returning Series",
            "first_air_date": "2022-02-18",
            "poster_path": "/p1.jpg",
            "in_production": true,
            "number_of_seasons": 2,
            "episode_run_time": null,
            "genres": [{"id": 18, "name": "Drama"}],
            "seasons": [
                {"season_number": 0, "name": "Specials", "episode_count": 2},
                {"id": 135739, "season_number": 1, "name": "Season 1", "air_date": "2022-02-18", "episode_count": 9}
            ],
            "next_episode_to_air": {
                "id": 999,
                "season_number": 2,
                "episode_number": 1,
                "name": "Hello, Ms. Cobel",
                "air_date": "2025-01-17"
            }
        }"#;

        let tv: TmdbTvDetails = serde_json::from_str(raw).unwrap();
        assert_eq!(tv.id, 95396);
        assert_eq!(tv.status.as_deref(), Some("Returning Series"));
        assert!(tv.episode_run_time.is_empty());
        assert_eq!(tv.genres.len(), 1);
        assert_eq!(tv.seasons.len(), 2);
        assert_eq!(tv.seasons[0].season_number, Some(0));
        assert_eq!(
            tv.next_episode_to_air
                .as_ref()
                .and_then(|e| e.air_date.as_deref()),
            Some("2025-01-17")
        );

        // Minimal TV payload containing only `id` also succeeds.
        let minimal: TmdbTvDetails = serde_json::from_str(r#"{"id": 1}"#).unwrap();
        assert_eq!(minimal.id, 1);
        assert!(minimal.seasons.is_empty());
    }

    #[test]
    fn deserializes_movie_details_trimmed_and_minimal() {
        let raw = r#"{
            "id": 5072,
            "title": "Severance",
            "status": "Released",
            "release_date": "2006-08-25",
            "runtime": 96,
            "poster_path": "/m1.jpg",
            "genres": [{"id": 27, "name": "Horror"}]
        }"#;

        let movie: TmdbMovieDetails = serde_json::from_str(raw).unwrap();
        assert_eq!(movie.id, 5072);
        assert_eq!(movie.title.as_deref(), Some("Severance"));
        assert_eq!(movie.runtime, Some(96));
        assert_eq!(movie.genres.len(), 1);

        let minimal: TmdbMovieDetails =
            serde_json::from_str(r#"{"id": 5072, "genres": null}"#).unwrap();
        assert_eq!(minimal.runtime, None);
        assert!(minimal.genres.is_empty());
    }

    #[test]
    fn deserializes_season_details_with_missing_dates_and_runtimes() {
        let raw = r#"{
            "id": 135739,
            "season_number": 1,
            "name": "Season 1",
            "episodes": [
                {
                    "id": 1001,
                    "season_number": 1,
                    "episode_number": 1,
                    "name": "Good News About Hell",
                    "air_date": "2022-02-18",
                    "runtime": 57
                },
                {
                    "episode_number": 2,
                    "name": "TBA Episode",
                    "air_date": null,
                    "runtime": null
                }
            ]
        }"#;

        let season: TmdbSeasonDetails = serde_json::from_str(raw).unwrap();
        assert_eq!(season.season_number, Some(1));
        assert_eq!(season.episodes.len(), 2);
        assert_eq!(season.episodes[0].runtime, Some(57));
        assert_eq!(season.episodes[1].air_date, None);
        assert_eq!(season.episodes[1].runtime, None);
    }

    #[test]
    fn deserializes_trending_and_configuration_with_image_url_helper() {
        let trending_raw = r#"{
            "page": 1,
            "results": [
                {"id": 83867, "media_type": "tv", "name": "Andor", "first_air_date": "2022-09-21"}
            ]
        }"#;
        let trending: TmdbTrendingResponse = serde_json::from_str(trending_raw).unwrap();
        assert_eq!(trending.results.len(), 1);
        assert_eq!(trending.results[0].id, 83867);

        let config_raw = r#"{
            "images": {
                "base_url": "http://image.tmdb.org/t/p/",
                "secure_base_url": "https://image.tmdb.org/t/p/",
                "poster_sizes": ["w92", "w185", "w342", "original"]
            }
        }"#;
        let config: TmdbConfiguration = serde_json::from_str(config_raw).unwrap();
        let images = config.images.expect("images config");
        assert_eq!(
            images.image_url("w185", "/pPHpeI2X1qEd1CS1SeyrdhZ4qnT.jpg"),
            Some("https://image.tmdb.org/t/p/w185/pPHpeI2X1qEd1CS1SeyrdhZ4qnT.jpg".to_string())
        );
        assert_eq!(images.image_url("w185", ""), None);
    }
}
