//! Core domain types, storage abstraction, Up Next logic, watch operations, progress calculation, and export/import for Cue.

pub mod model;
pub mod store;
pub mod up_next;
pub mod watch;

pub use model::*;
pub use store::{MemoryStore, Store, StoreError, StoreResult};
pub use up_next::{
    TitleUpNext, UpNextSummary, compute_up_next_from_store, evaluate_title_up_next, has_aired,
    local_date,
};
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
