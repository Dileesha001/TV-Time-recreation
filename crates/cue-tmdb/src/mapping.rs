//! Conversion from tolerant TMDB responses into Cue's domain model.

use chrono::NaiveDate;
use cue_core::{
    Episode, EpisodeCrewMember, EpisodeGuestStar, Title, TitleId, TitleKind, TitleStatus,
};
use std::collections::BTreeSet;
use std::fmt;

use crate::types::{
    TmdbEpisode, TmdbMediaSummary, TmdbMovieDetails, TmdbSeasonDetails, TmdbTvDetails,
};

/// A TMDB payload did not contain enough valid information to create a core value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MappingError(&'static str);

impl fmt::Display for MappingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for MappingError {}

fn required_name(name: Option<&str>, original: Option<&str>) -> Result<String, MappingError> {
    [name, original]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|name| !name.is_empty())
        .map(str::to_owned)
        .ok_or(MappingError("TMDB title is missing a name"))
}

fn date(value: Option<&str>) -> Option<NaiveDate> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| NaiveDate::parse_from_str(value, "%Y-%m-%d").ok())
}

fn status(value: Option<&str>) -> TitleStatus {
    match value.map(str::trim) {
        Some("Returning Series") => TitleStatus::ReturningSeries,
        Some("In Production") => TitleStatus::InProduction,
        Some("Planned") | Some("Rumored") => TitleStatus::Planned,
        Some("Ended") => TitleStatus::Ended,
        Some("Canceled") | Some("Cancelled") => TitleStatus::Canceled,
        Some("Released") => TitleStatus::Released,
        _ => TitleStatus::Unknown,
    }
}

/// Maps a TMDB search/trending TV item. Other media types are rejected explicitly.
pub fn map_tv_summary(summary: &TmdbMediaSummary) -> Result<Title, MappingError> {
    if summary.media_type.as_deref() != Some("tv") {
        return Err(MappingError("TMDB summary is not a TV title"));
    }
    Ok(Title {
        tmdb_id: summary.id,
        kind: TitleKind::Tv,
        name: required_name(summary.name.as_deref(), summary.original_name.as_deref())?,
        poster_path: summary
            .poster_path
            .clone()
            .filter(|path| !path.trim().is_empty()),
        status: TitleStatus::Unknown,
        first_air_date: date(summary.first_air_date.as_deref()),
        tint: None,
    })
}

/// Maps a TMDB search/trending movie item. Other media types are rejected explicitly.
pub fn map_movie_summary(summary: &TmdbMediaSummary) -> Result<Title, MappingError> {
    if summary.media_type.as_deref() != Some("movie") {
        return Err(MappingError("TMDB summary is not a movie title"));
    }
    Ok(Title {
        tmdb_id: summary.id,
        kind: TitleKind::Movie,
        name: required_name(summary.title.as_deref(), summary.original_title.as_deref())?,
        poster_path: summary
            .poster_path
            .clone()
            .filter(|path| !path.trim().is_empty()),
        status: TitleStatus::Unknown,
        first_air_date: date(summary.release_date.as_deref()),
        tint: None,
    })
}

/// Maps detailed TV metadata, leaving absent or malformed air dates empty.
pub fn map_tv_details(details: &TmdbTvDetails) -> Result<Title, MappingError> {
    Ok(Title {
        tmdb_id: details.id,
        kind: TitleKind::Tv,
        name: required_name(details.name.as_deref(), details.original_name.as_deref())?,
        poster_path: details
            .poster_path
            .clone()
            .filter(|path| !path.trim().is_empty()),
        status: status(details.status.as_deref()),
        first_air_date: date(details.first_air_date.as_deref()),
        tint: None,
    })
}

/// Maps detailed movie metadata. The core title uses `first_air_date` for its release date too.
pub fn map_movie_details(details: &TmdbMovieDetails) -> Result<Title, MappingError> {
    Ok(Title {
        tmdb_id: details.id,
        kind: TitleKind::Movie,
        name: required_name(details.title.as_deref(), details.original_title.as_deref())?,
        poster_path: details
            .poster_path
            .clone()
            .filter(|path| !path.trim().is_empty()),
        status: status(details.status.as_deref()),
        first_air_date: date(details.release_date.as_deref()),
        tint: None,
    })
}

const MAX_EPISODE_CREW: usize = 8;
const MAX_EPISODE_GUEST_STARS: usize = 10;

fn trimmed_non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn is_creative_crew_job(job: &str) -> bool {
    matches!(
        job,
        "Director" | "Writer" | "Screenplay" | "Story" | "Teleplay"
    )
}

/// Maps an episode, using the season response's number when the episode omits it.
/// Season 0 specials are preserved as season 0 for core logic to handle deliberately.
pub fn map_episode(
    episode: &TmdbEpisode,
    tv_id: u64,
    fallback_season: Option<i32>,
) -> Result<Episode, MappingError> {
    let season = episode
        .season_number
        .or(fallback_season)
        .filter(|number| *number >= 0)
        .and_then(|number| u32::try_from(number).ok())
        .ok_or(MappingError(
            "TMDB episode is missing a valid season number",
        ))?;
    let number = episode
        .episode_number
        .filter(|number| *number >= 0)
        .and_then(|number| u32::try_from(number).ok())
        .ok_or(MappingError(
            "TMDB episode is missing a valid episode number",
        ))?;

    let vote_count = episode.vote_count.filter(|&c| c > 0);
    let tmdb_rating_tenths = episode.vote_average.and_then(|avg| {
        if !avg.is_finite() || avg <= 0.0 || episode.vote_count == Some(0) {
            None
        } else {
            let tenths = (avg.clamp(0.0, 10.0) * 10.0).round() as u8;
            (tenths > 0).then_some(tenths)
        }
    });

    let mut seen_crew = BTreeSet::new();
    let mut crew = Vec::new();
    for member in &episode.crew {
        let Some(job) = trimmed_non_empty(member.job.as_deref()) else {
            continue;
        };
        if !is_creative_crew_job(&job) {
            continue;
        }
        let Some(name) = trimmed_non_empty(member.name.as_deref()) else {
            continue;
        };
        if seen_crew.insert((name.clone(), job.clone())) {
            crew.push(EpisodeCrewMember { name, job });
            if crew.len() >= MAX_EPISODE_CREW {
                break;
            }
        }
    }

    let mut guest_indices: Vec<usize> = (0..episode.guest_stars.len()).collect();
    guest_indices.sort_by_key(|&i| episode.guest_stars[i].order.unwrap_or(i32::MAX));
    let mut seen_guests = BTreeSet::new();
    let mut guest_stars = Vec::new();
    for idx in guest_indices {
        let g = &episode.guest_stars[idx];
        let Some(name) = trimmed_non_empty(g.name.as_deref()) else {
            continue;
        };
        if seen_guests.insert(name.clone()) {
            guest_stars.push(EpisodeGuestStar {
                name,
                character: trimmed_non_empty(g.character.as_deref()),
                profile_path: trimmed_non_empty(g.profile_path.as_deref()),
            });
            if guest_stars.len() >= MAX_EPISODE_GUEST_STARS {
                break;
            }
        }
    }

    Ok(Episode {
        title_id: TitleId::tv(tv_id),
        season,
        number,
        name: episode
            .name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or("Untitled episode")
            .to_owned(),
        air_date: date(episode.air_date.as_deref()),
        runtime: episode
            .runtime
            .filter(|runtime| *runtime >= 0)
            .and_then(|runtime| u32::try_from(runtime).ok()),
        overview: trimmed_non_empty(episode.overview.as_deref()),
        still_path: trimmed_non_empty(episode.still_path.as_deref()),
        episode_type: trimmed_non_empty(episode.episode_type.as_deref()),
        tmdb_rating_tenths,
        tmdb_vote_count: vote_count,
        crew,
        guest_stars,
    })
}

/// Maps all episodes in a season, applying the season number as a fallback.
pub fn map_season_episodes(
    season: &TmdbSeasonDetails,
    tv_id: u64,
) -> Result<Vec<Episode>, MappingError> {
    season
        .episodes
        .iter()
        .map(|episode| map_episode(episode, tv_id, season.season_number))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{TmdbMovieDetails, TmdbTvDetails};

    #[test]
    fn maps_tv_summary_and_uses_original_name_when_needed() {
        let summary: TmdbMediaSummary = serde_json::from_str(
            r#"{"id":42,"media_type":"tv","name":"  ","original_name":"Example","poster_path":null,"first_air_date":"2020-02-03"}"#,
        ).expect("parse summary");
        let title = map_tv_summary(&summary).expect("map TV summary");
        assert_eq!(title.id(), TitleId::tv(42));
        assert_eq!(title.name, "Example");
        assert_eq!(title.poster_path, None);
        assert_eq!(title.first_air_date, NaiveDate::from_ymd_opt(2020, 2, 3));
    }

    #[test]
    fn maps_movie_and_distinguishes_same_tmdb_id_from_tv() {
        let summary = TmdbMediaSummary {
            id: 42,
            media_type: Some("movie".into()),
            title: Some("Film".into()),
            release_date: Some("bad-date".into()),
            ..Default::default()
        };
        let movie = map_movie_summary(&summary).expect("map movie");
        assert_eq!(movie.id(), TitleId::movie(42));
        assert_eq!(movie.first_air_date, None);
        assert_ne!(movie.id(), TitleId::tv(42));
        assert!(map_tv_summary(&summary).is_err());
    }

    #[test]
    fn maps_details_statuses_and_missing_posters() {
        let tv: TmdbTvDetails = serde_json::from_str(
            r#"{"id":7,"name":"Show","status":"Ended","poster_path":"","first_air_date":null}"#,
        )
        .expect("parse TV details");
        let mapped_tv = map_tv_details(&tv).expect("map TV details");
        assert_eq!(mapped_tv.status, TitleStatus::Ended);
        assert_eq!(mapped_tv.poster_path, None);
        assert_eq!(mapped_tv.first_air_date, None);

        let movie: TmdbMovieDetails = serde_json::from_str(
            r#"{"id":8,"original_title":"Original","status":"Released","release_date":"2021-11-09"}"#,
        ).expect("parse movie details");
        let mapped_movie = map_movie_details(&movie).expect("map movie details");
        assert_eq!(mapped_movie.name, "Original");
        assert_eq!(mapped_movie.status, TitleStatus::Released);
        assert_eq!(
            mapped_movie.first_air_date,
            NaiveDate::from_ymd_opt(2021, 11, 9)
        );
    }

    #[test]
    fn maps_episode_season_fallback_specials_and_optional_fields() {
        let season: TmdbSeasonDetails = serde_json::from_str(
            r#"{"season_number":0,"episodes":[{"episode_number":1,"name":"Special","air_date":"","runtime":-1},{"season_number":2,"episode_number":3,"name":null,"air_date":"2022-03-04","runtime":45}]}"#,
        ).expect("parse season");
        let episodes = map_season_episodes(&season, 99).expect("map episodes");
        assert_eq!(episodes[0].title_id, TitleId::tv(99));
        assert_eq!(episodes[0].season, 0);
        assert!(episodes[0].is_special());
        assert_eq!(episodes[0].air_date, None);
        assert_eq!(episodes[0].runtime, None);
        assert_eq!(episodes[1].season, 2);
        assert_eq!(episodes[1].name, "Untitled episode");
        assert_eq!(episodes[1].runtime, Some(45));
    }

    #[test]
    fn rejects_titles_without_names_and_episodes_without_numbers() {
        let summary = TmdbMediaSummary {
            id: 1,
            media_type: Some("tv".into()),
            ..Default::default()
        };
        assert_eq!(
            map_tv_summary(&summary).unwrap_err().to_string(),
            "TMDB title is missing a name"
        );
        let episode = TmdbEpisode::default();
        assert!(map_episode(&episode, 1, Some(1)).is_err());
    }
}
