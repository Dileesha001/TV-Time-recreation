//! Property-based tests for `cue-core` (Task 1.8).

use std::collections::BTreeSet;

use chrono::{DateTime, NaiveDate, Utc};
use cue_core::{
    Episode, EpisodeKey, ImportMode, MemoryStore, RuntimeUnits, Settings, Store, SyncState,
    ThemePreference, Title, TitleId, TitleKind, TitleStatus, TitleUpNext, TrackedTitle,
    TrackingState, WatchedEpisode, collect_store_payloads, create_sync_credentials, decrypt_record,
    derive_record_key, diff_store_into_outbox, encrypt_record, evaluate_title_up_next,
    export_from_store, export_store_to_csv, export_store_to_json, has_aired, import_csv_into_store,
    import_json_into_store, mark_episode, mark_movie, mark_season, mark_show, mark_up_to,
    merge_envelopes_into_store, rewatch_episode, undo_watch_change, unmark_episode, unmark_movie,
    unmark_season, unmark_show,
};
use futures_executor::block_on;
use proptest::prelude::*;

fn arb_date() -> impl Strategy<Value = NaiveDate> {
    (2020_i32..=2028, 1_u32..=12, 1_u32..=28)
        .prop_map(|(y, m, d)| NaiveDate::from_ymd_opt(y, m, d).expect("valid day <= 28"))
}

fn arb_opt_date() -> impl Strategy<Value = Option<NaiveDate>> {
    prop_oneof![Just(None), arb_date().prop_map(Some)]
}

fn arb_timestamp() -> impl Strategy<Value = DateTime<Utc>> {
    (1_600_000_000_i64..=1_850_000_000_i64)
        .prop_map(|secs| DateTime::from_timestamp(secs, 0).expect("valid timestamp"))
}

fn arb_title_kind() -> impl Strategy<Value = TitleKind> {
    prop_oneof![Just(TitleKind::Tv), Just(TitleKind::Movie)]
}

fn arb_title_id() -> impl Strategy<Value = TitleId> {
    (arb_title_kind(), 1_u64..=6).prop_map(|(kind, tmdb_id)| TitleId::new(kind, tmdb_id))
}

fn arb_title_status() -> impl Strategy<Value = TitleStatus> {
    prop_oneof![
        Just(TitleStatus::ReturningSeries),
        Just(TitleStatus::InProduction),
        Just(TitleStatus::Planned),
        Just(TitleStatus::Ended),
        Just(TitleStatus::Canceled),
        Just(TitleStatus::Released),
        Just(TitleStatus::Unknown),
    ]
}

fn arb_tracking_state() -> impl Strategy<Value = TrackingState> {
    prop_oneof![
        Just(TrackingState::Watching),
        Just(TrackingState::Planned),
        Just(TrackingState::Completed),
        Just(TrackingState::Paused),
        Just(TrackingState::Dropped),
    ]
}

fn arb_tricky_string() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            Just('A'),
            Just('z'),
            Just(' '),
            Just(','),
            Just('"'),
            Just('\n'),
            Just('\r'),
            Just('é'),
            Just('—'),
        ],
        1..=24,
    )
    .prop_map(|chars| chars.into_iter().collect::<String>())
}

fn arb_title() -> impl Strategy<Value = Title> {
    (
        1_u64..=6,
        arb_title_kind(),
        arb_tricky_string(),
        prop::option::of("/[a-z0-9]{1,8}\\.jpg"),
        arb_title_status(),
        arb_opt_date(),
        prop::option::of("#[0-9A-F]{6}"),
    )
        .prop_map(
            |(tmdb_id, kind, name, poster_path, status, first_air_date, tint)| Title {
                tmdb_id,
                kind,
                name,
                poster_path,
                status,
                first_air_date,
                tint,
                details: Default::default(),
            },
        )
}

fn arb_episode_for(title_id: TitleId) -> impl Strategy<Value = Episode> {
    (
        0_u32..=3,
        1_u32..=8,
        arb_tricky_string(),
        arb_opt_date(),
        prop::option::of(20_u32..=90),
    )
        .prop_map(move |(season, number, name, air_date, runtime)| Episode {
            title_id,
            season,
            number,
            name,
            air_date,
            runtime,
            overview: None,
            still_path: None,
            episode_type: None,
            tmdb_rating_tenths: None,
            tmdb_vote_count: None,
            crew: Vec::new(),
            guest_stars: Vec::new(),
        })
}

fn arb_watched_for_tv(title_id: TitleId) -> impl Strategy<Value = WatchedEpisode> {
    (0_u32..=3, 1_u32..=8, arb_timestamp())
        .prop_map(move |(season, number, ts)| WatchedEpisode::episode(title_id, season, number, ts))
}

fn arb_settings() -> impl Strategy<Value = Settings> {
    (
        prop_oneof![
            Just(ThemePreference::System),
            Just(ThemePreference::Dark),
            Just(ThemePreference::Light),
        ],
        "[A-Z]{2}",
        any::<bool>(),
        prop_oneof![
            Just(RuntimeUnits::Minutes),
            Just(RuntimeUnits::HoursAndMinutes),
        ],
    )
        .prop_map(|(theme, region, quiet_mode, units)| Settings {
            theme,
            region,
            quiet_mode,
            units,
            ..Settings::default()
        })
}

#[derive(Debug, Clone)]
enum WatchOp {
    MarkEpisode {
        season: u32,
        number: u32,
        ts1: DateTime<Utc>,
        ts2: DateTime<Utc>,
    },
    RewatchEpisode {
        season: u32,
        number: u32,
        ts: DateTime<Utc>,
    },
    MarkMovie {
        tmdb_id: u64,
        ts1: DateTime<Utc>,
        ts2: DateTime<Utc>,
    },
    MarkSeason {
        season: u32,
        aired_as_of: Option<NaiveDate>,
        ts1: DateTime<Utc>,
        ts2: DateTime<Utc>,
    },
    MarkUpTo {
        season: u32,
        number: u32,
        ts1: DateTime<Utc>,
        ts2: DateTime<Utc>,
    },
    MarkShow {
        aired_as_of: Option<NaiveDate>,
        ts1: DateTime<Utc>,
        ts2: DateTime<Utc>,
    },
    UnmarkEpisode {
        season: u32,
        number: u32,
    },
    UnmarkMovie {
        tmdb_id: u64,
    },
    UnmarkSeason {
        season: u32,
    },
    UnmarkShow,
}

fn arb_watch_op() -> impl Strategy<Value = WatchOp> {
    prop_oneof![
        (0_u32..=3, 1_u32..=8, arb_timestamp(), arb_timestamp()).prop_map(
            |(season, number, ts1, ts2)| WatchOp::MarkEpisode {
                season,
                number,
                ts1,
                ts2,
            }
        ),
        (1_u32..=3, 1_u32..=8, arb_timestamp())
            .prop_map(|(season, number, ts)| { WatchOp::RewatchEpisode { season, number, ts } }),
        (1_u64..=3, arb_timestamp(), arb_timestamp())
            .prop_map(|(tmdb_id, ts1, ts2)| WatchOp::MarkMovie { tmdb_id, ts1, ts2 }),
        (1_u32..=3, arb_opt_date(), arb_timestamp(), arb_timestamp()).prop_map(
            |(season, aired_as_of, ts1, ts2)| WatchOp::MarkSeason {
                season,
                aired_as_of,
                ts1,
                ts2,
            }
        ),
        (0_u32..=3, 1_u32..=8, arb_timestamp(), arb_timestamp()).prop_map(
            |(season, number, ts1, ts2)| WatchOp::MarkUpTo {
                season,
                number,
                ts1,
                ts2,
            }
        ),
        (arb_opt_date(), arb_timestamp(), arb_timestamp()).prop_map(|(aired_as_of, ts1, ts2)| {
            WatchOp::MarkShow {
                aired_as_of,
                ts1,
                ts2,
            }
        }),
        (0_u32..=3, 1_u32..=8)
            .prop_map(|(season, number)| WatchOp::UnmarkEpisode { season, number }),
        (1_u64..=3).prop_map(|tmdb_id| WatchOp::UnmarkMovie { tmdb_id }),
        (0_u32..=3).prop_map(|season| WatchOp::UnmarkSeason { season }),
        Just(WatchOp::UnmarkShow),
    ]
}

async fn run_op(
    store: &MemoryStore,
    tv_id: TitleId,
    op: &WatchOp,
    second_call: bool,
) -> cue_core::WatchChangeSet {
    match op {
        WatchOp::MarkEpisode {
            season,
            number,
            ts1,
            ts2,
        } => {
            let ts = if second_call { *ts2 } else { *ts1 };
            mark_episode(
                store,
                EpisodeKey {
                    title_id: tv_id,
                    season: *season,
                    number: *number,
                },
                ts,
            )
            .await
            .unwrap()
        }
        WatchOp::RewatchEpisode { season, number, ts } => rewatch_episode(
            store,
            EpisodeKey {
                title_id: tv_id,
                season: *season,
                number: *number,
            },
            *ts,
        )
        .await
        .unwrap(),
        WatchOp::MarkMovie { tmdb_id, ts1, ts2 } => {
            let ts = if second_call { *ts2 } else { *ts1 };
            mark_movie(store, TitleId::movie(*tmdb_id), ts)
                .await
                .unwrap()
        }
        WatchOp::MarkSeason {
            season,
            aired_as_of,
            ts1,
            ts2,
        } => {
            let ts = if second_call { *ts2 } else { *ts1 };
            mark_season(store, tv_id, *season, *aired_as_of, ts)
                .await
                .unwrap()
        }
        WatchOp::MarkUpTo {
            season,
            number,
            ts1,
            ts2,
        } => {
            let ts = if second_call { *ts2 } else { *ts1 };
            mark_up_to(
                store,
                EpisodeKey {
                    title_id: tv_id,
                    season: *season,
                    number: *number,
                },
                ts,
            )
            .await
            .unwrap()
        }
        WatchOp::MarkShow {
            aired_as_of,
            ts1,
            ts2,
        } => {
            let ts = if second_call { *ts2 } else { *ts1 };
            mark_show(store, tv_id, *aired_as_of, ts).await.unwrap()
        }
        WatchOp::UnmarkEpisode { season, number } => unmark_episode(
            store,
            EpisodeKey {
                title_id: tv_id,
                season: *season,
                number: *number,
            },
        )
        .await
        .unwrap(),
        WatchOp::UnmarkMovie { tmdb_id } => {
            unmark_movie(store, TitleId::movie(*tmdb_id)).await.unwrap()
        }
        WatchOp::UnmarkSeason { season } => unmark_season(store, tv_id, *season).await.unwrap(),
        WatchOp::UnmarkShow => unmark_show(store, tv_id).await.unwrap(),
    }
}

proptest! {
    #[test]
    fn prop_watch_operations_are_idempotent(
        episodes in prop::collection::vec(arb_episode_for(TitleId::tv(1)), 0..=20),
        initial_watches in prop::collection::vec(arb_watched_for_tv(TitleId::tv(1)), 0..=15),
        op in arb_watch_op(),
    ) {
        let tv_id = TitleId::tv(1);
        let snap_ts = DateTime::from_timestamp(1_750_000_000, 0).unwrap();

        block_on(async {
            let store = MemoryStore::new();
            store.put_episodes(episodes).await.unwrap();
            for w in initial_watches {
                store.put_watched_episode(w).await.unwrap();
            }

            let _first = run_op(&store, tv_id, &op, false).await;
            let state_after_first = export_from_store(&store, snap_ts).await.unwrap();

            let second = run_op(&store, tv_id, &op, true).await;
            let state_after_second = export_from_store(&store, snap_ts).await.unwrap();

            prop_assert!(second.is_empty());
            prop_assert_eq!(state_after_second, state_after_first);
            Ok(())
        })?;
    }

    #[test]
    fn prop_undo_restores_exact_prior_state(
        episodes in prop::collection::vec(arb_episode_for(TitleId::tv(1)), 0..=20),
        initial_watches in prop::collection::vec(arb_watched_for_tv(TitleId::tv(1)), 0..=15),
        ops in prop::collection::vec(arb_watch_op(), 1..=10),
    ) {
        let tv_id = TitleId::tv(1);
        let snap_ts = DateTime::from_timestamp(1_750_000_000, 0).unwrap();

        block_on(async {
            let store = MemoryStore::new();
            store.put_episodes(episodes).await.unwrap();
            for w in initial_watches {
                store.put_watched_episode(w).await.unwrap();
            }

            let baseline = export_from_store(&store, snap_ts).await.unwrap();

            let mut changes = Vec::with_capacity(ops.len());
            for op in &ops {
                changes.push(run_op(&store, tv_id, op, false).await);
            }

            for change in changes.iter().rev() {
                undo_watch_change(&store, change).await.unwrap();
            }

            let restored = export_from_store(&store, snap_ts).await.unwrap();
            prop_assert_eq!(restored, baseline);
            Ok(())
        })?;
    }

    #[test]
    fn prop_export_and_import_round_trip_json_and_csv(
        titles in prop::collection::vec(arb_title(), 0..=8),
        episodes in prop::collection::vec(
            arb_title_id().prop_flat_map(|id| {
                let tv_id = TitleId::tv(id.tmdb_id);
                arb_episode_for(tv_id)
            }),
            0..=20,
        ),
        tracked in prop::collection::vec(
            (arb_title_id(), arb_tracking_state(), arb_timestamp(), prop::option::of(1_u8..=10), prop::option::of(arb_tricky_string())),
            0..=8,
        ),
        watches in prop::collection::vec(
            (arb_title_id(), 1_u32..=4, 1_u32..=10, arb_timestamp()),
            0..=20,
        ),
        settings in arb_settings(),
        exported_at in arb_timestamp(),
    ) {
        block_on(async {
            let src = MemoryStore::new();
            for t in titles {
                src.put_title(t).await.unwrap();
            }
            src.put_episodes(episodes).await.unwrap();
            for (title_id, state, added_at, rating, note) in tracked {
                src.put_tracked_title(TrackedTitle {
                    title_id,
                    state,
                    added_at,
                    rating,
                    note,
                })
                .await
                .unwrap();
            }
            for (title_id, season, number, ts) in watches {
                let record = match title_id.kind {
                    TitleKind::Tv => WatchedEpisode::episode(title_id, season, number, ts),
                    TitleKind::Movie => WatchedEpisode::movie(title_id, ts),
                };
                src.put_watched_episode(record).await.unwrap();
            }
            src.put_settings(settings).await.unwrap();

            let expected = export_from_store(&src, exported_at).await.unwrap();
            let json = export_store_to_json(&src, exported_at).await.unwrap();

            let json_dst = MemoryStore::new();
            import_json_into_store(&json_dst, &json, ImportMode::MergeKeepExisting)
                .await
                .unwrap();
            let actual_json = export_from_store(&json_dst, exported_at).await.unwrap();
            prop_assert_eq!(actual_json, expected);

            let csv = export_store_to_csv(&src).await.unwrap();
            let csv_dst = MemoryStore::new();
            import_csv_into_store(&csv_dst, &csv).await.unwrap();
            prop_assert_eq!(
                csv_dst.list_watched_episodes(None).await.unwrap(),
                src.list_watched_episodes(None).await.unwrap()
            );
            Ok(())
        })?;
    }

    #[test]
    fn prop_up_next_never_returns_watched_special_or_unaired_episode(
        title in arb_title(),
        state in arb_tracking_state(),
        added_at in arb_timestamp(),
        raw_episodes in prop::collection::vec(
            (0_u32..=4, 1_u32..=10, arb_opt_date()),
            0..=25,
        ),
        raw_watches in prop::collection::vec(
            (0_u32..=4, 0_u32..=10, arb_timestamp()),
            0..=20,
        ),
        today in arb_date(),
    ) {
        let title_id = title.id();
        let tracked = TrackedTitle {
            title_id,
            state,
            added_at,
            rating: None,
            note: None,
        };
        let episodes: Vec<Episode> = raw_episodes
            .into_iter()
            .map(|(season, number, air_date)| Episode {
                title_id,
                season,
                number,
                name: format!("S{season:02}E{number:02}"),
                air_date,
                runtime: Some(42),
                overview: None,
                still_path: None,
                episode_type: None,
                tmdb_rating_tenths: None,
                tmdb_vote_count: None,
                crew: Vec::new(),
                guest_stars: Vec::new(),
            })
            .collect();
        let watched: Vec<WatchedEpisode> = raw_watches
            .into_iter()
            .map(|(season, number, ts)| {
                if title.kind == TitleKind::Movie {
                    WatchedEpisode::movie(title_id, ts)
                } else {
                    WatchedEpisode::episode(title_id, season, number, ts)
                }
            })
            .collect();

        let watched_set: BTreeSet<(u32, u32)> = watched
            .iter()
            .filter(|w| w.title_id == title_id && w.season > 0)
            .map(|w| (w.season, w.number))
            .collect();

        let result = evaluate_title_up_next(&title, &tracked, &episodes, &watched, today);

        if state != TrackingState::Watching {
            prop_assert_eq!(result, TitleUpNext::NotWatching { title_id });
        } else {
            match result {
                TitleUpNext::NextEpisode { episode, .. } => {
                    prop_assert_eq!(title.kind, TitleKind::Tv);
                    prop_assert!(!episode.is_special());
                    prop_assert!(has_aired(episode.air_date, today));
                    prop_assert!(!watched_set.contains(&(episode.season, episode.number)));

                    // Every earlier aired non-special episode must already be watched.
                    for ep in &episodes {
                        if !ep.is_special()
                            && has_aired(ep.air_date, today)
                            && (ep.season, ep.number) < (episode.season, episode.number)
                        {
                            prop_assert!(watched_set.contains(&(ep.season, ep.number)));
                        }
                    }
                }
                TitleUpNext::NextMovie { title_id: out_id } => {
                    prop_assert_eq!(out_id, title_id);
                    prop_assert_eq!(title.kind, TitleKind::Movie);
                    prop_assert!(has_aired(title.first_air_date, today));
                    prop_assert!(watched.iter().all(|w| w.title_id != title_id));
                }
                TitleUpNext::CaughtUp { next_air_date, .. } => {
                    if let Some(next_date) = next_air_date {
                        prop_assert!(next_date > today);
                    }
                }
                TitleUpNext::Completed { .. } => {
                    if title.kind == TitleKind::Movie {
                        prop_assert!(watched.iter().any(|w| w.title_id == title_id));
                    } else {
                        prop_assert!(title.status.is_ended());
                    }
                }
                TitleUpNext::NotWatching { .. } => {
                    prop_assert!(false, "Watching title must not evaluate to NotWatching");
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
enum SyncDeviceOp {
    PutTracked {
        id: TitleId,
        state: TrackingState,
        rating: Option<u8>,
        ts_ms: i64,
    },
    DeleteTracked {
        id: TitleId,
        ts_ms: i64,
    },
    WatchEpisode {
        title_id: TitleId,
        season: u32,
        number: u32,
        ts_ms: i64,
    },
    UnwatchLatest {
        title_id: TitleId,
        ts_ms: i64,
    },
    SetSettings {
        quiet_mode: bool,
        region_idx: usize,
        ts_ms: i64,
    },
}

fn arb_sync_op() -> impl Strategy<Value = SyncDeviceOp> {
    prop_oneof![
        (
            arb_title_id(),
            arb_tracking_state(),
            prop::option::of(1_u8..=5),
            1_700_000_000_000_i64..1_800_000_000_000_i64
        )
            .prop_map(|(id, state, rating, ts_ms)| SyncDeviceOp::PutTracked {
                id,
                state,
                rating,
                ts_ms
            }),
        (arb_title_id(), 1_700_000_000_000_i64..1_800_000_000_000_i64)
            .prop_map(|(id, ts_ms)| SyncDeviceOp::DeleteTracked { id, ts_ms }),
        (
            1_u64..=3,
            1_u32..=2,
            1_u32..=4,
            1_700_000_000_000_i64..1_800_000_000_000_i64
        )
            .prop_map(
                |(tmdb_id, season, number, ts_ms)| SyncDeviceOp::WatchEpisode {
                    title_id: TitleId::tv(tmdb_id),
                    season,
                    number,
                    ts_ms,
                }
            ),
        (1_u64..=3, 1_700_000_000_000_i64..1_800_000_000_000_i64).prop_map(|(tmdb_id, ts_ms)| {
            SyncDeviceOp::UnwatchLatest {
                title_id: TitleId::tv(tmdb_id),
                ts_ms,
            }
        }),
        (
            any::<bool>(),
            0_usize..4,
            1_700_000_000_000_i64..1_800_000_000_000_i64
        )
            .prop_map(
                |(quiet_mode, region_idx, ts_ms)| SyncDeviceOp::SetSettings {
                    quiet_mode,
                    region_idx,
                    ts_ms
                }
            ),
    ]
}

async fn apply_sync_op(
    store: &MemoryStore,
    state: &mut SyncState,
    device_id: &str,
    op: &SyncDeviceOp,
) {
    match op {
        SyncDeviceOp::PutTracked {
            id,
            state: st,
            rating,
            ts_ms,
        } => {
            let dt = DateTime::from_timestamp_millis(*ts_ms).unwrap();
            store
                .put_tracked_title(TrackedTitle {
                    title_id: *id,
                    state: *st,
                    added_at: dt,
                    rating: *rating,
                    note: None,
                })
                .await
                .unwrap();
            let _ = diff_store_into_outbox(store, state, device_id, *ts_ms)
                .await
                .unwrap();
        }
        SyncDeviceOp::DeleteTracked { id, ts_ms } => {
            let _ = store.delete_tracked_title(*id).await.unwrap();
            let _ = diff_store_into_outbox(store, state, device_id, *ts_ms)
                .await
                .unwrap();
        }
        SyncDeviceOp::WatchEpisode {
            title_id,
            season,
            number,
            ts_ms,
        } => {
            let dt = DateTime::from_timestamp_millis((*ts_ms / 1_000) * 1_000).unwrap();
            let _ = mark_episode(
                store,
                EpisodeKey {
                    title_id: *title_id,
                    season: *season,
                    number: *number,
                },
                dt,
            )
            .await
            .unwrap();
            let _ = diff_store_into_outbox(store, state, device_id, *ts_ms)
                .await
                .unwrap();
        }
        SyncDeviceOp::UnwatchLatest { title_id, ts_ms } => {
            let watched = store.list_watched_episodes(Some(*title_id)).await.unwrap();
            if let Some(first) = watched.first() {
                let key = EpisodeKey {
                    title_id: first.title_id,
                    season: first.season,
                    number: first.number,
                };
                let _ = store
                    .delete_watched_episode(key, first.watched_at)
                    .await
                    .unwrap();
                let _ = diff_store_into_outbox(store, state, device_id, *ts_ms)
                    .await
                    .unwrap();
            }
        }
        SyncDeviceOp::SetSettings {
            quiet_mode,
            region_idx,
            ts_ms,
        } => {
            let regions = ["US", "GB", "CA", "JP"];
            let mut s = store.get_settings().await.unwrap();
            s.quiet_mode = *quiet_mode;
            s.region = regions[*region_idx % regions.len()].to_string();
            store.put_settings(s).await.unwrap();
            let _ = diff_store_into_outbox(store, state, device_id, *ts_ms)
                .await
                .unwrap();
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_two_simulated_devices_always_converge_regardless_of_order(
        ops_a in prop::collection::vec(arb_sync_op(), 1..15),
        ops_b in prop::collection::vec(arb_sync_op(), 1..15),
        shuffle_seed_a in prop::collection::vec(any::<usize>(), 1..30),
        shuffle_seed_b in prop::collection::vec(any::<usize>(), 1..30),
    ) {
        block_on(async {
            let creds = create_sync_credentials("Device A").unwrap();
            let key = derive_record_key(&creds.group_root_secret_b64, &creds.sync_id).unwrap();

            let store_a = MemoryStore::new();
            let store_b = MemoryStore::new();
            let mut state_a = SyncState::default();
            let mut state_b = SyncState::default();

            for op in &ops_a {
                apply_sync_op(&store_a, &mut state_a, "device_a", op).await;
            }
            for op in &ops_b {
                apply_sync_op(&store_b, &mut state_b, "device_b", op).await;
            }

            // Encrypt every pending record on the wire as an untrusted relay would receive it.
            let mut wire_from_a: Vec<_> = state_a
                .outbox
                .take_batch(500)
                .into_iter()
                .map(|env| encrypt_record(&creds.sync_id, &key, &env).unwrap())
                .collect();
            let mut wire_from_b: Vec<_> = state_b
                .outbox
                .take_batch(500)
                .into_iter()
                .map(|env| encrypt_record(&creds.sync_id, &key, &env).unwrap())
                .collect();

            // Deterministically permute and duplicate delivery orders independently for A and B.
            for (idx, &swap_raw) in shuffle_seed_a.iter().enumerate() {
                if !wire_from_a.is_empty() {
                    let i = idx % wire_from_a.len();
                    let j = swap_raw % wire_from_a.len();
                    wire_from_a.swap(i, j);
                }
            }
            for (idx, &swap_raw) in shuffle_seed_b.iter().enumerate() {
                if !wire_from_b.is_empty() {
                    let i = idx % wire_from_b.len();
                    let j = swap_raw % wire_from_b.len();
                    wire_from_b.swap(i, j);
                }
            }

            let dec_b_for_a: Vec<_> = wire_from_b
                .iter()
                .map(|enc| decrypt_record(&creds.sync_id, &key, enc).unwrap())
                .collect();
            let mut dec_a_for_b: Vec<_> = wire_from_a
                .iter()
                .map(|enc| decrypt_record(&creds.sync_id, &key, enc).unwrap())
                .collect();
            // Duplicate delivery must remain idempotent.
            if let Some(first) = dec_a_for_b.first().cloned() {
                dec_a_for_b.push(first);
            }

            merge_envelopes_into_store(&store_a, &mut state_a, &dec_b_for_a)
                .await
                .unwrap();
            merge_envelopes_into_store(&store_b, &mut state_b, &dec_a_for_b)
                .await
                .unwrap();

            let final_a = collect_store_payloads(&store_a).await.unwrap();
            let final_b = collect_store_payloads(&store_b).await.unwrap();
            prop_assert_eq!(final_a, final_b);
            Ok(())
        })?;
    }
}
