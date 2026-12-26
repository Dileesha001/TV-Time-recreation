//! Browser file download helpers and backup naming for JSON/CSV export and import.

use chrono::NaiveDate;

/// Builds the dated JSON backup filename (`cue-backup-YYYY-MM-DD.json`).
pub fn json_backup_filename(date: NaiveDate) -> String {
    format!("cue-backup-{date}.json")
}

/// Builds the dated CSV watch-history filename (`cue-history-YYYY-MM-DD.csv`).
pub fn csv_backup_filename(date: NaiveDate) -> String {
    format!("cue-history-{date}.csv")
}

/// Triggers a client-side file download in the browser.
pub fn trigger_download(filename: &str, mime: &str, content: &str) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::{JsCast, JsValue};
        use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, Url};

        let parts = js_sys::Array::new();
        parts.push(&JsValue::from_str(content));

        let opts = BlobPropertyBag::new();
        opts.set_type(mime);

        let blob = Blob::new_with_str_sequence_and_options(&parts, &opts)
            .map_err(|_| "Could not create export file.".to_string())?;
        let object_url = Url::create_object_url_with_blob(&blob)
            .map_err(|_| "Could not prepare download link.".to_string())?;

        let window = web_sys::window().ok_or_else(|| "Browser window unavailable.".to_string())?;
        let document = window
            .document()
            .ok_or_else(|| "Browser document unavailable.".to_string())?;
        let anchor: HtmlAnchorElement = document
            .create_element("a")
            .map_err(|_| "Could not create download element.".to_string())?
            .dyn_into()
            .map_err(|_| "Invalid download link element.".to_string())?;

        anchor.set_href(&object_url);
        anchor.set_download(filename);
        if let Some(body) = document.body() {
            let _ = body.append_child(&anchor);
            anchor.click();
            let _ = body.remove_child(&anchor);
        } else {
            anchor.click();
        }
        // Defer revocation briefly so Safari/iOS/Firefox finish starting the download.
        let url_to_revoke = object_url.clone();
        let revoke_cb = wasm_bindgen::closure::Closure::once_into_js(move || {
            let _ = Url::revoke_object_url(&url_to_revoke);
        });
        if window
            .set_timeout_with_callback_and_timeout_and_arguments_0(revoke_cb.unchecked_ref(), 1500)
            .is_err()
        {
            let _ = Url::revoke_object_url(&object_url);
        }
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (filename, mime, content);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, NaiveDate, Utc};
    use futures_executor::block_on;

    use cue_core::{
        Episode, ImportMode, RuntimeUnits, Settings, Store, ThemePreference, Title, TitleId,
        TitleKind, TitleStatus, TrackedTitle, TrackingState, WatchedEpisode, export_store_to_json,
        import_json_into_store, parse_export_json, preview_import,
    };

    use super::*;
    use crate::storage::codec::{KeyedStore, SimKvDb};

    fn ts(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(secs, 0).expect("valid ts")
    }

    #[test]
    fn formats_dated_backup_filenames() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 15).expect("valid date");
        assert_eq!(json_backup_filename(d), "cue-backup-2026-12-15.json");
        assert_eq!(csv_backup_filename(d), "cue-history-2026-12-15.csv");
    }

    #[test]
    fn export_wipe_preview_and_import_restores_all_entities() {
        block_on(async {
            let store = KeyedStore::new(SimKvDb::new());
            let show_id = TitleId::tv(95396);

            let title = Title {
                tmdb_id: 95396,
                kind: TitleKind::Tv,
                name: "Severance".to_string(),
                poster_path: Some("/p1.jpg".to_string()),
                status: TitleStatus::ReturningSeries,
                first_air_date: NaiveDate::from_ymd_opt(2022, 2, 18),
                tint: Some("#1D3A57".to_string()),
                details: Default::default(),
            };
            let ep1 = Episode {
                title_id: show_id,
                season: 1,
                number: 1,
                name: "Good News About Hell".to_string(),
                air_date: NaiveDate::from_ymd_opt(2022, 2, 18),
                runtime: Some(57),
                overview: None,
                still_path: None,
                episode_type: None,
                tmdb_rating_tenths: None,
                tmdb_vote_count: None,
                crew: Vec::new(),
                guest_stars: Vec::new(),
            };
            let tracked = TrackedTitle {
                title_id: show_id,
                state: TrackingState::Watching,
                added_at: ts(1_700_000_000),
                rating: None,
                note: None,
            };
            let watched = WatchedEpisode::episode(show_id, 1, 1, ts(1_700_000_100));
            let settings = Settings {
                theme: ThemePreference::Light,
                region: "GB".to_string(),
                quiet_mode: true,
                units: RuntimeUnits::HoursAndMinutes,
                ..Settings::default()
            };

            store.put_title(title.clone()).await.unwrap();
            store.put_episode(ep1.clone()).await.unwrap();
            store.put_tracked_title(tracked.clone()).await.unwrap();
            store.put_watched_episode(watched.clone()).await.unwrap();
            store.put_settings(settings.clone()).await.unwrap();

            let exported_json = export_store_to_json(&store, ts(1_750_000_000))
                .await
                .expect("export JSON");

            // Wipe everything.
            store.clear_all().await.unwrap();
            assert!(store.list_titles().await.unwrap().is_empty());
            assert!(store.list_tracked_titles().await.unwrap().is_empty());
            assert!(store.list_watched_episodes(None).await.unwrap().is_empty());

            // Preview against wiped store.
            let parsed = parse_export_json(&exported_json).expect("parse export");
            let preview = preview_import(&store, &parsed, ImportMode::MergeKeepExisting)
                .await
                .expect("preview import");
            assert_eq!(preview.titles_added, 1);
            assert_eq!(preview.titles_skipped, 0);
            assert_eq!(preview.episodes_added, 1);
            assert_eq!(preview.tracked_added, 1);
            assert_eq!(preview.watched_added, 1);

            // Import and verify identical restoration.
            let report =
                import_json_into_store(&store, &exported_json, ImportMode::MergeKeepExisting)
                    .await
                    .expect("import JSON");
            assert_eq!(report, preview);
            assert_eq!(store.list_titles().await.unwrap(), vec![title]);
            assert_eq!(store.list_episodes(show_id).await.unwrap(), vec![ep1]);
            assert_eq!(store.list_tracked_titles().await.unwrap(), vec![tracked]);
            assert_eq!(
                store.list_watched_episodes(None).await.unwrap(),
                vec![watched]
            );
            assert_eq!(store.get_settings().await.unwrap(), settings);
        });
    }
}
