//! Watch and unmark operations returning exact change sets for Undo.

use std::collections::BTreeSet;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::model::{EpisodeKey, TitleId, TitleKind, WatchedEpisode};
use crate::store::{Store, StoreResult};
use crate::up_next::has_aired;

/// Exact diff produced by a watch or unmark operation so the UI can offer Undo.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WatchChangeSet {
    /// Watch records inserted by the operation.
    pub added: Vec<WatchedEpisode>,
    /// Watch records deleted by the operation.
    pub removed: Vec<WatchedEpisode>,
}

impl WatchChangeSet {
    /// Returns `true` when the operation made no storage changes (idempotent no-op).
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty()
    }

    /// Returns the total number of added and removed watch records.
    pub fn affected_count(&self) -> usize {
        self.added.len() + self.removed.len()
    }
}

/// Marks a single episode watched if it does not already have any watch record.
///
/// Idempotent: calling again on an already-watched episode leaves its existing timestamp intact
/// and returns an empty [`WatchChangeSet`].
pub async fn mark_episode<S: Store>(
    store: &S,
    key: EpisodeKey,
    watched_at: DateTime<Utc>,
) -> StoreResult<WatchChangeSet> {
    if !store.get_watched_episodes(key).await?.is_empty() {
        return Ok(WatchChangeSet::default());
    }
    let record = WatchedEpisode::episode(key.title_id, key.season, key.number, watched_at);
    store.put_watched_episode(record.clone()).await?;
    Ok(WatchChangeSet {
        added: vec![record],
        removed: Vec::new(),
    })
}

/// Appends a rewatch record for `key` unless the exact `(key, watched_at)` already exists.
pub async fn rewatch_episode<S: Store>(
    store: &S,
    key: EpisodeKey,
    watched_at: DateTime<Utc>,
) -> StoreResult<WatchChangeSet> {
    let existing = store.get_watched_episodes(key).await?;
    if existing.iter().any(|w| w.watched_at == watched_at) {
        return Ok(WatchChangeSet::default());
    }
    let record = WatchedEpisode::episode(key.title_id, key.season, key.number, watched_at);
    store.put_watched_episode(record.clone()).await?;
    Ok(WatchChangeSet {
        added: vec![record],
        removed: Vec::new(),
    })
}

/// Marks a movie watched (`season = 0, number = 0`) if it is not already watched.
pub async fn mark_movie<S: Store>(
    store: &S,
    title_id: TitleId,
    watched_at: DateTime<Utc>,
) -> StoreResult<WatchChangeSet> {
    let key = EpisodeKey {
        title_id,
        season: 0,
        number: 0,
    };
    mark_episode(store, key, watched_at).await
}

async fn mark_unwatched_keys<S: Store>(
    store: &S,
    title_id: TitleId,
    mut keys: Vec<EpisodeKey>,
    watched_at: DateTime<Utc>,
) -> StoreResult<WatchChangeSet> {
    keys.sort_by_key(|k| (k.season, k.number));
    keys.dedup();

    let already_watched: BTreeSet<(u32, u32)> = store
        .list_watched_episodes(Some(title_id))
        .await?
        .into_iter()
        .map(|w| (w.season, w.number))
        .collect();

    let mut added = Vec::new();
    for key in keys {
        if !already_watched.contains(&(key.season, key.number)) {
            let record = WatchedEpisode::episode(key.title_id, key.season, key.number, watched_at);
            store.put_watched_episode(record.clone()).await?;
            added.push(record);
        }
    }

    Ok(WatchChangeSet {
        added,
        removed: Vec::new(),
    })
}

/// Marks all episodes of `season` for `title_id` watched, optionally restricted to episodes
/// aired on or before `aired_as_of`.
pub async fn mark_season<S: Store>(
    store: &S,
    title_id: TitleId,
    season: u32,
    aired_as_of: Option<NaiveDate>,
    watched_at: DateTime<Utc>,
) -> StoreResult<WatchChangeSet> {
    let keys: Vec<EpisodeKey> = store
        .list_episodes(title_id)
        .await?
        .into_iter()
        .filter(|ep| {
            ep.season == season
                && match aired_as_of {
                    Some(today) => has_aired(ep.air_date, today),
                    None => true,
                }
        })
        .map(|ep| ep.key())
        .collect();

    mark_unwatched_keys(store, title_id, keys, watched_at).await
}

/// Marks every non-special episode up to and including `target` watched while preserving
/// existing timestamps on already-watched episodes.
///
/// If `target.season == 0`, marks only that special episode.
pub async fn mark_up_to<S: Store>(
    store: &S,
    target: EpisodeKey,
    watched_at: DateTime<Utc>,
) -> StoreResult<WatchChangeSet> {
    if target.season == 0 {
        return mark_episode(store, target, watched_at).await;
    }

    let mut keys: Vec<EpisodeKey> = store
        .list_episodes(target.title_id)
        .await?
        .into_iter()
        .filter(|ep| !ep.is_special() && (ep.season, ep.number) <= (target.season, target.number))
        .map(|ep| ep.key())
        .collect();

    // Ensure `target` itself is marked even when episode metadata is not yet cached.
    keys.push(target);

    mark_unwatched_keys(store, target.title_id, keys, watched_at).await
}

/// Marks an entire show (all non-special episodes, optionally restricted to `aired_as_of`)
/// or movie watched while preserving existing timestamps.
pub async fn mark_show<S: Store>(
    store: &S,
    title_id: TitleId,
    aired_as_of: Option<NaiveDate>,
    watched_at: DateTime<Utc>,
) -> StoreResult<WatchChangeSet> {
    if title_id.kind == TitleKind::Movie {
        return mark_movie(store, title_id, watched_at).await;
    }

    let keys: Vec<EpisodeKey> = store
        .list_episodes(title_id)
        .await?
        .into_iter()
        .filter(|ep| {
            !ep.is_special()
                && match aired_as_of {
                    Some(today) => has_aired(ep.air_date, today),
                    None => true,
                }
        })
        .map(|ep| ep.key())
        .collect();

    mark_unwatched_keys(store, title_id, keys, watched_at).await
}

/// Removes all watch records for `key`, returning them in `removed` for Undo.
pub async fn unmark_episode<S: Store>(store: &S, key: EpisodeKey) -> StoreResult<WatchChangeSet> {
    let removed = store.delete_watched_episodes_for_episode(key).await?;
    Ok(WatchChangeSet {
        added: Vec::new(),
        removed,
    })
}

/// Removes all watch records for a movie (`season = 0, number = 0`).
pub async fn unmark_movie<S: Store>(store: &S, title_id: TitleId) -> StoreResult<WatchChangeSet> {
    unmark_episode(
        store,
        EpisodeKey {
            title_id,
            season: 0,
            number: 0,
        },
    )
    .await
}

async fn unmark_matching<S: Store, F>(
    store: &S,
    title_id: TitleId,
    predicate: F,
) -> StoreResult<WatchChangeSet>
where
    F: Fn(&WatchedEpisode) -> bool,
{
    let records = store.list_watched_episodes(Some(title_id)).await?;
    let mut removed = Vec::new();
    for record in records {
        if predicate(&record)
            && store
                .delete_watched_episode(record.episode_key(), record.watched_at)
                .await?
        {
            removed.push(record);
        }
    }
    Ok(WatchChangeSet {
        added: Vec::new(),
        removed,
    })
}

/// Removes all watch records for `season` of `title_id`.
pub async fn unmark_season<S: Store>(
    store: &S,
    title_id: TitleId,
    season: u32,
) -> StoreResult<WatchChangeSet> {
    unmark_matching(store, title_id, |w| w.season == season).await
}

/// Removes all watch records for `title_id`.
pub async fn unmark_show<S: Store>(store: &S, title_id: TitleId) -> StoreResult<WatchChangeSet> {
    unmark_matching(store, title_id, |_| true).await
}

/// Reverses a [`WatchChangeSet`], restoring the exact prior watch state in `store`.
pub async fn undo_watch_change<S: Store>(store: &S, change: &WatchChangeSet) -> StoreResult<()> {
    for record in &change.added {
        store
            .delete_watched_episode(record.episode_key(), record.watched_at)
            .await?;
    }
    for record in &change.removed {
        store.put_watched_episode(record.clone()).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, NaiveDate, Utc};
    use futures_executor::block_on;

    use crate::model::{
        Episode, EpisodeKey, Title, TitleId, TitleKind, TitleStatus, TrackedTitle, TrackingState,
        WatchedEpisode,
    };
    use crate::store::{MemoryStore, Store};
    use crate::up_next::{TitleUpNext, evaluate_title_up_next};

    use super::{
        mark_episode, mark_movie, mark_season, mark_show, mark_up_to, rewatch_episode,
        undo_watch_change, unmark_episode, unmark_movie, unmark_season, unmark_show,
    };

    fn ts(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(secs, 0).expect("valid timestamp")
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).expect("valid date")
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
    fn mark_episode_is_idempotent_and_undo_restores_prior_state() {
        let store = MemoryStore::new();
        let id = TitleId::tv(1);
        let key = EpisodeKey {
            title_id: id,
            season: 1,
            number: 1,
        };

        block_on(async {
            let change = mark_episode(&store, key, ts(1_700_000_100)).await.unwrap();
            assert_eq!(change.affected_count(), 1);
            assert_eq!(
                store.get_watched_episodes(key).await.unwrap(),
                vec![WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100))]
            );

            // Second call with a different timestamp is a no-op and keeps the original timestamp.
            let repeat = mark_episode(&store, key, ts(1_700_000_999)).await.unwrap();
            assert!(repeat.is_empty());
            assert_eq!(
                store.get_watched_episodes(key).await.unwrap(),
                vec![WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100))]
            );

            undo_watch_change(&store, &change).await.unwrap();
            assert!(store.get_watched_episodes(key).await.unwrap().is_empty());
        });
    }

    #[test]
    fn rewatch_episode_appends_and_undo_removes_only_rewatch() {
        let store = MemoryStore::new();
        let id = TitleId::tv(1);
        let key = EpisodeKey {
            title_id: id,
            season: 1,
            number: 1,
        };

        block_on(async {
            mark_episode(&store, key, ts(1_700_000_100)).await.unwrap();
            let rewatch = rewatch_episode(&store, key, ts(1_710_000_100))
                .await
                .unwrap();
            assert_eq!(rewatch.added.len(), 1);
            assert_eq!(store.get_watched_episodes(key).await.unwrap().len(), 2);

            // Idempotent when called with the exact same timestamp.
            let dup = rewatch_episode(&store, key, ts(1_710_000_100))
                .await
                .unwrap();
            assert!(dup.is_empty());

            undo_watch_change(&store, &rewatch).await.unwrap();
            assert_eq!(
                store.get_watched_episodes(key).await.unwrap(),
                vec![WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100))]
            );
        });
    }

    #[test]
    fn mark_and_unmark_movie_round_trip() {
        let store = MemoryStore::new();
        let movie = TitleId::movie(5072);

        block_on(async {
            let mark = mark_movie(&store, movie, ts(1_700_000_100)).await.unwrap();
            assert_eq!(mark.added.len(), 1);
            assert!(
                mark_movie(&store, movie, ts(1_700_000_200))
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(
                store
                    .list_watched_episodes(Some(movie))
                    .await
                    .unwrap()
                    .len(),
                1
            );

            undo_watch_change(&store, &mark).await.unwrap();
            assert!(
                store
                    .list_watched_episodes(Some(movie))
                    .await
                    .unwrap()
                    .is_empty()
            );

            mark_movie(&store, movie, ts(1_700_000_100)).await.unwrap();
            let unmark = unmark_movie(&store, movie).await.unwrap();
            assert_eq!(unmark.removed.len(), 1);
            assert!(unmark_movie(&store, movie).await.unwrap().is_empty());

            undo_watch_change(&store, &unmark).await.unwrap();
            assert_eq!(
                store.list_watched_episodes(Some(movie)).await.unwrap(),
                vec![WatchedEpisode::movie(movie, ts(1_700_000_100))]
            );
        });
    }

    #[test]
    fn mark_season_respects_aired_as_of_preserves_timestamps_and_undoes() {
        let store = MemoryStore::new();
        let id = TitleId::tv(10);
        let today = d(2026, 12, 3);

        block_on(async {
            store
                .put_episodes(vec![
                    ep(id, 1, 1, Some(d(2026, 11, 1))),
                    ep(id, 1, 2, Some(d(2026, 11, 8))),
                    ep(id, 1, 3, Some(d(2026, 12, 10))), // unaired
                    ep(id, 2, 1, Some(d(2026, 11, 15))),
                ])
                .await
                .unwrap();

            let s1e1 = EpisodeKey {
                title_id: id,
                season: 1,
                number: 1,
            };
            mark_episode(&store, s1e1, ts(1_700_000_100)).await.unwrap();

            let change = mark_season(&store, id, 1, Some(today), ts(1_700_000_500))
                .await
                .unwrap();
            assert_eq!(
                change.added,
                vec![WatchedEpisode::episode(id, 1, 2, ts(1_700_000_500))]
            );
            assert!(
                mark_season(&store, id, 1, Some(today), ts(1_700_000_999))
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Original timestamp on S01E01 is preserved; S01E03 (unaired) and S02E01 untouched.
            assert_eq!(
                store.list_watched_episodes(Some(id)).await.unwrap(),
                vec![
                    WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100)),
                    WatchedEpisode::episode(id, 1, 2, ts(1_700_000_500)),
                ]
            );

            undo_watch_change(&store, &change).await.unwrap();
            assert_eq!(
                store.list_watched_episodes(Some(id)).await.unwrap(),
                vec![WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100))]
            );

            // Without `aired_as_of`, marks all episodes in season 1 including unaired S01E03.
            let all_s1 = mark_season(&store, id, 1, None, ts(1_700_000_600))
                .await
                .unwrap();
            assert_eq!(all_s1.added.len(), 2);
        });
    }

    #[test]
    fn mark_up_to_fills_gaps_preserves_timestamps_ignores_specials_and_undoes() {
        let store = MemoryStore::new();
        let id = TitleId::tv(42);
        let today = d(2026, 12, 3);
        let title = Title {
            tmdb_id: 42,
            kind: TitleKind::Tv,
            name: "Andor".to_string(),
            poster_path: None,
            status: TitleStatus::ReturningSeries,
            first_air_date: Some(d(2024, 1, 1)),
            tint: None,
            details: Default::default(),
        };
        let tracked = TrackedTitle {
            title_id: id,
            state: TrackingState::Watching,
            added_at: ts(1_700_000_000),
            rating: None,
            note: None,
        };

        block_on(async {
            let episodes = vec![
                ep(id, 0, 1, Some(d(2024, 1, 1))), // special
                ep(id, 1, 1, Some(d(2024, 1, 1))),
                ep(id, 1, 2, Some(d(2024, 1, 8))),
                ep(id, 1, 3, Some(d(2024, 1, 15))),
                ep(id, 1, 4, Some(d(2024, 1, 22))),
                ep(id, 1, 5, Some(d(2024, 1, 29))),
                ep(id, 1, 6, Some(d(2024, 2, 5))),
                ep(id, 2, 1, Some(d(2025, 1, 1))),
                ep(id, 2, 2, Some(d(2025, 1, 8))),
                ep(id, 2, 3, Some(d(2025, 1, 15))),
            ];
            store.put_episodes(episodes.clone()).await.unwrap();

            // User had already watched S01E05 earlier.
            let s1e5 = EpisodeKey {
                title_id: id,
                season: 1,
                number: 5,
            };
            mark_episode(&store, s1e5, ts(1_700_000_500)).await.unwrap();

            // Appendix E #6: "mark everything up to here" on S01E05 fills E1-E4, keeps E5 timestamp, ignores S00E01.
            let fill_s1 = mark_up_to(&store, s1e5, ts(1_700_000_900)).await.unwrap();
            assert_eq!(fill_s1.added.len(), 4);
            assert!(
                mark_up_to(&store, s1e5, ts(1_700_001_000))
                    .await
                    .unwrap()
                    .is_empty()
            );

            let watched = store.list_watched_episodes(Some(id)).await.unwrap();
            assert_eq!(watched.len(), 5);
            assert_eq!(
                store.get_watched_episodes(s1e5).await.unwrap(),
                vec![WatchedEpisode::episode(id, 1, 5, ts(1_700_000_500))]
            );
            assert_eq!(
                evaluate_title_up_next(&title, &tracked, &episodes, &watched, today),
                TitleUpNext::NextEpisode {
                    title_id: id,
                    episode: episodes[6].clone(), // S01E06
                    watched_aired: 5,
                    total_aired: 9,
                }
            );

            // Undo restores exact prior state (only S01E05 watched).
            undo_watch_change(&store, &fill_s1).await.unwrap();
            assert_eq!(
                store.list_watched_episodes(Some(id)).await.unwrap(),
                vec![WatchedEpisode::episode(id, 1, 5, ts(1_700_000_500))]
            );

            // Cross-season mark_up_to S02E02 marks remaining S01 + S02E01..E02.
            let s2e2 = EpisodeKey {
                title_id: id,
                season: 2,
                number: 2,
            };
            let cross = mark_up_to(&store, s2e2, ts(1_700_002_000)).await.unwrap();
            assert_eq!(cross.added.len(), 7);
            let watched_after = store.list_watched_episodes(Some(id)).await.unwrap();
            assert_eq!(
                evaluate_title_up_next(&title, &tracked, &episodes, &watched_after, today),
                TitleUpNext::NextEpisode {
                    title_id: id,
                    episode: episodes[9].clone(), // S02E03
                    watched_aired: 8,
                    total_aired: 9,
                }
            );
        });
    }

    #[test]
    fn mark_show_handles_tv_and_movie_with_undo() {
        let store = MemoryStore::new();
        let tv = TitleId::tv(1);
        let movie = TitleId::movie(2);
        let today = d(2026, 12, 3);

        block_on(async {
            store
                .put_episodes(vec![
                    ep(tv, 0, 1, Some(d(2024, 1, 1))), // special ignored
                    ep(tv, 1, 1, Some(d(2024, 1, 1))),
                    ep(tv, 2, 1, Some(d(2024, 2, 1))),
                    ep(tv, 2, 2, Some(d(2027, 1, 1))), // unaired
                ])
                .await
                .unwrap();

            let s1e1 = EpisodeKey {
                title_id: tv,
                season: 1,
                number: 1,
            };
            mark_episode(&store, s1e1, ts(1_700_000_100)).await.unwrap();

            let tv_change = mark_show(&store, tv, Some(today), ts(1_700_000_500))
                .await
                .unwrap();
            assert_eq!(
                tv_change.added,
                vec![WatchedEpisode::episode(tv, 2, 1, ts(1_700_000_500))]
            );
            assert!(
                mark_show(&store, tv, Some(today), ts(1_700_000_900))
                    .await
                    .unwrap()
                    .is_empty()
            );

            undo_watch_change(&store, &tv_change).await.unwrap();
            assert_eq!(
                store.list_watched_episodes(Some(tv)).await.unwrap(),
                vec![WatchedEpisode::episode(tv, 1, 1, ts(1_700_000_100))]
            );

            let movie_change = mark_show(&store, movie, Some(today), ts(1_700_000_700))
                .await
                .unwrap();
            assert_eq!(
                movie_change.added,
                vec![WatchedEpisode::movie(movie, ts(1_700_000_700))]
            );
            undo_watch_change(&store, &movie_change).await.unwrap();
            assert!(
                store
                    .list_watched_episodes(Some(movie))
                    .await
                    .unwrap()
                    .is_empty()
            );
        });
    }

    #[test]
    fn unmark_episode_season_and_show_preserve_other_records_and_undo() {
        let store = MemoryStore::new();
        let show_a = TitleId::tv(1);
        let show_b = TitleId::tv(2);
        let a_s1e1 = EpisodeKey {
            title_id: show_a,
            season: 1,
            number: 1,
        };
        let a_s1e2 = EpisodeKey {
            title_id: show_a,
            season: 1,
            number: 2,
        };
        let a_s2e1 = EpisodeKey {
            title_id: show_a,
            season: 2,
            number: 1,
        };
        let b_s1e1 = EpisodeKey {
            title_id: show_b,
            season: 1,
            number: 1,
        };

        block_on(async {
            mark_episode(&store, a_s1e1, ts(1_700_000_100))
                .await
                .unwrap();
            rewatch_episode(&store, a_s1e1, ts(1_710_000_100))
                .await
                .unwrap();
            mark_episode(&store, a_s1e2, ts(1_700_000_200))
                .await
                .unwrap();
            mark_episode(&store, a_s2e1, ts(1_700_000_300))
                .await
                .unwrap();
            mark_episode(&store, b_s1e1, ts(1_700_000_400))
                .await
                .unwrap();

            // Unmark a_s1e1 (removes both rewatch timestamps) and undo.
            let unmark_ep = unmark_episode(&store, a_s1e1).await.unwrap();
            assert_eq!(unmark_ep.removed.len(), 2);
            assert!(store.get_watched_episodes(a_s1e1).await.unwrap().is_empty());
            assert!(unmark_episode(&store, a_s1e1).await.unwrap().is_empty());
            undo_watch_change(&store, &unmark_ep).await.unwrap();
            assert_eq!(store.get_watched_episodes(a_s1e1).await.unwrap().len(), 2);

            // Unmark season 1 of show_a (leaves season 2 and show_b intact) and undo.
            let unmark_s1 = unmark_season(&store, show_a, 1).await.unwrap();
            assert_eq!(unmark_s1.removed.len(), 3);
            assert_eq!(
                store.list_watched_episodes(Some(show_a)).await.unwrap(),
                vec![WatchedEpisode::episode(show_a, 2, 1, ts(1_700_000_300))]
            );
            assert_eq!(
                store
                    .list_watched_episodes(Some(show_b))
                    .await
                    .unwrap()
                    .len(),
                1
            );
            undo_watch_change(&store, &unmark_s1).await.unwrap();
            assert_eq!(
                store
                    .list_watched_episodes(Some(show_a))
                    .await
                    .unwrap()
                    .len(),
                4
            );

            // Unmark whole show_a (leaves show_b intact) and undo.
            let unmark_all = unmark_show(&store, show_a).await.unwrap();
            assert_eq!(unmark_all.removed.len(), 4);
            assert!(
                store
                    .list_watched_episodes(Some(show_a))
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(
                store
                    .list_watched_episodes(Some(show_b))
                    .await
                    .unwrap()
                    .len(),
                1
            );
            assert!(unmark_show(&store, show_a).await.unwrap().is_empty());
            undo_watch_change(&store, &unmark_all).await.unwrap();
            assert_eq!(
                store
                    .list_watched_episodes(Some(show_a))
                    .await
                    .unwrap()
                    .len(),
                4
            );
        });
    }
}
