//! TMDB API response types and mapping to `cue-core` domain types.

pub mod mapping;
pub mod types;

pub use mapping::{
    MappingError, map_episode, map_find_match, map_movie_details, map_movie_summary,
    map_season_episodes, map_tv_details, map_tv_summary, map_watch_providers_response,
};

pub use types::{
    BatchResolveResponse, ExternalResolveItem, TmdbCastMember, TmdbCompany, TmdbConfiguration,
    TmdbCreator, TmdbCredits, TmdbCrewMember, TmdbEpisode, TmdbExternalIds, TmdbFindResponse,
    TmdbGenre, TmdbGuestStar, TmdbImageConfig, TmdbMediaSummary, TmdbMovieDetails,
    TmdbPagedResponse, TmdbRegionWatchProviders, TmdbSearchMultiResponse, TmdbSeasonDetails,
    TmdbSeasonSummary, TmdbTrendingResponse, TmdbTvDetails, TmdbWatchProvider,
    TmdbWatchProvidersResponse,
};

/// Returns the crate name for smoke testing.
pub fn crate_name() -> &'static str {
    "cue-tmdb"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_test() {
        assert_eq!(crate_name(), "cue-tmdb");
    }
}
