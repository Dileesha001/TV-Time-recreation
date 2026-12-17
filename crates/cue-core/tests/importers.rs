//! Integration tests for TV Time, Generic CSV, Trakt, and Letterboxd importers.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate};
use futures_executor::block_on;

use cue_core::{
    ConflictPolicy, ImportInput, Importer, MatchSource, MemoryStore, ResolvedTitleMatch, Store,
    Title, TitleDetails, TitleKind, TitleStatus, TrackingState, TraktImporter, TvTimeImporter,
    apply_external_import, dry_run_import, parse_with_auto_detect,
};

fn mk_title(kind: TitleKind, tmdb_id: u64, name: &str, year: i32, imdb_id: Option<&str>) -> Title {
    Title {
        tmdb_id,
        kind,
        name: name.to_string(),
        poster_path: None,
        status: TitleStatus::Ended,
        first_air_date: NaiveDate::from_ymd_opt(year, 1, 1),
        tint: None,
        details: TitleDetails {
            imdb_id: imdb_id.map(str::to_string),
            ..Default::default()
        },
    }
}

#[test]
fn tvtime_tracking_v2_sample_parses_statuses_watches_and_skipped_rows() {
    let content = include_str!("fixtures/tvtime_tracking_v2_sample.csv");
    let batch = parse_with_auto_detect(&ImportInput {
        filename: "tracking-prod-records-v2.csv",
        content,
    })
    .expect("auto detect tvtime v2");

    assert_eq!(batch.source_id, "tvtime");
    assert_eq!(batch.skipped_rows.len(), 1); // watch-episode-4 incomplete

    let bb = batch
        .records
        .iter()
        .find(|r| r.external_ids.tvdb_id == Some(81189))
        .expect("breaking bad record");
    assert_eq!(bb.status, Some(TrackingState::Watching));
    assert_eq!(bb.watched.len(), 2);
    assert_eq!(bb.watched[0].watched_at.timestamp(), 1_700_000_100);

    let sev = batch
        .records
        .iter()
        .find(|r| r.external_ids.tvdb_id == Some(371572))
        .expect("severance scientific notation id");
    assert_eq!(sev.status, Some(TrackingState::Planned));

    let ghost = batch
        .records
        .iter()
        .find(|r| r.external_ids.tvdb_id == Some(999001))
        .expect("go-map parsed row");
    assert_eq!(ghost.watched.len(), 1);

    let arrival = batch
        .records
        .iter()
        .find(|r| r.title == "Arrival")
        .expect("movie watch row");
    assert_eq!(arrival.kind, Some(TitleKind::Movie));
    assert_eq!(arrival.watched.len(), 1);
}

#[test]
fn tvtime_seen_episode_sample_parses_specials_rewatches_and_unmatched_report() {
    let content = include_str!("fixtures/tvtime_seen_episode_sample.csv");
    let importer = TvTimeImporter;
    let input = ImportInput {
        filename: "seen_episode.csv",
        content,
    };
    assert!(importer.detect(&input));
    let batch = importer.parse(&input).expect("parse seen_episode");
    assert_eq!(batch.skipped_rows.len(), 1); // not-a-date row

    let bb = batch
        .records
        .iter()
        .find(|r| r.external_ids.tvdb_id == Some(81189))
        .expect("breaking bad");
    // Includes 1 special (season 0) + 2 distinct timestamps for S01E01 rewatch.
    assert_eq!(bb.watched.len(), 3);
    assert!(bb.watched.iter().any(|w| w.season == 0 && w.episode == 1));

    let mut resolutions = BTreeMap::new();
    let bb_title = mk_title(TitleKind::Tv, 1396, "Breaking Bad", 2008, Some("tt0903747"));
    resolutions.insert(
        bb.source_key.clone(),
        ResolvedTitleMatch {
            title: bb_title.clone(),
            matched_via: MatchSource::TvdbId,
        },
    );

    block_on(async {
        let store = MemoryStore::new();
        let dry = dry_run_import(
            &store,
            &batch,
            &resolutions,
            &BTreeMap::new(),
            &BTreeMap::new(),
            ConflictPolicy::KeepExisting,
        )
        .await
        .expect("dry run");

        assert_eq!(dry.matched.len(), 1);
        assert_eq!(dry.unmatched.len(), 1); // "Show, With Comma" unresolved
        assert_eq!(dry.skipped.len(), 1);
        assert_eq!(dry.watches_to_add, 3);

        let now = DateTime::from_timestamp(1_700_000_999, 0).expect("ts");
        apply_external_import(
            &store,
            &batch,
            &resolutions,
            ConflictPolicy::KeepExisting,
            now,
        )
        .await
        .expect("apply");
        assert_eq!(
            store
                .list_watched_episodes(Some(bb_title.id()))
                .await
                .unwrap()
                .len(),
            3
        );
    });
}

#[test]
fn generic_csv_importer_parses_sample_and_applies_to_store() {
    let content = include_str!("fixtures/generic_watch_history.csv");
    let batch = parse_with_auto_detect(&ImportInput {
        filename: "watch_history.csv",
        content,
    })
    .expect("auto detect generic csv");

    assert_eq!(batch.source_id, "generic_csv");
    assert_eq!(batch.records.len(), 2); // Severance + Arrival
    assert_eq!(batch.skipped_rows.len(), 1); // invalid-date row

    let sev = batch
        .records
        .iter()
        .find(|r| r.title == "Severance")
        .expect("severance");
    assert_eq!(sev.watched.len(), 2);
    assert_eq!(sev.rating, Some(5));
    assert_eq!(sev.note.as_deref(), Some("Uncanny premiere"));

    block_on(async {
        let store = MemoryStore::new();
        let sev_title = mk_title(TitleKind::Tv, 95396, "Severance", 2022, Some("tt11280740"));
        let arr_title = mk_title(TitleKind::Movie, 329865, "Arrival", 2016, Some("tt2543164"));
        store.put_title(sev_title.clone()).await.unwrap();
        store.put_title(arr_title.clone()).await.unwrap();

        let now = DateTime::from_timestamp(1_700_000_999, 0).expect("ts");
        let report = apply_external_import(
            &store,
            &batch,
            &BTreeMap::new(),
            ConflictPolicy::KeepExisting,
            now,
        )
        .await
        .expect("apply generic csv");

        assert_eq!(report.matched.len(), 2);
        assert_eq!(report.watches_to_add, 3);
        assert_eq!(
            store
                .list_watched_episodes(Some(arr_title.id()))
                .await
                .unwrap()
                .len(),
            1
        );
    });
}

#[test]
fn trakt_export_sample_parses_shows_movies_watchlist_and_ratings() {
    let content = include_str!("fixtures/trakt_export_sample.json");
    let importer = TraktImporter;
    let input = ImportInput {
        filename: "trakt_export.json",
        content,
    };
    assert!(importer.detect(&input));
    let batch = parse_with_auto_detect(&input).expect("auto detect trakt");

    assert_eq!(batch.source_id, "trakt");
    assert_eq!(batch.records.len(), 3); // Breaking Bad, Arrival, Dark

    let bb = batch
        .records
        .iter()
        .find(|r| r.external_ids.tmdb_id == Some(1396))
        .expect("bb");
    assert_eq!(bb.watched.len(), 2);
    assert_eq!(bb.status, Some(TrackingState::Watching));

    let arrival = batch
        .records
        .iter()
        .find(|r| r.external_ids.tmdb_id == Some(329865))
        .expect("arrival");
    assert_eq!(arrival.kind, Some(TitleKind::Movie));
    assert_eq!(arrival.watched.len(), 1);
    assert_eq!(arrival.rating, Some(5)); // Trakt 9/10 -> 5/5

    let dark = batch
        .records
        .iter()
        .find(|r| r.external_ids.tmdb_id == Some(70523))
        .expect("dark");
    assert_eq!(dark.status, Some(TrackingState::Planned));
}

#[test]
fn letterboxd_diary_and_watchlist_samples_parse_movies_ratings_and_plans() {
    let diary = parse_with_auto_detect(&ImportInput {
        filename: "diary.csv",
        content: include_str!("fixtures/letterboxd_diary_sample.csv"),
    })
    .expect("auto detect letterboxd diary");
    assert_eq!(diary.source_id, "letterboxd");
    assert_eq!(diary.records.len(), 2);
    assert_eq!(diary.skipped_rows.len(), 1);

    let parasite = diary
        .records
        .iter()
        .find(|r| r.title == "Parasite")
        .expect("parasite");
    assert_eq!(parasite.kind, Some(TitleKind::Movie));
    assert_eq!(parasite.year, Some(2019));
    assert_eq!(parasite.watched.len(), 1);
    assert_eq!(parasite.note.as_deref(), Some("Brilliant"));

    let watchlist = parse_with_auto_detect(&ImportInput {
        filename: "watchlist.csv",
        content: include_str!("fixtures/letterboxd_watchlist_sample.csv"),
    })
    .expect("auto detect letterboxd watchlist");
    assert_eq!(watchlist.source_id, "letterboxd");
    assert_eq!(watchlist.records.len(), 2);
    assert!(
        watchlist
            .records
            .iter()
            .all(|r| r.status == Some(TrackingState::Planned) && r.watched.is_empty())
    );
}
