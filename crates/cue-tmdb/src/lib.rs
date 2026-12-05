//! TMDB API response types and mapping to `cue-core` domain types.

pub mod types;

pub use types::{
    TmdbConfiguration, TmdbEpisode, TmdbGenre, TmdbImageConfig, TmdbMediaSummary, TmdbMovieDetails,
    TmdbPagedResponse, TmdbSearchMultiResponse, TmdbSeasonDetails, TmdbSeasonSummary,
    TmdbTrendingResponse, TmdbTvDetails,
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
