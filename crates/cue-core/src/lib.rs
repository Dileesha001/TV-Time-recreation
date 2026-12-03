//! Core domain types, Up Next logic, progress calculation, and export/import for Cue.

pub mod model;

pub use model::*;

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
