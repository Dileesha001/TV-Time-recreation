//! Cross-platform clock helpers that work in `wasm32` browsers and native tests.

use chrono::{DateTime, NaiveDate, Utc};

/// Returns the current UTC timestamp without requiring `chrono`'s `clock` feature.
pub fn now_utc() -> DateTime<Utc> {
    #[cfg(target_arch = "wasm32")]
    {
        let ms = js_sys::Date::now();
        let secs = (ms / 1_000.0).floor() as i64;
        let nanos = ((ms % 1_000.0).max(0.0) * 1_000_000.0) as u32;
        DateTime::from_timestamp(secs, nanos).unwrap_or(DateTime::<Utc>::UNIX_EPOCH)
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        let duration = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        DateTime::from_timestamp(duration.as_secs() as i64, duration.subsec_nanos())
            .unwrap_or(DateTime::<Utc>::UNIX_EPOCH)
    }
}

/// Returns the user's current local calendar date.
pub fn local_today() -> NaiveDate {
    let now = now_utc();

    #[cfg(target_arch = "wasm32")]
    {
        let js_offset_mins = js_sys::Date::new_0().get_timezone_offset() as i32;
        match cue_core::time::offset_from_js_timezone_offset(js_offset_mins) {
            Some(offset) => cue_core::time::local_date(now, offset),
            None => now.date_naive(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        now.date_naive()
    }
}
