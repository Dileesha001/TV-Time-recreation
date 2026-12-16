//! Show, season, and movie watch progress calculations.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::model::{Episode, SeasonFeedback, Title, TitleId, TitleKind, WatchedEpisode};
use crate::store::{Store, StoreResult};
use crate::up_next::has_aired;

/// Progress summary against aired non-special episodes (or released movie).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Progress {
    /// Number of distinct aired episodes (or movie) watched.
    pub watched: usize,
    /// Total number of aired non-special episodes (or 1 for a released movie).
    pub total_aired: usize,
    /// Integer completion percentage (`0..=100`); `100` only when `total_aired > 0 && watched == total_aired`.
    pub percent: u8,
    /// `true` when every aired non-special episode has been watched (including `0/0`).
    pub caught_up: bool,
}

impl Progress {
    /// Builds a [`Progress`] summary from raw `watched` and `total_aired` counts.
    pub fn new(watched: usize, total_aired: usize) -> Self {
        let watched = watched.min(total_aired);
        let caught_up = watched >= total_aired;
        let percent = if total_aired == 0 {
            0
        } else if watched == total_aired {
            100
        } else {
            ((watched * 100) / total_aired).min(99) as u8
        };
        Self {
            watched,
            total_aired,
            percent,
            caught_up,
        }
    }

    /// Returns the number of aired episodes remaining to catch up.
    pub const fn remaining(&self) -> usize {
        self.total_aired.saturating_sub(self.watched)
    }
}

/// Progress summary for a single season of a TV show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeasonProgress {
    pub season: u32,
    pub progress: Progress,
}

fn watched_set_for_title(title_id: TitleId, watched: &[WatchedEpisode]) -> BTreeSet<(u32, u32)> {
    watched
        .iter()
        .filter(|w| w.title_id == title_id && w.season > 0)
        .map(|w| (w.season, w.number))
        .collect()
}

fn progress_from_aired_keys(
    aired_keys: impl Iterator<Item = (u32, u32)>,
    watched_set: &BTreeSet<(u32, u32)>,
) -> Progress {
    let unique_aired: BTreeSet<(u32, u32)> = aired_keys.collect();
    let total_aired = unique_aired.len();
    let watched = unique_aired
        .iter()
        .filter(|key| watched_set.contains(key))
        .count();
    Progress::new(watched, total_aired)
}

/// Calculates overall progress for `title_id` across all aired non-special episodes (`season > 0`).
pub fn calculate_show_progress(
    title_id: TitleId,
    episodes: &[Episode],
    watched: &[WatchedEpisode],
    today: NaiveDate,
) -> Progress {
    let watched_set = watched_set_for_title(title_id, watched);
    progress_from_aired_keys(
        episodes
            .iter()
            .filter(|ep| {
                ep.title_id == title_id && !ep.is_special() && has_aired(ep.air_date, today)
            })
            .map(|ep| (ep.season, ep.number)),
        &watched_set,
    )
}

/// Calculates progress for a single `season` of `title_id`.
///
/// Season `0` (specials) returns `Progress::new(0, 0)`.
pub fn calculate_season_progress(
    title_id: TitleId,
    season: u32,
    episodes: &[Episode],
    watched: &[WatchedEpisode],
    today: NaiveDate,
) -> Progress {
    if season == 0 {
        return Progress::new(0, 0);
    }
    let watched_set = watched_set_for_title(title_id, watched);
    progress_from_aired_keys(
        episodes
            .iter()
            .filter(|ep| {
                ep.title_id == title_id && ep.season == season && has_aired(ep.air_date, today)
            })
            .map(|ep| (ep.season, ep.number)),
        &watched_set,
    )
}

/// Calculates sorted per-season progress for all non-special seasons (`season > 0`) of `title_id`.
pub fn calculate_all_seasons_progress(
    title_id: TitleId,
    episodes: &[Episode],
    watched: &[WatchedEpisode],
    today: NaiveDate,
) -> Vec<SeasonProgress> {
    let watched_set = watched_set_for_title(title_id, watched);
    let mut by_season: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();

    for ep in episodes {
        if ep.title_id == title_id && !ep.is_special() {
            let aired_numbers = by_season.entry(ep.season).or_default();
            if has_aired(ep.air_date, today) {
                aired_numbers.insert(ep.number);
            }
        }
    }

    by_season
        .into_iter()
        .map(|(season, aired_numbers)| {
            let total_aired = aired_numbers.len();
            let watched_count = aired_numbers
                .iter()
                .filter(|num| watched_set.contains(&(season, **num)))
                .count();
            SeasonProgress {
                season,
                progress: Progress::new(watched_count, total_aired),
            }
        })
        .collect()
}

/// Calculates progress for either a TV show or a movie.
pub fn calculate_title_progress(
    title: &Title,
    episodes: &[Episode],
    watched: &[WatchedEpisode],
    today: NaiveDate,
) -> Progress {
    let title_id = title.id();
    match title.kind {
        TitleKind::Tv => calculate_show_progress(title_id, episodes, watched, today),
        TitleKind::Movie => {
            if !has_aired(title.first_air_date, today) {
                Progress::new(0, 0)
            } else if watched.iter().any(|w| w.title_id == title_id) {
                Progress::new(1, 1)
            } else {
                Progress::new(0, 1)
            }
        }
    }
}

/// Loads `title_id` from `store` and computes its [`Progress`] as of `today`.
pub async fn get_title_progress<S: Store>(
    store: &S,
    title_id: TitleId,
    today: NaiveDate,
) -> StoreResult<Option<Progress>> {
    let Some(title) = store.get_title(title_id).await? else {
        return Ok(None);
    };
    let episodes = if title.kind == TitleKind::Tv {
        store.list_episodes(title_id).await?
    } else {
        Vec::new()
    };
    let watched = store.list_watched_episodes(Some(title_id)).await?;
    Ok(Some(calculate_title_progress(
        &title, &episodes, &watched, today,
    )))
}

/// Returns `true` when `season` is fully aired and watched, not yet rated or dismissed, and `quiet_mode` is off.
pub fn should_show_season_rating_prompt(
    episodes: &[Episode],
    watched: &[WatchedEpisode],
    feedback: Option<&SeasonFeedback>,
    season: u32,
    today: NaiveDate,
    quiet_mode: bool,
) -> bool {
    if quiet_mode || season == 0 {
        return false;
    }
    if let Some(fb) = feedback
        && (fb.rating.is_some() || fb.prompt_dismissed)
    {
        return false;
    }

    let mut season_eps: Vec<&Episode> = episodes.iter().filter(|e| e.season == season).collect();
    if season_eps.is_empty() {
        return false;
    }
    season_eps.sort_by_key(|e| e.number);
    season_eps.dedup_by_key(|e| e.number);

    let all_aired = season_eps.iter().all(|e| has_aired(e.air_date, today));
    if !all_aired {
        return false;
    }

    let watched_nums: BTreeSet<u32> = watched
        .iter()
        .filter(|w| w.season == season)
        .map(|w| w.number)
        .collect();
    season_eps.iter().all(|e| watched_nums.contains(&e.number))
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, NaiveDate, Utc};
    use futures_executor::block_on;

    use crate::model::{
        Episode, SeasonFeedback, Title, TitleId, TitleKind, TitleStatus, WatchedEpisode,
    };
    use crate::store::{MemoryStore, Store};

    use super::{
        Progress, SeasonProgress, calculate_all_seasons_progress, calculate_season_progress,
        calculate_show_progress, calculate_title_progress, get_title_progress,
        should_show_season_rating_prompt,
    };

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).expect("valid date")
    }

    fn ts(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(secs, 0).expect("valid timestamp")
    }

    fn ep(title_id: TitleId, season: u32, number: u32, air_date: Option<NaiveDate>) -> Episode {
        Episode {
            title_id,
            season,
            number,
            name: format!("S{season:02}E{number:02}"),
            air_date,
            runtime: Some(45),
            overview: None,
            still_path: None,
            episode_type: None,
            tmdb_rating_tenths: None,
            tmdb_vote_count: None,
            crew: Vec::new(),
            guest_stars: Vec::new(),
        }
    }

    #[test]
    fn all_watched_show_and_rewatches_do_not_inflate_count() {
        let id = TitleId::tv(1);
        let today = d(2026, 12, 3);
        let episodes = vec![
            ep(id, 1, 1, Some(d(2024, 1, 1))),
            ep(id, 1, 2, Some(d(2024, 1, 8))),
            ep(id, 1, 2, Some(d(2024, 1, 8))), // duplicate catalog entry deduplicated
        ];
        let watched = vec![
            WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100)),
            WatchedEpisode::episode(id, 1, 1, ts(1_710_000_100)), // rewatch
            WatchedEpisode::episode(id, 1, 2, ts(1_700_000_200)),
        ];

        let p = calculate_show_progress(id, &episodes, &watched, today);
        assert_eq!(
            p,
            Progress {
                watched: 2,
                total_aired: 2,
                percent: 100,
                caught_up: true,
            }
        );
        assert_eq!(p.remaining(), 0);
    }

    #[test]
    fn none_watched_show_returns_zero_percent() {
        let id = TitleId::tv(1);
        let today = d(2026, 12, 3);
        let episodes = vec![
            ep(id, 1, 1, Some(d(2024, 1, 1))),
            ep(id, 1, 2, Some(d(2024, 1, 8))),
            ep(id, 1, 3, Some(d(2024, 1, 15))),
        ];

        let p = calculate_show_progress(id, &episodes, &[], today);
        assert_eq!(
            p,
            Progress {
                watched: 0,
                total_aired: 3,
                percent: 0,
                caught_up: false,
            }
        );
        assert_eq!(p.remaining(), 3);
    }

    #[test]
    fn season_rating_prompt_respects_completion_dismissal_and_quiet_mode() {
        let id = TitleId::tv(95396);
        let today = d(2026, 12, 16);
        let episodes = vec![
            ep(id, 1, 1, Some(d(2024, 1, 1))),
            ep(id, 1, 2, Some(d(2024, 1, 8))),
        ];
        let watched = vec![
            WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100)),
            WatchedEpisode::episode(id, 1, 2, ts(1_700_000_200)),
        ];

        assert!(should_show_season_rating_prompt(
            &episodes, &watched, None, 1, today, false
        ));
        assert!(!should_show_season_rating_prompt(
            &episodes, &watched, None, 1, today, true
        ));

        let dismissed = SeasonFeedback {
            title_id: id,
            season: 1,
            rating: None,
            note: None,
            prompt_dismissed: true,
            updated_at: ts(1_700_000_300),
        };
        assert!(!should_show_season_rating_prompt(
            &episodes,
            &watched,
            Some(&dismissed),
            1,
            today,
            false
        ));
    }

    #[test]
    fn partial_seasons_and_per_season_breakdown() {
        let id = TitleId::tv(1);
        let today = d(2026, 12, 3);
        let episodes = vec![
            ep(id, 0, 1, Some(d(2024, 1, 1))), // special ignored
            ep(id, 1, 1, Some(d(2024, 1, 1))), // watched
            ep(id, 1, 2, Some(d(2024, 1, 8))), // watched
            ep(id, 2, 1, Some(d(2025, 1, 1))), // watched
            ep(id, 2, 2, Some(d(2025, 1, 8))), // aired, unwatched
            ep(id, 2, 3, Some(d(2027, 1, 1))), // future, excluded
            ep(id, 3, 1, None),                // missing air date, excluded
        ];
        let watched = vec![
            WatchedEpisode::episode(id, 0, 1, ts(1_700_000_050)),
            WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100)),
            WatchedEpisode::episode(id, 1, 2, ts(1_700_000_200)),
            WatchedEpisode::episode(id, 2, 1, ts(1_700_000_300)),
            WatchedEpisode::episode(id, 2, 3, ts(1_700_000_400)), // future watch doesn't inflate aired count
        ];

        assert_eq!(
            calculate_show_progress(id, &episodes, &watched, today),
            Progress {
                watched: 3,
                total_aired: 4,
                percent: 75,
                caught_up: false,
            }
        );
        assert_eq!(
            calculate_season_progress(id, 0, &episodes, &watched, today),
            Progress::new(0, 0)
        );
        assert_eq!(
            calculate_all_seasons_progress(id, &episodes, &watched, today),
            vec![
                SeasonProgress {
                    season: 1,
                    progress: Progress {
                        watched: 2,
                        total_aired: 2,
                        percent: 100,
                        caught_up: true,
                    },
                },
                SeasonProgress {
                    season: 2,
                    progress: Progress {
                        watched: 1,
                        total_aired: 2,
                        percent: 50,
                        caught_up: false,
                    },
                },
                SeasonProgress {
                    season: 3,
                    progress: Progress {
                        watched: 0,
                        total_aired: 0,
                        percent: 0,
                        caught_up: true,
                    },
                },
            ]
        );
    }

    #[test]
    fn near_complete_percent_never_rounds_to_100() {
        let p = Progress::new(199, 200);
        assert_eq!(p.percent, 99);
        assert!(!p.caught_up);
        assert_eq!(p.remaining(), 1);
    }

    #[test]
    fn movie_progress_handles_unreleased_unwatched_and_watched() {
        let today = d(2026, 12, 3);
        let unreleased = Title {
            tmdb_id: 1,
            kind: TitleKind::Movie,
            name: "Upcoming".to_string(),
            poster_path: None,
            status: TitleStatus::Planned,
            first_air_date: Some(d(2027, 5, 1)),
            tint: None,
            details: Default::default(),
        };
        assert_eq!(
            calculate_title_progress(&unreleased, &[], &[], today),
            Progress::new(0, 0)
        );

        let released = Title {
            tmdb_id: 2,
            kind: TitleKind::Movie,
            name: "Released".to_string(),
            poster_path: None,
            status: TitleStatus::Released,
            first_air_date: Some(d(2025, 5, 1)),
            tint: None,
            details: Default::default(),
        };
        assert_eq!(
            calculate_title_progress(&released, &[], &[], today),
            Progress::new(0, 1)
        );
        assert_eq!(
            calculate_title_progress(
                &released,
                &[],
                &[WatchedEpisode::movie(released.id(), ts(1_700_000_100))],
                today
            ),
            Progress::new(1, 1)
        );
    }

    #[test]
    fn store_get_title_progress_returns_none_for_missing_and_some_for_present() {
        let store = MemoryStore::new();
        let id = TitleId::tv(99);
        let today = d(2026, 12, 3);

        block_on(async {
            assert_eq!(get_title_progress(&store, id, today).await.unwrap(), None);

            store
                .put_title(Title {
                    tmdb_id: 99,
                    kind: TitleKind::Tv,
                    name: "Severance".to_string(),
                    poster_path: None,
                    status: TitleStatus::ReturningSeries,
                    first_air_date: Some(d(2022, 2, 18)),
                    tint: None,
                    details: Default::default(),
                })
                .await
                .unwrap();
            store
                .put_episodes(vec![
                    ep(id, 1, 1, Some(d(2022, 2, 18))),
                    ep(id, 1, 2, Some(d(2022, 2, 25))),
                ])
                .await
                .unwrap();
            store
                .put_watched_episode(WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100)))
                .await
                .unwrap();

            assert_eq!(
                get_title_progress(&store, id, today).await.unwrap(),
                Some(Progress::new(1, 2))
            );
        });
    }
}
