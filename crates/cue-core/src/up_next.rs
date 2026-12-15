//! Up Next evaluation and local air-date helpers.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use chrono::NaiveDate;

use crate::model::{
    Episode, Title, TitleId, TitleKind, TrackedTitle, TrackingState, WatchedEpisode,
};
use crate::store::{Store, StoreResult};
pub use crate::time::{has_aired, local_date};

/// Per-title Up Next evaluation result.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum TitleUpNext {
    /// A TV title has an unwatched aired episode ready to watch.
    NextEpisode {
        title_id: TitleId,
        episode: Episode,
        watched_aired: usize,
        total_aired: usize,
    },
    /// A Watching movie has aired/released and has not been watched yet.
    NextMovie { title_id: TitleId },
    /// All aired episodes (or an unreleased movie) are caught up; `next_air_date == None` means TBA.
    CaughtUp {
        title_id: TitleId,
        next_air_date: Option<NaiveDate>,
    },
    /// All episodes (or movie) are watched and the title has ended/released.
    Completed { title_id: TitleId },
    /// Title is not currently in [`TrackingState::Watching`].
    NotWatching { title_id: TitleId },
}

impl TitleUpNext {
    /// Returns the [`TitleId`] this evaluation belongs to.
    pub const fn title_id(&self) -> TitleId {
        match self {
            Self::NextEpisode { title_id, .. }
            | Self::NextMovie { title_id }
            | Self::CaughtUp { title_id, .. }
            | Self::Completed { title_id }
            | Self::NotWatching { title_id } => *title_id,
        }
    }
}

/// Aggregated Up Next view across all tracked titles in a [`Store`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpNextSummary {
    /// Titles with an episode or movie ready to watch now.
    pub up_next: Vec<TitleUpNext>,
    /// Watching titles with nothing aired left to watch.
    pub caught_up: Vec<TitleUpNext>,
    /// Watching titles that have reached completion (all aired+known episodes watched and ended, or watched movie).
    pub newly_completed: Vec<TitleId>,
    /// Number of unwatched non-special episodes airing on `today` across Watching TV titles.
    pub airing_today_count: usize,
}

/// Evaluates Up Next state for a single `title` given its `tracked` status, cached `episodes`,
/// user `watched` records, and the user's current local `today` date.
pub fn evaluate_title_up_next(
    title: &Title,
    tracked: &TrackedTitle,
    episodes: &[Episode],
    watched: &[WatchedEpisode],
    today: NaiveDate,
) -> TitleUpNext {
    let title_id = title.id();

    if tracked.state != TrackingState::Watching {
        return TitleUpNext::NotWatching { title_id };
    }

    if title.kind == TitleKind::Movie {
        if watched.iter().any(|w| w.title_id == title_id) {
            return TitleUpNext::Completed { title_id };
        }
        return if has_aired(title.first_air_date, today) {
            TitleUpNext::NextMovie { title_id }
        } else {
            TitleUpNext::CaughtUp {
                title_id,
                next_air_date: title.first_air_date.filter(|&d| d > today),
            }
        };
    }

    let mut non_special: Vec<Episode> = episodes
        .iter()
        .filter(|ep| ep.title_id == title_id && !ep.is_special())
        .cloned()
        .collect();
    // If duplicate (season, number) records are passed, prefer entries with a known air_date
    // (and the earliest air_date) before deduplicating.
    non_special.sort_by_key(|ep| (ep.season, ep.number, ep.air_date.is_none(), ep.air_date));
    non_special.dedup_by_key(|ep| (ep.season, ep.number));

    let watched_set: BTreeSet<(u32, u32)> = watched
        .iter()
        .filter(|w| w.title_id == title_id && w.season > 0)
        .map(|w| (w.season, w.number))
        .collect();

    let mut total_aired = 0_usize;
    let mut watched_aired = 0_usize;
    let mut first_unwatched_aired: Option<Episode> = None;

    for ep in &non_special {
        if has_aired(ep.air_date, today) {
            total_aired += 1;
            if watched_set.contains(&(ep.season, ep.number)) {
                watched_aired += 1;
            } else if first_unwatched_aired.is_none() {
                first_unwatched_aired = Some(ep.clone());
            }
        }
    }

    if let Some(episode) = first_unwatched_aired {
        return TitleUpNext::NextEpisode {
            title_id,
            episode,
            watched_aired,
            total_aired,
        };
    }

    let unwatched_episodes: Vec<&Episode> = non_special
        .iter()
        .filter(|ep| !watched_set.contains(&(ep.season, ep.number)))
        .collect();

    let next_air_date = unwatched_episodes
        .iter()
        .filter_map(|ep| ep.air_date)
        .filter(|&d| d > today)
        .min();

    if !non_special.is_empty() && unwatched_episodes.is_empty() && title.status.is_ended() {
        TitleUpNext::Completed { title_id }
    } else {
        TitleUpNext::CaughtUp {
            title_id,
            next_air_date,
        }
    }
}

/// Evaluates Up Next across all [`TrackingState::Watching`] titles in `store`.
pub async fn compute_up_next_from_store<S: Store>(
    store: &S,
    today: NaiveDate,
) -> StoreResult<UpNextSummary> {
    let tracked_list = store.list_tracked_titles().await?;
    let mut up_next_items = Vec::new();
    let mut caught_up_items = Vec::new();
    let mut newly_completed = Vec::new();
    let mut airing_today_count = 0_usize;

    for tracked in tracked_list {
        if tracked.state != TrackingState::Watching {
            continue;
        }
        let Some(title) = store.get_title(tracked.title_id).await? else {
            continue;
        };
        let episodes = if title.kind == TitleKind::Tv {
            store.list_episodes(tracked.title_id).await?
        } else {
            Vec::new()
        };
        let watched = store.list_watched_episodes(Some(tracked.title_id)).await?;

        if title.kind == TitleKind::Tv {
            let watched_set: BTreeSet<(u32, u32)> = watched
                .iter()
                .filter(|w| w.title_id == tracked.title_id && w.season > 0)
                .map(|w| (w.season, w.number))
                .collect();
            let mut seen_today_keys = BTreeSet::new();
            for ep in &episodes {
                if ep.title_id == tracked.title_id
                    && !ep.is_special()
                    && ep.air_date == Some(today)
                    && !watched_set.contains(&(ep.season, ep.number))
                {
                    seen_today_keys.insert((ep.season, ep.number));
                }
            }
            airing_today_count += seen_today_keys.len();
        }

        let eval = evaluate_title_up_next(&title, &tracked, &episodes, &watched, today);
        let latest_watched = watched.iter().map(|w| w.watched_at).max();
        let sort_name = title.name.to_lowercase();

        match eval {
            TitleUpNext::NextEpisode { .. } | TitleUpNext::NextMovie { .. } => {
                up_next_items.push((
                    Reverse(latest_watched),
                    Reverse(tracked.added_at),
                    sort_name,
                    title.id(),
                    eval,
                ));
            }
            TitleUpNext::CaughtUp { next_air_date, .. } => {
                caught_up_items.push((
                    next_air_date.is_none(),
                    next_air_date,
                    sort_name,
                    title.id(),
                    eval,
                ));
            }
            TitleUpNext::Completed { title_id } => {
                newly_completed.push(title_id);
            }
            TitleUpNext::NotWatching { .. } => {}
        }
    }

    up_next_items.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.cmp(&b.3))
    });
    caught_up_items.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.cmp(&b.3))
    });

    Ok(UpNextSummary {
        up_next: up_next_items.into_iter().map(|x| x.4).collect(),
        caught_up: caught_up_items.into_iter().map(|x| x.4).collect(),
        newly_completed,
        airing_today_count,
    })
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
    use futures_executor::block_on;

    use crate::model::{
        Episode, Title, TitleId, TitleKind, TitleStatus, TrackedTitle, TrackingState,
        WatchedEpisode,
    };
    use crate::store::{MemoryStore, Store};

    use super::{TitleUpNext, compute_up_next_from_store, evaluate_title_up_next, local_date};

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).expect("valid date")
    }

    fn ts(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(secs, 0).expect("valid timestamp")
    }

    fn tv_title(id: u64, name: &str, status: TitleStatus) -> Title {
        Title {
            tmdb_id: id,
            kind: TitleKind::Tv,
            name: name.to_string(),
            poster_path: None,
            status,
            first_air_date: Some(d(2022, 1, 1)),
            tint: None,
            details: Default::default(),
        }
    }

    fn movie_title(id: u64, name: &str, release: Option<NaiveDate>) -> Title {
        Title {
            tmdb_id: id,
            kind: TitleKind::Movie,
            name: name.to_string(),
            poster_path: None,
            status: TitleStatus::Released,
            first_air_date: release,
            tint: None,
            details: Default::default(),
        }
    }

    fn tracked(title_id: TitleId, state: TrackingState) -> TrackedTitle {
        TrackedTitle {
            title_id,
            state,
            added_at: ts(1_700_000_000),
            rating: None,
            note: None,
        }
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
    fn appendix_e_01_nothing_watched_returns_s01e01() {
        let id = TitleId::tv(1);
        let title = tv_title(1, "Severance", TitleStatus::ReturningSeries);
        let episodes = vec![
            ep(id, 1, 1, Some(d(2022, 2, 18))),
            ep(id, 1, 2, Some(d(2022, 2, 25))),
        ];
        let res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes,
            &[],
            d(2022, 3, 1),
        );
        assert_eq!(
            res,
            TitleUpNext::NextEpisode {
                title_id: id,
                episode: episodes[0].clone(),
                watched_aired: 0,
                total_aired: 2,
            }
        );
    }

    #[test]
    fn appendix_e_02_first_episode_watched_returns_s01e02() {
        let id = TitleId::tv(1);
        let title = tv_title(1, "Severance", TitleStatus::ReturningSeries);
        let episodes = vec![
            ep(id, 1, 1, Some(d(2022, 2, 18))),
            ep(id, 1, 2, Some(d(2022, 2, 25))),
        ];
        let watched = vec![WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100))];
        let res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes,
            &watched,
            d(2022, 3, 1),
        );
        assert_eq!(
            res,
            TitleUpNext::NextEpisode {
                title_id: id,
                episode: episodes[1].clone(),
                watched_aired: 1,
                total_aired: 2,
            }
        );
    }

    #[test]
    fn appendix_e_03_whole_season_watched_returns_s02e01_if_aired() {
        let id = TitleId::tv(1);
        let title = tv_title(1, "Severance", TitleStatus::ReturningSeries);
        let episodes = vec![
            ep(id, 1, 1, Some(d(2022, 2, 18))),
            ep(id, 1, 2, Some(d(2022, 2, 25))),
            ep(id, 2, 1, Some(d(2025, 1, 17))),
        ];
        let watched = vec![
            WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100)),
            WatchedEpisode::episode(id, 1, 2, ts(1_700_000_200)),
        ];
        let res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes,
            &watched,
            d(2025, 1, 20),
        );
        assert_eq!(
            res,
            TitleUpNext::NextEpisode {
                title_id: id,
                episode: episodes[2].clone(),
                watched_aired: 2,
                total_aired: 3,
            }
        );
    }

    #[test]
    fn appendix_e_04_season_2_unaired_returns_caught_up_with_air_date() {
        let id = TitleId::tv(1);
        let title = tv_title(1, "Severance", TitleStatus::ReturningSeries);
        let episodes = vec![
            ep(id, 1, 1, Some(d(2022, 2, 18))),
            ep(id, 2, 1, Some(d(2025, 1, 17))),
            ep(id, 2, 2, Some(d(2025, 1, 24))),
        ];
        let watched = vec![WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100))];
        let res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes,
            &watched,
            d(2025, 1, 10),
        );
        assert_eq!(
            res,
            TitleUpNext::CaughtUp {
                title_id: id,
                next_air_date: Some(d(2025, 1, 17)),
            }
        );
    }

    #[test]
    fn appendix_e_05_watched_e5_but_not_e3_returns_e3() {
        let id = TitleId::tv(1);
        let title = tv_title(1, "Andor", TitleStatus::ReturningSeries);
        let episodes: Vec<Episode> = (1..=6).map(|n| ep(id, 1, n, Some(d(2024, 1, n)))).collect();
        let watched = vec![
            WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100)),
            WatchedEpisode::episode(id, 1, 2, ts(1_700_000_200)),
            WatchedEpisode::episode(id, 1, 5, ts(1_700_000_500)),
        ];
        let res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes,
            &watched,
            d(2024, 2, 1),
        );
        assert_eq!(
            res,
            TitleUpNext::NextEpisode {
                title_id: id,
                episode: episodes[2].clone(),
                watched_aired: 3,
                total_aired: 6,
            }
        );
    }

    #[test]
    fn appendix_e_06_filled_up_to_e5_keeping_timestamps_advances_to_e6() {
        let id = TitleId::tv(1);
        let title = tv_title(1, "Andor", TitleStatus::ReturningSeries);
        let episodes: Vec<Episode> = (1..=6).map(|n| ep(id, 1, n, Some(d(2024, 1, n)))).collect();
        let watched = vec![
            WatchedEpisode::episode(id, 1, 1, ts(1_700_000_900)),
            WatchedEpisode::episode(id, 1, 2, ts(1_700_000_900)),
            WatchedEpisode::episode(id, 1, 3, ts(1_700_000_900)),
            WatchedEpisode::episode(id, 1, 4, ts(1_700_000_900)),
            WatchedEpisode::episode(id, 1, 5, ts(1_700_000_500)),
        ];
        let res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes,
            &watched,
            d(2024, 2, 1),
        );
        assert_eq!(
            res,
            TitleUpNext::NextEpisode {
                title_id: id,
                episode: episodes[5].clone(),
                watched_aired: 5,
                total_aired: 6,
            }
        );
    }

    #[test]
    fn appendix_e_07_season_0_specials_are_ignored() {
        let id = TitleId::tv(1);
        let title = tv_title(1, "Doctor Who", TitleStatus::ReturningSeries);
        let episodes = vec![
            ep(id, 0, 1, Some(d(2020, 12, 25))),
            ep(id, 1, 1, Some(d(2024, 5, 10))),
        ];
        let res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes,
            &[],
            d(2024, 6, 1),
        );
        assert_eq!(
            res,
            TitleUpNext::NextEpisode {
                title_id: id,
                episode: episodes[1].clone(),
                watched_aired: 0,
                total_aired: 1,
            }
        );
    }

    #[test]
    fn appendix_e_08_missing_air_date_is_treated_as_unaired() {
        let id = TitleId::tv(1);
        let title = tv_title(1, "Silo", TitleStatus::ReturningSeries);
        let episodes = vec![ep(id, 1, 1, Some(d(2024, 1, 1))), ep(id, 2, 1, None)];
        let watched = vec![WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100))];
        let res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes,
            &watched,
            d(2026, 12, 3),
        );
        assert_eq!(
            res,
            TitleUpNext::CaughtUp {
                title_id: id,
                next_air_date: None,
            }
        );
    }

    #[test]
    fn appendix_e_09_episode_airing_today_in_local_timezone_counts_as_aired() {
        let id = TitleId::tv(1);
        let title = tv_title(1, "The Bear", TitleStatus::ReturningSeries);
        let episodes = vec![ep(id, 3, 1, Some(d(2026, 6, 27)))];

        // 2026-06-26 20:00 UTC is 2026-06-27 01:30 in UTC+05:30, and 2026-06-26 15:00 in UTC-05:00.
        let now_utc = DateTime::parse_from_rfc3339("2026-06-26T20:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let ist = FixedOffset::east_opt(5 * 3600 + 30 * 60).unwrap();
        let est = FixedOffset::west_opt(5 * 3600).unwrap();

        let ist_today = local_date(now_utc, ist);
        let est_today = local_date(now_utc, est);
        assert_eq!(ist_today, d(2026, 6, 27));
        assert_eq!(est_today, d(2026, 6, 26));

        let ist_res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes,
            &[],
            ist_today,
        );
        assert_eq!(
            ist_res,
            TitleUpNext::NextEpisode {
                title_id: id,
                episode: episodes[0].clone(),
                watched_aired: 0,
                total_aired: 1,
            }
        );

        let est_res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes,
            &[],
            est_today,
        );
        assert_eq!(
            est_res,
            TitleUpNext::CaughtUp {
                title_id: id,
                next_air_date: Some(d(2026, 6, 27)),
            }
        );
    }

    #[test]
    fn appendix_e_10_all_watched_and_ended_is_completed() {
        let id = TitleId::tv(1);
        let title = tv_title(1, "Succession", TitleStatus::Ended);
        let episodes = vec![ep(id, 1, 1, Some(d(2018, 6, 3)))];
        let watched = vec![WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100))];
        let res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes,
            &watched,
            d(2026, 1, 1),
        );
        assert_eq!(res, TitleUpNext::Completed { title_id: id });
    }

    #[test]
    fn appendix_e_11_all_watched_and_continuing_is_caught_up_with_date_or_tba() {
        let id = TitleId::tv(1);
        let title = tv_title(1, "Slow Horses", TitleStatus::ReturningSeries);
        let episodes_tba = vec![ep(id, 1, 1, Some(d(2022, 4, 1)))];
        let watched = vec![WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100))];

        let res_tba = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes_tba,
            &watched,
            d(2026, 1, 1),
        );
        assert_eq!(
            res_tba,
            TitleUpNext::CaughtUp {
                title_id: id,
                next_air_date: None,
            }
        );

        let episodes_dated = vec![
            ep(id, 1, 1, Some(d(2022, 4, 1))),
            ep(id, 2, 1, Some(d(2026, 12, 20))),
        ];
        let res_dated = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes_dated,
            &watched,
            d(2026, 12, 3),
        );
        assert_eq!(
            res_dated,
            TitleUpNext::CaughtUp {
                title_id: id,
                next_air_date: Some(d(2026, 12, 20)),
            }
        );
    }

    #[test]
    fn appendix_e_12_dropped_and_paused_never_appear_in_up_next() {
        let id = TitleId::tv(1);
        let title = tv_title(1, "Lost", TitleStatus::Ended);
        let episodes = vec![ep(id, 1, 1, Some(d(2004, 9, 22)))];

        for state in [
            TrackingState::Dropped,
            TrackingState::Paused,
            TrackingState::Planned,
            TrackingState::Completed,
        ] {
            let res =
                evaluate_title_up_next(&title, &tracked(id, state), &episodes, &[], d(2026, 1, 1));
            assert_eq!(res, TitleUpNext::NotWatching { title_id: id });
        }
    }

    #[test]
    fn appendix_e_13_rewatch_second_record_does_not_change_up_next() {
        let id = TitleId::tv(1);
        let title = tv_title(1, "Severance", TitleStatus::ReturningSeries);
        let episodes = vec![
            ep(id, 1, 1, Some(d(2022, 2, 18))),
            ep(id, 1, 2, Some(d(2022, 2, 25))),
        ];
        let watched = vec![
            WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100)),
            WatchedEpisode::episode(id, 1, 1, ts(1_710_000_100)),
        ];
        let res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes,
            &watched,
            d(2024, 1, 1),
        );
        assert_eq!(
            res,
            TitleUpNext::NextEpisode {
                title_id: id,
                episode: episodes[1].clone(),
                watched_aired: 1,
                total_aired: 2,
            }
        );
    }

    #[test]
    fn appendix_e_14_unmark_e3_after_watching_e1_to_e5_returns_e3() {
        let id = TitleId::tv(1);
        let title = tv_title(1, "Andor", TitleStatus::ReturningSeries);
        let episodes: Vec<Episode> = (1..=5).map(|n| ep(id, 1, n, Some(d(2024, 1, n)))).collect();
        let watched = vec![
            WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100)),
            WatchedEpisode::episode(id, 1, 2, ts(1_700_000_200)),
            WatchedEpisode::episode(id, 1, 4, ts(1_700_000_400)),
            WatchedEpisode::episode(id, 1, 5, ts(1_700_000_500)),
        ];
        let res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes,
            &watched,
            d(2024, 2, 1),
        );
        assert_eq!(
            res,
            TitleUpNext::NextEpisode {
                title_id: id,
                episode: episodes[2].clone(),
                watched_aired: 4,
                total_aired: 5,
            }
        );
    }

    #[test]
    fn appendix_e_15_new_episode_inserted_in_past_season_surfaces() {
        let id = TitleId::tv(1);
        let title = tv_title(1, "Show", TitleStatus::ReturningSeries);
        let episodes = vec![
            ep(id, 1, 1, Some(d(2023, 1, 1))),
            ep(id, 1, 2, Some(d(2023, 1, 8))),
            ep(id, 2, 1, Some(d(2024, 1, 1))),
        ];
        let watched = vec![
            WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100)),
            WatchedEpisode::episode(id, 2, 1, ts(1_700_000_200)),
        ];
        let res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes,
            &watched,
            d(2025, 1, 1),
        );
        assert_eq!(
            res,
            TitleUpNext::NextEpisode {
                title_id: id,
                episode: episodes[1].clone(),
                watched_aired: 2,
                total_aired: 3,
            }
        );
    }

    #[test]
    fn appendix_e_16_episode_numbers_with_gaps_e1_e2_e4() {
        let id = TitleId::tv(1);
        let title = tv_title(1, "Gapped", TitleStatus::ReturningSeries);
        let episodes = vec![
            ep(id, 1, 1, Some(d(2024, 1, 1))),
            ep(id, 1, 2, Some(d(2024, 1, 8))),
            ep(id, 1, 4, Some(d(2024, 1, 22))),
        ];
        let after_e1 = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes,
            &[WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100))],
            d(2024, 2, 1),
        );
        assert_eq!(
            after_e1,
            TitleUpNext::NextEpisode {
                title_id: id,
                episode: episodes[1].clone(),
                watched_aired: 1,
                total_aired: 3,
            }
        );

        let after_e2 = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &episodes,
            &[
                WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100)),
                WatchedEpisode::episode(id, 1, 2, ts(1_700_000_200)),
            ],
            d(2024, 2, 1),
        );
        assert_eq!(
            after_e2,
            TitleUpNext::NextEpisode {
                title_id: id,
                episode: episodes[2].clone(),
                watched_aired: 2,
                total_aired: 3,
            }
        );
    }

    #[test]
    fn appendix_e_17_watched_movie_never_appears_in_up_next() {
        let id = TitleId::movie(5072);
        let title = movie_title(5072, "Severance", Some(d(2006, 8, 25)));
        let watched = vec![WatchedEpisode::movie(id, ts(1_700_000_100))];
        let res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &[],
            &watched,
            d(2026, 12, 3),
        );
        assert_eq!(res, TitleUpNext::Completed { title_id: id });
    }

    #[test]
    fn ended_show_with_no_episodes_or_upcoming_finale_stays_caught_up() {
        let id = TitleId::tv(77);
        let title = tv_title(77, "Miniseries", TitleStatus::Ended);

        let empty_res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &[],
            &[],
            d(2026, 12, 3),
        );
        assert_eq!(
            empty_res,
            TitleUpNext::CaughtUp {
                title_id: id,
                next_air_date: None,
            }
        );

        let finale_upcoming = vec![
            ep(id, 1, 1, Some(d(2026, 12, 1))),
            ep(id, 1, 2, Some(d(2026, 12, 10))),
        ];
        let upcoming_res = evaluate_title_up_next(
            &title,
            &tracked(id, TrackingState::Watching),
            &finale_upcoming,
            &[WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100))],
            d(2026, 12, 3),
        );
        assert_eq!(
            upcoming_res,
            TitleUpNext::CaughtUp {
                title_id: id,
                next_air_date: Some(d(2026, 12, 10)),
            }
        );
    }

    #[test]
    fn unwatched_movie_surfaces_when_released_and_waits_when_future() {
        let released_id = TitleId::movie(10);
        let released = movie_title(10, "Released Film", Some(d(2025, 5, 1)));
        assert_eq!(
            evaluate_title_up_next(
                &released,
                &tracked(released_id, TrackingState::Watching),
                &[],
                &[],
                d(2026, 12, 3),
            ),
            TitleUpNext::NextMovie {
                title_id: released_id
            }
        );

        let future_id = TitleId::movie(11);
        let future = movie_title(11, "Future Film", Some(d(2027, 1, 15)));
        assert_eq!(
            evaluate_title_up_next(
                &future,
                &tracked(future_id, TrackingState::Watching),
                &[],
                &[],
                d(2026, 12, 3),
            ),
            TitleUpNext::CaughtUp {
                title_id: future_id,
                next_air_date: Some(d(2027, 1, 15)),
            }
        );
    }

    #[test]
    fn store_compute_up_next_groups_sorts_and_counts_airing_today() {
        let store = MemoryStore::new();
        let today = d(2026, 12, 3);

        block_on(async {
            let show_a = tv_title(1, "Alpha", TitleStatus::ReturningSeries);
            let show_b = tv_title(2, "Beta", TitleStatus::ReturningSeries);
            let show_caught = tv_title(3, "Gamma", TitleStatus::ReturningSeries);
            let show_done = tv_title(4, "Delta", TitleStatus::Ended);
            let show_paused = tv_title(5, "Epsilon", TitleStatus::ReturningSeries);
            let movie_watched = movie_title(6, "Watched Movie", Some(d(2020, 1, 1)));

            for title in [
                &show_a,
                &show_b,
                &show_caught,
                &show_done,
                &show_paused,
                &movie_watched,
            ] {
                store.put_title(title.clone()).await.unwrap();
            }

            store
                .put_episodes(vec![
                    ep(show_a.id(), 1, 1, Some(d(2026, 12, 1))),
                    ep(show_a.id(), 1, 2, Some(today)),
                    ep(show_b.id(), 1, 1, Some(today)),
                    ep(show_caught.id(), 1, 1, Some(d(2026, 12, 1))),
                    ep(show_caught.id(), 1, 2, Some(d(2026, 12, 10))),
                    ep(show_done.id(), 1, 1, Some(d(2020, 1, 1))),
                    ep(show_paused.id(), 1, 1, Some(today)),
                ])
                .await
                .unwrap();

            store
                .put_tracked_title(TrackedTitle {
                    title_id: show_a.id(),
                    state: TrackingState::Watching,
                    added_at: ts(1_700_000_000),
                    rating: None,
                    note: None,
                })
                .await
                .unwrap();
            store
                .put_tracked_title(TrackedTitle {
                    title_id: show_b.id(),
                    state: TrackingState::Watching,
                    added_at: ts(1_700_000_500),
                    rating: None,
                    note: None,
                })
                .await
                .unwrap();
            store
                .put_tracked_title(tracked(show_caught.id(), TrackingState::Watching))
                .await
                .unwrap();
            store
                .put_tracked_title(tracked(show_done.id(), TrackingState::Watching))
                .await
                .unwrap();
            store
                .put_tracked_title(tracked(show_paused.id(), TrackingState::Paused))
                .await
                .unwrap();
            store
                .put_tracked_title(tracked(movie_watched.id(), TrackingState::Watching))
                .await
                .unwrap();

            // Watch Alpha S01E01 most recently so Alpha sorts ahead of unwatched Beta.
            store
                .put_watched_episode(WatchedEpisode::episode(
                    show_a.id(),
                    1,
                    1,
                    ts(1_700_001_000),
                ))
                .await
                .unwrap();
            store
                .put_watched_episode(WatchedEpisode::episode(
                    show_caught.id(),
                    1,
                    1,
                    ts(1_700_000_200),
                ))
                .await
                .unwrap();
            store
                .put_watched_episode(WatchedEpisode::episode(
                    show_done.id(),
                    1,
                    1,
                    ts(1_700_000_300),
                ))
                .await
                .unwrap();
            store
                .put_watched_episode(WatchedEpisode::movie(movie_watched.id(), ts(1_700_000_400)))
                .await
                .unwrap();

            let summary = compute_up_next_from_store(&store, today).await.unwrap();
            assert_eq!(summary.up_next.len(), 2);
            assert_eq!(summary.up_next[0].title_id(), show_a.id());
            assert_eq!(summary.up_next[1].title_id(), show_b.id());
            assert_eq!(
                summary.caught_up,
                vec![TitleUpNext::CaughtUp {
                    title_id: show_caught.id(),
                    next_air_date: Some(d(2026, 12, 10)),
                }]
            );
            assert_eq!(
                summary.newly_completed,
                vec![show_done.id(), movie_watched.id()]
            );
            // Alpha S01E02 + Beta S01E01 air today; Paused Epsilon does not count.
            assert_eq!(summary.airing_today_count, 2);
        });
    }
}
