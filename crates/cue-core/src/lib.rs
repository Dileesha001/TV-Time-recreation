//! Core domain types, storage abstraction, Up Next logic, watch operations, progress calculation,
//! date/time helpers, and export/import for Cue.

pub mod calendar;
pub mod export;
pub mod importers;
pub mod lists;
pub mod model;
pub mod progress;
pub mod refresh;
pub mod stats;
pub mod store;
pub mod sync;
pub mod time;
pub mod up_next;
pub mod watch;

pub use calendar::{
    CalendarDay, CalendarEntry, build_calendar_week, collect_upcoming_entries, generate_ics,
    week_start_monday,
};
pub use export::{
    CUE_EXPORT_FORMAT, CUE_EXPORT_VERSION, CsvWatchRow, CueExport, ExportError, ImportMode,
    ImportReport, export_from_store, export_store_to_csv, export_store_to_json, export_to_csv,
    export_to_json, import_csv_into_store, import_into_store, import_json_into_store, parse_csv,
    parse_export_json, preview_import,
};
pub use importers::{
    ConflictPolicy, ExternalIdSource, ExternalIds, ExternalImportReport, ExternalLookupKey,
    GenericCsvImporter, ImportConflict, ImportInput, ImportedTitleRecord, ImportedWatch, Importer,
    ImporterError, LetterboxdImporter, MAX_RESOLVE_BATCH_SIZE, MatchSource, MatchedImportItem,
    ParsedImportBatch, RESOLVE_BATCH_SPACING_MS, ResolvePlan, ResolvedTitleMatch, SkippedSourceRow,
    TitleMatchOutcome, TraktImporter, TvTimeImporter, UnmatchedImportItem, apply_external_import,
    builtin_importers, dry_run_import, evaluate_title_year_candidates, match_against_local_store,
    normalize_title_for_match, parse_with_auto_detect, plan_resolution,
};
pub use lists::{
    CUE_LIST_FORMAT, CUE_LIST_VERSION, CustomListShare, add_title_to_list, create_custom_list,
    export_custom_list_json, move_list_item, parse_custom_list_json, remove_title_from_list,
    rename_custom_list,
};
pub use model::*;
pub use progress::{
    Progress, SeasonProgress, calculate_all_seasons_progress, calculate_season_progress,
    calculate_show_progress, calculate_title_progress, get_title_progress,
    should_show_season_rating_prompt,
};
pub use refresh::{RefreshConfig, plan_watching_refresh};
pub use stats::{GenreStat, WatchStats, YearlyRecap, compute_watch_stats, format_watch_duration};
pub use store::{MemoryStore, Store, StoreError, StoreResult};
pub use sync::{
    DEFAULT_SYNC_DEBOUNCE_MS, DEFAULT_SYNC_MIN_FOCUS_INTERVAL_MS, DEFAULT_SYNC_RETRY_BASE_MS,
    DEFAULT_SYNC_RETRY_MAX_MS, EncryptedSyncRecord, MAX_PULL_LIMIT, MAX_PUSH_BATCH,
    MAX_SYNC_DEVICES, MAX_SYNC_GROUP_BYTES, MAX_SYNC_RECORD_BYTES, MergeSummary, PairingPayload,
    RecordVersion, SYNC_PROTOCOL_VERSION, SyncCredentials, SyncDeviceInfo, SyncError, SyncOutbox,
    SyncPayload, SyncRecordEnvelope, SyncScheduleConfig, SyncSchedulerState, SyncState,
    TOMBSTONE_RETENTION_MS, WrappedPairingRendezvous, collect_store_payloads,
    collect_synced_title_ids, create_sync_credentials, decrypt_record, derive_record_key,
    diff_store_into_outbox, encrypt_record, generate_pairing_code, generate_random_hex,
    hash_token_hex, merge_envelopes_into_store, unwrap_pairing_payload, wrap_pairing_payload,
};
pub use time::{
    days_until_air_date, has_aired, is_airing_today, local_date, local_date_from_utc_minutes,
    offset_from_js_timezone_offset, offset_from_utc_minutes, parse_air_date,
};
pub use up_next::{TitleUpNext, UpNextSummary, compute_up_next_from_store, evaluate_title_up_next};
pub use watch::{
    WatchChangeSet, mark_episode, mark_movie, mark_season, mark_show, mark_up_to, rewatch_episode,
    undo_watch_change, unmark_episode, unmark_movie, unmark_season, unmark_show,
};

/// Returns the crate name for smoke testing.
pub fn crate_name() -> &'static str {
    "cue-core"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_test() {
        assert_eq!(crate_name(), "cue-core");
    }
}
