//! Core domain types, storage abstraction, Up Next logic, progress calculation, and export/import for Cue.

pub mod model;
pub mod store;
pub mod up_next;

pub use model::*;
pub use store::{MemoryStore, Store, StoreError, StoreResult};
pub use up_next::{
    TitleUpNext, UpNextSummary, compute_up_next_from_store, evaluate_title_up_next, has_aired,
    local_date,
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
