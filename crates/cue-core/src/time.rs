//! Cross-platform (WASM + native) date and time helpers for Cue.
//!
//! Cue standardizes on `chrono` (`NaiveDate`, `DateTime<Utc>`, `FixedOffset`) without OS-specific
//! timezone dependencies so identical logic runs in WebAssembly, Cloudflare Workers, and native tests.

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};

/// Converts a UTC instant into the user's local calendar date for `offset`.
pub fn local_date(now_utc: DateTime<Utc>, offset: FixedOffset) -> NaiveDate {
    now_utc.with_timezone(&offset).date_naive()
}

/// Builds a [`FixedOffset`] from signed minutes east of UTC (e.g. `+330` for `UTC+05:30`,
/// `-300` for `UTC-05:00`). Returns `None` if out of chrono's valid offset range.
pub fn offset_from_utc_minutes(east_minutes: i32) -> Option<FixedOffset> {
    let secs = east_minutes.checked_mul(60)?;
    FixedOffset::east_opt(secs)
}

/// Builds a [`FixedOffset`] from JavaScript's `Date.prototype.getTimezoneOffset()` return value,
/// which is defined as `UTC - local` in minutes (e.g. `-330` for `UTC+05:30`, `+300` for `UTC-05:00`).
pub fn offset_from_js_timezone_offset(js_offset_minutes: i32) -> Option<FixedOffset> {
    js_offset_minutes
        .checked_neg()
        .and_then(offset_from_utc_minutes)
}

/// Converts a UTC instant into the user's local calendar date given signed minutes east of UTC.
pub fn local_date_from_utc_minutes(now_utc: DateTime<Utc>, east_minutes: i32) -> Option<NaiveDate> {
    offset_from_utc_minutes(east_minutes).map(|offset| local_date(now_utc, offset))
}

/// Returns `true` when `air_date` is present and on or before `today` (in the user's local date).
///
/// Missing air dates (`None`) are always treated as unaired.
pub fn has_aired(air_date: Option<NaiveDate>, today: NaiveDate) -> bool {
    matches!(air_date, Some(date) if date <= today)
}

/// Returns `true` when `air_date` is exactly `today`.
pub fn is_airing_today(air_date: Option<NaiveDate>, today: NaiveDate) -> bool {
    air_date == Some(today)
}

/// Returns signed whole days from `today` until `air_date` (`0` if today, positive if future,
/// negative if past), or `None` when `air_date` is missing.
pub fn days_until_air_date(air_date: Option<NaiveDate>, today: NaiveDate) -> Option<i64> {
    air_date.map(|date| (date - today).num_days())
}

/// Parses an optional `"YYYY-MM-DD"` string into a [`NaiveDate`], treating `None`, empty/blank
/// strings, and malformed values as `None` (unaired).
pub fn parse_air_date(raw: Option<&str>) -> Option<NaiveDate> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").ok()
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, FixedOffset, NaiveDate, Utc};

    use super::{
        days_until_air_date, has_aired, is_airing_today, local_date, local_date_from_utc_minutes,
        offset_from_js_timezone_offset, offset_from_utc_minutes, parse_air_date,
    };

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).expect("valid date")
    }

    fn utc(rfc3339: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(rfc3339)
            .expect("valid rfc3339")
            .with_timezone(&Utc)
    }

    #[test]
    fn exact_midnight_boundary_in_utc_positive_and_negative_offsets() {
        let air = Some(d(2026, 12, 4));

        // UTC+00:00 midnight boundary
        let utc_tz = FixedOffset::east_opt(0).unwrap();
        assert!(!has_aired(
            air,
            local_date(utc("2026-12-03T23:59:59Z"), utc_tz)
        ));
        assert!(has_aired(
            air,
            local_date(utc("2026-12-04T00:00:00Z"), utc_tz)
        ));

        // UTC+05:30 (IST): midnight local is 18:30:00Z the previous UTC day
        let ist = offset_from_utc_minutes(330).unwrap();
        let before_ist_midnight = local_date(utc("2026-12-03T18:29:59Z"), ist);
        let at_ist_midnight = local_date(utc("2026-12-03T18:30:00Z"), ist);
        assert_eq!(before_ist_midnight, d(2026, 12, 3));
        assert_eq!(at_ist_midnight, d(2026, 12, 4));
        assert!(!has_aired(air, before_ist_midnight));
        assert!(has_aired(air, at_ist_midnight));
        assert!(is_airing_today(air, at_ist_midnight));

        // UTC-08:00 (PST): midnight local is 08:00:00Z on the same UTC day
        let pst = offset_from_utc_minutes(-480).unwrap();
        let before_pst_midnight = local_date(utc("2026-12-04T07:59:59Z"), pst);
        let at_pst_midnight = local_date(utc("2026-12-04T08:00:00Z"), pst);
        assert_eq!(before_pst_midnight, d(2026, 12, 3));
        assert_eq!(at_pst_midnight, d(2026, 12, 4));
        assert!(!has_aired(air, before_pst_midnight));
        assert!(has_aired(air, at_pst_midnight));
    }

    #[test]
    fn year_boundary_leap_day_and_extreme_offsets() {
        // UTC+14:00 crosses into 2027-01-01 while UTC is still 2026-12-31 10:00Z
        let plus_14 = local_date_from_utc_minutes(utc("2026-12-31T10:00:00Z"), 14 * 60).unwrap();
        assert_eq!(plus_14, d(2027, 1, 1));

        // Leap day 2024-02-29 in UTC-05:00
        let nyc_leap = local_date_from_utc_minutes(utc("2024-03-01T04:59:59Z"), -300).unwrap();
        let nyc_mar1 = local_date_from_utc_minutes(utc("2024-03-01T05:00:00Z"), -300).unwrap();
        assert_eq!(nyc_leap, d(2024, 2, 29));
        assert_eq!(nyc_mar1, d(2024, 3, 1));

        // Out-of-range offsets (> 24h) return None rather than panicking
        assert_eq!(offset_from_utc_minutes(25 * 60), None);
        assert_eq!(offset_from_utc_minutes(-25 * 60), None);
        assert_eq!(offset_from_js_timezone_offset(i32::MIN), None);
    }

    #[test]
    fn js_timezone_offset_sign_is_inverted_properly() {
        // In JS, UTC+05:30 returns -330; UTC-05:00 returns +300.
        let now = utc("2026-12-03T20:00:00Z");
        let ist = offset_from_js_timezone_offset(-330).unwrap();
        let est = offset_from_js_timezone_offset(300).unwrap();
        assert_eq!(local_date(now, ist), d(2026, 12, 4));
        assert_eq!(local_date(now, est), d(2026, 12, 3));
    }

    #[test]
    fn missing_and_malformed_air_dates_are_unaired() {
        let today = d(2026, 12, 4);
        assert!(!has_aired(None, today));
        assert!(!is_airing_today(None, today));
        assert_eq!(days_until_air_date(None, today), None);

        assert_eq!(parse_air_date(None), None);
        assert_eq!(parse_air_date(Some("")), None);
        assert_eq!(parse_air_date(Some("   ")), None);
        assert_eq!(parse_air_date(Some("TBA")), None);
        assert_eq!(parse_air_date(Some("2026-02-30")), None);
        assert_eq!(parse_air_date(Some(" 2026-12-04 ")), Some(d(2026, 12, 4)));

        assert_eq!(days_until_air_date(Some(d(2026, 12, 4)), today), Some(0));
        assert_eq!(days_until_air_date(Some(d(2026, 12, 10)), today), Some(6));
        assert_eq!(days_until_air_date(Some(d(2026, 12, 1)), today), Some(-3));
    }
}
