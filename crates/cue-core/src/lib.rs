//! Core domain types, storage abstraction, Up Next logic, watch operations, progress calculation,
//! date/time helpers, and export/import for Cue.

pub mod export;
pub mod model;
pub mod progress;
pub mod store;
pub mod time;
pub mod up_next;
pub mod watch;

pub use export::{
    CUE_EXPORT_FORMAT, CUE_EXPORT_VERSION, CsvWatchRow, CueExport, ExportError, ImportMode,
    ImportReport, export_from_store, export_store_to_csv, export_store_to_json, export_to_csv,
    export_to_json, import_csv_into_store, import_into_store, import_json_into_store, parse_csv,
    parse_export_json, preview_import,
};
pub use model::*;
pub use progress::{
    Progress, SeasonProgress, calculate_all_seasons_progress, calculate_season_progress,
    calculate_show_progress, calculate_title_progress, get_title_progress,
};
pub use store::{MemoryStore, Store, StoreError, StoreResult};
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
