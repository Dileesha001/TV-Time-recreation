//! Core domain types, storage abstraction, Up Next logic, progress calculation, and export/import for Cue.

pub mod model;
pub mod store;

pub use model::*;
pub use store::{MemoryStore, Store, StoreError, StoreResult};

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
