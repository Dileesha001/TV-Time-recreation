//! On-device watch statistics and yearly recap computed from local store records.

use std::collections::{BTreeMap, BTreeSet};

use chrono::Datelike;

use crate::model::{
    Episode, EpisodeKey, RuntimeUnits, Title, TitleId, TitleKind, TrackedTitle, TrackingState,
    WatchedEpisode,
};

/// Watch count and time share for a single genre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenreStat {
    pub name: String,
    pub title_count: usize,
    pub watch_count: usize,
    pub minutes: u64,
}

/// Annual watch totals grouped by calendar year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YearlyRecap {
    pub year: i32,
    pub episodes_watched: usize,
    pub movies_watched: usize,
    pub minutes_watched: u64,
}

/// Complete on-device watch summary across all local watch records.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WatchStats {
    pub episodes_watched: usize,
    pub unique_episodes_watched: usize,
    pub movies_watched: usize,
    pub total_minutes: u64,
    pub completed_titles: usize,
    pub top_genres: Vec<GenreStat>,
    pub yearly_recap: Vec<YearlyRecap>,
}

/// Computes local watch statistics without network calls or tracking telemetry.
pub fn compute_watch_stats(
    titles: &BTreeMap<TitleId, Title>,
    tracked: &BTreeMap<TitleId, TrackedTitle>,
    episodes: &BTreeMap<TitleId, Vec<Episode>>,
    watched: &[WatchedEpisode],
) -> WatchStats {
    let mut ep_runtime_lookup: BTreeMap<EpisodeKey, u32> = BTreeMap::new();
    for ep_list in episodes.values() {
        for ep in ep_list {
            if let Some(rt) = ep.runtime
                && rt > 0
            {
                ep_runtime_lookup.insert(ep.key(), rt);
            }
        }
    }

    let mut unique_episodes = BTreeSet::new();
    let mut episodes_watched: usize = 0;
    let mut movies_watched: usize = 0;
    let mut total_minutes: u64 = 0;

    #[derive(Default)]
    struct GenreAccum {
        titles: BTreeSet<TitleId>,
        watch_count: usize,
        minutes: u64,
    }
    let mut genre_map: BTreeMap<String, GenreAccum> = BTreeMap::new();

    #[derive(Default)]
    struct YearAccum {
        episodes: usize,
        movies: usize,
        minutes: u64,
    }
    let mut year_map: BTreeMap<i32, YearAccum> = BTreeMap::new();

    for w in watched {
        let title_opt = titles.get(&w.title_id);
        let fallback_rt = title_opt
            .and_then(|t| t.details.runtime_minutes)
            .filter(|&r| r > 0);
        let minutes = match w.title_id.kind {
            TitleKind::Tv => {
                episodes_watched += 1;
                unique_episodes.insert(w.episode_key());
                u64::from(
                    ep_runtime_lookup
                        .get(&w.episode_key())
                        .copied()
                        .or(fallback_rt)
                        .unwrap_or(0),
                )
            }
            TitleKind::Movie => {
                movies_watched += 1;
                u64::from(fallback_rt.unwrap_or(0))
            }
        };

        total_minutes += minutes;

        let yr = year_map.entry(w.watched_at.year()).or_default();
        if w.title_id.kind == TitleKind::Tv {
            yr.episodes += 1;
        } else {
            yr.movies += 1;
        }
        yr.minutes += minutes;

        if let Some(title) = title_opt {
            for genre in &title.details.genres {
                let g = genre.trim();
                if g.is_empty() {
                    continue;
                }
                let acc = genre_map.entry(g.to_string()).or_default();
                acc.titles.insert(w.title_id);
                acc.watch_count += 1;
                acc.minutes += minutes;
            }
        }
    }

    let mut top_genres: Vec<GenreStat> = genre_map
        .into_iter()
        .map(|(name, acc)| GenreStat {
            name,
            title_count: acc.titles.len(),
            watch_count: acc.watch_count,
            minutes: acc.minutes,
        })
        .collect();
    top_genres.sort_by(|a, b| {
        b.watch_count
            .cmp(&a.watch_count)
            .then_with(|| b.minutes.cmp(&a.minutes))
            .then_with(|| a.name.cmp(&b.name))
    });
    top_genres.truncate(6);

    let mut yearly_recap: Vec<YearlyRecap> = year_map
        .into_iter()
        .map(|(year, acc)| YearlyRecap {
            year,
            episodes_watched: acc.episodes,
            movies_watched: acc.movies,
            minutes_watched: acc.minutes,
        })
        .collect();
    yearly_recap.sort_by_key(|a| std::cmp::Reverse(a.year));

    let completed_titles = tracked
        .values()
        .filter(|t| t.state == TrackingState::Completed)
        .count();

    WatchStats {
        episodes_watched,
        unique_episodes_watched: unique_episodes.len(),
        movies_watched,
        total_minutes,
        completed_titles,
        top_genres,
        yearly_recap,
    }
}

/// Formats total watch minutes into human-readable hours/days or total minutes.
pub fn format_watch_duration(minutes: u64, units: RuntimeUnits) -> String {
    if units == RuntimeUnits::Minutes {
        return format!("{minutes} min");
    }
    let hours = minutes / 60;
    let rem_mins = minutes % 60;
    if hours == 0 {
        format!("{rem_mins} min")
    } else if rem_mins == 0 {
        format!("{hours} h")
    } else {
        format!("{hours} h {rem_mins} min")
    }
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, NaiveDate, Utc};

    use crate::model::{TitleDetails, TitleStatus};

    use super::*;

    fn ts(y: i32, secs_offset: i64) -> DateTime<Utc> {
        let jan1 = NaiveDate::from_ymd_opt(y, 2, 1)
            .unwrap()
            .and_hms_opt(12, 0, 0)
            .unwrap()
            .and_utc();
        jan1 + chrono::Duration::seconds(secs_offset)
    }

    #[test]
    fn computes_hand_checked_stats_genres_and_yearly_recap() {
        let tv_id = TitleId::tv(95396);
        let movie_id = TitleId::movie(550);

        let mut titles = BTreeMap::new();
        titles.insert(
            tv_id,
            Title {
                tmdb_id: 95396,
                kind: TitleKind::Tv,
                name: "Severance".to_string(),
                poster_path: None,
                status: TitleStatus::ReturningSeries,
                first_air_date: None,
                tint: None,
                details: TitleDetails {
                    genres: vec!["Drama".to_string(), "Sci-Fi & Fantasy".to_string()],
                    runtime_minutes: Some(50),
                    ..TitleDetails::default()
                },
            },
        );
        titles.insert(
            movie_id,
            Title {
                tmdb_id: 550,
                kind: TitleKind::Movie,
                name: "Fight Club".to_string(),
                poster_path: None,
                status: TitleStatus::Released,
                first_air_date: None,
                tint: None,
                details: TitleDetails {
                    genres: vec!["Drama".to_string(), "Thriller".to_string()],
                    runtime_minutes: Some(139),
                    ..TitleDetails::default()
                },
            },
        );

        let mut tracked = BTreeMap::new();
        tracked.insert(
            movie_id,
            TrackedTitle {
                title_id: movie_id,
                state: TrackingState::Completed,
                added_at: ts(2025, 0),
                rating: Some(5),
                note: None,
            },
        );

        let mut episodes = BTreeMap::new();
        episodes.insert(
            tv_id,
            vec![
                Episode {
                    title_id: tv_id,
                    season: 1,
                    number: 1,
                    name: "Ep 1".to_string(),
                    air_date: None,
                    runtime: Some(57),
                    overview: None,
                    still_path: None,
                    episode_type: None,
                    tmdb_rating_tenths: None,
                    tmdb_vote_count: None,
                    crew: Vec::new(),
                    guest_stars: Vec::new(),
                },
                Episode {
                    title_id: tv_id,
                    season: 1,
                    number: 2,
                    name: "Ep 2".to_string(),
                    air_date: None,
                    runtime: None, // should fall back to Title.details.runtime_minutes (50)
                    overview: None,
                    still_path: None,
                    episode_type: None,
                    tmdb_rating_tenths: None,
                    tmdb_vote_count: None,
                    crew: Vec::new(),
                    guest_stars: Vec::new(),
                },
            ],
        );

        let watched = vec![
            WatchedEpisode::episode(tv_id, 1, 1, ts(2025, 10)),
            WatchedEpisode::episode(tv_id, 1, 2, ts(2026, 20)),
            WatchedEpisode::movie(movie_id, ts(2026, 30)),
        ];

        let stats = compute_watch_stats(&titles, &tracked, &episodes, &watched);
        assert_eq!(stats.episodes_watched, 2);
        assert_eq!(stats.unique_episodes_watched, 2);
        assert_eq!(stats.movies_watched, 1);
        assert_eq!(stats.total_minutes, 57 + 50 + 139); // 246 min = 4 h 6 min
        assert_eq!(stats.completed_titles, 1);
        assert_eq!(
            format_watch_duration(stats.total_minutes, RuntimeUnits::HoursAndMinutes),
            "4 h 6 min"
        );
        assert_eq!(stats.top_genres[0].name, "Drama");
        assert_eq!(stats.top_genres[0].watch_count, 3);
        assert_eq!(stats.top_genres[0].title_count, 2);

        assert_eq!(stats.yearly_recap.len(), 2);
        assert_eq!(stats.yearly_recap[0].year, 2026);
        assert_eq!(stats.yearly_recap[0].episodes_watched, 1);
        assert_eq!(stats.yearly_recap[0].movies_watched, 1);
        assert_eq!(stats.yearly_recap[0].minutes_watched, 189);
        assert_eq!(stats.yearly_recap[1].year, 2025);
        assert_eq!(stats.yearly_recap[1].minutes_watched, 57);
    }
}
