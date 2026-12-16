//! Persistent storage requests, browser quota estimation, and monthly backup reminders.

use chrono::{DateTime, Duration, Utc};

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
const LOW_STORAGE_MIN_FREE_BYTES: u64 = 20 * 1024 * 1024;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
const LOW_STORAGE_MAX_RATIO_PCT: u64 = 85;
const EXPORT_REMINDER_INTERVAL_DAYS: i64 = 30;

/// Browser storage persistence and quota snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StorageHealth {
    pub persisted: Option<bool>,
    pub usage_bytes: Option<u64>,
    pub quota_bytes: Option<u64>,
    pub low_storage: bool,
}

/// Returns `true` when browser storage usage exceeds 85% or less than 20 MB remains free.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub const fn is_low_storage(usage_bytes: u64, quota_bytes: u64) -> bool {
    if quota_bytes == 0 {
        return false;
    }
    let free = quota_bytes.saturating_sub(usage_bytes);
    if free < LOW_STORAGE_MIN_FREE_BYTES {
        return true;
    }
    usage_bytes.saturating_mul(100) / quota_bytes >= LOW_STORAGE_MAX_RATIO_PCT
}

/// Decides whether to show the quiet monthly export reminder banner.
pub fn should_show_export_reminder(
    has_user_data: bool,
    last_exported_at: Option<DateTime<Utc>>,
    dismissed_at: Option<DateTime<Utc>>,
    oldest_tracked_at: Option<DateTime<Utc>>,
    quiet_mode: bool,
    now: DateTime<Utc>,
) -> bool {
    if quiet_mode || !has_user_data {
        return false;
    }

    let threshold = Duration::days(EXPORT_REMINDER_INTERVAL_DAYS);
    if let Some(dismissed) = dismissed_at
        && now.signed_duration_since(dismissed) < threshold
    {
        return false;
    }

    match last_exported_at {
        Some(exported) => now.signed_duration_since(exported) >= threshold,
        None => {
            oldest_tracked_at.is_some_and(|added| now.signed_duration_since(added) >= threshold)
        }
    }
}

/// Requests persistent browser storage (`navigator.storage.persist()`) and estimates quota.
pub async fn probe_and_persist_storage() -> StorageHealth {
    #[cfg(target_arch = "wasm32")]
    {
        wasm_impl::probe_and_persist_storage().await
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        StorageHealth::default()
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm_impl {
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    use super::{StorageHealth, is_low_storage};

    pub async fn probe_and_persist_storage() -> StorageHealth {
        let mut health = StorageHealth::default();
        let Some(window) = web_sys::window() else {
            return health;
        };
        let nav = window.navigator();
        let Ok(storage_val) = js_sys::Reflect::get(nav.as_ref(), &JsValue::from_str("storage"))
        else {
            return health;
        };
        if storage_val.is_undefined() || storage_val.is_null() {
            return health;
        }

        if let Ok(persist_fn) = js_sys::Reflect::get(&storage_val, &JsValue::from_str("persist"))
            .and_then(|v| v.dyn_into::<js_sys::Function>())
            && let Ok(promise_val) = persist_fn.call0(&storage_val)
            && let Ok(promise) = promise_val.dyn_into::<js_sys::Promise>()
            && let Ok(res) = JsFuture::from(promise).await
        {
            health.persisted = res.as_bool();
        }

        if let Ok(estimate_fn) = js_sys::Reflect::get(&storage_val, &JsValue::from_str("estimate"))
            .and_then(|v| v.dyn_into::<js_sys::Function>())
            && let Ok(promise_val) = estimate_fn.call0(&storage_val)
            && let Ok(promise) = promise_val.dyn_into::<js_sys::Promise>()
            && let Ok(est) = JsFuture::from(promise).await
        {
            let usage = js_sys::Reflect::get(&est, &JsValue::from_str("usage"))
                .ok()
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite() && *v >= 0.0)
                .map(|v| v as u64);
            let quota = js_sys::Reflect::get(&est, &JsValue::from_str("quota"))
                .ok()
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite() && *v >= 0.0)
                .map(|v| v as u64);
            health.usage_bytes = usage;
            health.quota_bytes = quota;
            if let (Some(u), Some(q)) = (usage, quota) {
                health.low_storage = is_low_storage(u, q);
            }
        }

        health
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(days: i64) -> DateTime<Utc> {
        let base = DateTime::from_timestamp(1_760_000_000, 0).expect("valid ts");
        base + Duration::days(days)
    }

    #[test]
    fn detects_low_storage_by_free_bytes_or_ratio() {
        assert!(!is_low_storage(10_000_000, 500_000_000));
        assert!(!is_low_storage(0, 0));
        assert!(is_low_storage(430_000_000, 500_000_000)); // 86% used
        assert!(is_low_storage(35_000_000, 50_000_000)); // only 15 MB free
    }

    #[test]
    fn monthly_export_reminder_respects_schedule_dismissal_and_quiet_mode() {
        let now = ts(45);

        // No user data -> never remind.
        assert!(!should_show_export_reminder(
            false,
            None,
            None,
            Some(ts(0)),
            false,
            now
        ));

        // Never exported and tracked >= 30 days ago -> remind.
        assert!(should_show_export_reminder(
            true,
            None,
            None,
            Some(ts(10)),
            false,
            now
        ));

        // Quiet mode suppresses all reminders.
        assert!(!should_show_export_reminder(
            true,
            None,
            None,
            Some(ts(10)),
            true,
            now
        ));

        // Recently dismissed -> suppress until 30 days pass.
        assert!(!should_show_export_reminder(
            true,
            None,
            Some(ts(30)),
            Some(ts(10)),
            false,
            now
        ));

        // Exported 10 days ago -> suppress.
        assert!(!should_show_export_reminder(
            true,
            Some(ts(35)),
            None,
            Some(ts(0)),
            false,
            now
        ));

        // Exported 31 days ago -> remind.
        assert!(should_show_export_reminder(
            true,
            Some(ts(14)),
            None,
            Some(ts(0)),
            false,
            now
        ));
    }
}
