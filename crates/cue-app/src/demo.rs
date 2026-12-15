//! Dev-only 500-title generator for testing smooth scrolling and large-library performance.
//!
//! Excluded from release builds via `#[cfg(debug_assertions)]`.

use chrono::{DateTime, Duration, NaiveDate, Utc};

use cue_core::{
    Episode, Store, StoreResult, Title, TitleId, TitleKind, TitleStatus, TrackedTitle,
    TrackingState, WatchedEpisode,
};

#[allow(dead_code)]
pub const DEMO_SEED_MARKER: &str = "Cue Demo Seed 500";
const DEMO_BASE_TMDB_ID: u64 = 900_000_001;

/// Generated synthetic dataset used only in debug builds.
pub struct DemoDataset {
    pub titles: Vec<Title>,
    pub episodes: Vec<Episode>,
    pub tracked: Vec<TrackedTitle>,
    pub watched: Vec<WatchedEpisode>,
}

/// Deterministically builds `count` synthetic TV shows and movies across all five statuses.
pub fn generate_demo_dataset(count: usize, today: NaiveDate, now: DateTime<Utc>) -> DemoDataset {
    let mut titles = Vec::with_capacity(count);
    let mut episodes = Vec::with_capacity(count * 4);
    let mut tracked = Vec::with_capacity(count);
    let mut watched = Vec::with_capacity(count * 2);

    let tint_palette = [
        "#1D3A57", "#23424E", "#2B3654", "#3E304D", "#46332C", "#253F36",
    ];
    let states = [
        TrackingState::Watching,
        TrackingState::Planned,
        TrackingState::Completed,
        TrackingState::Paused,
        TrackingState::Dropped,
    ];

    for idx in 0..count {
        let tmdb_id = DEMO_BASE_TMDB_ID + idx as u64;
        let is_movie = idx % 5 == 4;
        let kind = if is_movie {
            TitleKind::Movie
        } else {
            TitleKind::Tv
        };
        let state = states[idx % states.len()];
        let title_id = TitleId::new(kind, tmdb_id);

        let status = match (is_movie, state) {
            (true, _) => TitleStatus::Released,
            (false, TrackingState::Completed) => TitleStatus::Ended,
            _ => TitleStatus::ReturningSeries,
        };

        let first_air_date = today - Duration::days(365 + (idx as i64 % 500));
        titles.push(Title {
            tmdb_id,
            kind,
            name: format!("Demo Title {:03}", idx + 1),
            poster_path: None,
            status,
            first_air_date: Some(first_air_date),
            tint: Some(tint_palette[idx % tint_palette.len()].to_string()),
            details: Default::default(),
        });

        let added_at = now - Duration::hours(idx as i64);
        tracked.push(TrackedTitle {
            title_id,
            state,
            added_at,
            rating: None,
            note: None,
        });

        if is_movie {
            if state == TrackingState::Completed {
                watched.push(WatchedEpisode::movie(
                    title_id,
                    added_at + Duration::minutes(5),
                ));
            }
            continue;
        }

        let ep_count = 6_u32;
        for ep_num in 1..=ep_count {
            let air_date = if ep_num == 6 && idx % 3 == 0 {
                today + Duration::days(7)
            } else {
                today - Duration::days(i64::from(ep_count - ep_num) * 7)
            };
            episodes.push(Episode {
                title_id,
                season: 1,
                number: ep_num,
                name: format!("Episode {ep_num}"),
                air_date: Some(air_date),
                runtime: Some(42),
                overview: None,
                still_path: None,
                episode_type: None,
                tmdb_rating_tenths: None,
                tmdb_vote_count: None,
                crew: Vec::new(),
                guest_stars: Vec::new(),
            });

            let should_watch = match state {
                TrackingState::Completed => true,
                TrackingState::Watching => ep_num <= ((idx as u32) % 3) + 1,
                TrackingState::Paused | TrackingState::Dropped => ep_num == 1,
                TrackingState::Planned => false,
            };
            if should_watch {
                watched.push(WatchedEpisode::episode(
                    title_id,
                    1,
                    ep_num,
                    added_at + Duration::minutes(i64::from(ep_num) * 45),
                ));
            }
        }
    }

    DemoDataset {
        titles,
        episodes,
        tracked,
        watched,
    }
}

/// Inserts `count` synthetic demo titles into `store`.
pub async fn seed_demo_data<S: Store>(
    store: &S,
    count: usize,
    today: NaiveDate,
    now: DateTime<Utc>,
) -> StoreResult<usize> {
    let dataset = generate_demo_dataset(count, today, now);
    for title in dataset.titles {
        store.put_title(title).await?;
    }
    store.put_episodes(dataset.episodes).await?;
    for tracked in dataset.tracked {
        store.put_tracked_title(tracked).await?;
    }
    for watched in dataset.watched {
        store.put_watched_episode(watched).await?;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use futures_executor::block_on;

    use super::*;
    use crate::library_logic::compute_status_counts;
    use crate::storage::codec::{KeyedStore, SimKvDb};

    #[test]
    fn seeds_500_unique_demo_titles_across_all_statuses() {
        block_on(async {
            let store = KeyedStore::new(SimKvDb::new());
            let today = NaiveDate::from_ymd_opt(2026, 12, 15).expect("valid date");
            let now = DateTime::from_timestamp(1_765_800_000, 0).expect("valid ts");

            let seeded = seed_demo_data(&store, 500, today, now)
                .await
                .expect("seed 500 demo titles");
            assert_eq!(seeded, 500);

            let titles = store.list_titles().await.expect("list titles");
            let tracked = store.list_tracked_titles().await.expect("list tracked");
            assert_eq!(titles.len(), 500);
            assert_eq!(tracked.len(), 500);

            let unique_ids: BTreeSet<TitleId> = titles.iter().map(Title::id).collect();
            assert_eq!(unique_ids.len(), 500);

            let counts = compute_status_counts(&tracked);
            assert_eq!(counts.watching, 100);
            assert_eq!(counts.planned, 100);
            assert_eq!(counts.completed, 100);
            assert_eq!(counts.paused, 100);
            assert_eq!(counts.dropped, 100);
        });
    }
}
