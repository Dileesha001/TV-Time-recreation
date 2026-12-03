//! Cloudflare Worker caching proxy for TMDB API.

/// Returns the crate name for smoke testing.
pub fn crate_name() -> &'static str {
    "cue-api"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_test() {
        assert_eq!(crate_name(), "cue-api");
    }
}
