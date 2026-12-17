//! Abuse protection: kill switch (`CACHE_ONLY`), per-client rate limiting, and daily budget cap.

use std::collections::HashMap;

const WINDOW_MS: u64 = 60_000;
const DAY_MS: u64 = 86_400_000;
const MAX_TRACKED_CLIENTS: usize = 1_024;

pub const DEFAULT_RATE_LIMIT_PER_MIN: u32 = 60;
pub const DEFAULT_MISS_RATE_LIMIT_PER_MIN: u32 = 20;
pub const DEFAULT_DAILY_UPSTREAM_CAP: u32 = 5_000;

/// Interprets boolean-like Worker environment variable flags.
pub fn is_truthy_flag(raw: Option<&str>) -> bool {
    matches!(
        raw.map(|s| s.trim().to_ascii_lowercase()).as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

/// Parses a positive `u32` environment variable, falling back to `default`.
pub fn parse_positive_u32(raw: Option<&str>, default: u32) -> u32 {
    raw.and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|&val| val > 0)
        .unwrap_or(default)
}

/// Runtime abuse-protection configuration resolved from Worker vars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbuseConfig {
    pub cache_only: bool,
    pub rate_limit_per_min: u32,
    pub miss_rate_limit_per_min: u32,
    pub daily_upstream_cap: u32,
}

impl Default for AbuseConfig {
    fn default() -> Self {
        Self {
            cache_only: false,
            rate_limit_per_min: DEFAULT_RATE_LIMIT_PER_MIN,
            miss_rate_limit_per_min: DEFAULT_MISS_RATE_LIMIT_PER_MIN,
            daily_upstream_cap: DEFAULT_DAILY_UPSTREAM_CAP,
        }
    }
}

/// Derives a client identifier from Cloudflare / proxy headers.
pub fn client_key_from_headers(cf_ip: Option<&str>, xff: Option<&str>) -> String {
    if let Some(ip) = cf_ip.map(str::trim).filter(|ip| !ip.is_empty()) {
        return ip.to_string();
    }
    if let Some(first_ip) = xff
        .and_then(|header| header.split(',').next())
        .map(str::trim)
        .filter(|ip| !ip.is_empty())
    {
        return first_ip.to_string();
    }
    "anonymous".to_string()
}

#[derive(Debug, Clone, Copy, Default)]
struct ClientWindow {
    window_start_ms: u64,
    requests: u32,
    miss_window_start_ms: u64,
    misses: u32,
}

/// Outcome returned when an upstream miss budget check succeeds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpstreamBudgetStatus {
    pub daily_count: u32,
    pub crossed_alert_threshold: bool,
}

/// Reason an upstream miss was blocked before hitting TMDB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpstreamLimitReason {
    ClientRateLimited { retry_after_secs: u64 },
    DailyCapReached,
}

/// Bounded in-memory fixed-window limiter + daily upstream miss budget guard.
#[derive(Debug, Default)]
pub struct RateLimiter {
    clients: HashMap<String, ClientWindow>,
    day_bucket: u64,
    daily_upstream_calls: u32,
    alert_logged_for_day: bool,
}

impl RateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    fn ensure_capacity(&mut self, now_ms: u64) {
        if self.clients.len() < MAX_TRACKED_CLIENTS {
            return;
        }
        self.clients.retain(|_, window| {
            now_ms.saturating_sub(window.window_start_ms) < WINDOW_MS
                || now_ms.saturating_sub(window.miss_window_start_ms) < WINDOW_MS
        });
        if self.clients.len() >= MAX_TRACKED_CLIENTS {
            self.clients.clear();
        }
    }

    fn rotate_day_if_needed(&mut self, now_ms: u64) {
        let bucket = now_ms / DAY_MS;
        if bucket != self.day_bucket {
            self.day_bucket = bucket;
            self.daily_upstream_calls = 0;
            self.alert_logged_for_day = false;
        }
    }

    /// Checks and records an incoming API request against the per-client 60 s window.
    pub fn check_request(
        &mut self,
        client_key: &str,
        now_ms: u64,
        limit_per_min: u32,
    ) -> Result<(), u64> {
        self.ensure_capacity(now_ms);
        let entry = self.clients.entry(client_key.to_string()).or_default();
        if now_ms.saturating_sub(entry.window_start_ms) >= WINDOW_MS || entry.window_start_ms == 0 {
            entry.window_start_ms = now_ms;
            entry.requests = 0;
        }
        if entry.requests >= limit_per_min {
            let elapsed = now_ms.saturating_sub(entry.window_start_ms);
            let remaining_ms = WINDOW_MS.saturating_sub(elapsed);
            return Err((remaining_ms / 1_000).max(1));
        }
        entry.requests = entry.requests.saturating_add(1);
        Ok(())
    }

    /// Checks and records an uncached upstream TMDB call against per-client and daily caps.
    pub fn check_upstream_miss(
        &mut self,
        client_key: &str,
        now_ms: u64,
        client_miss_limit: u32,
        daily_cap: u32,
    ) -> Result<UpstreamBudgetStatus, UpstreamLimitReason> {
        self.rotate_day_if_needed(now_ms);
        if self.daily_upstream_calls >= daily_cap {
            return Err(UpstreamLimitReason::DailyCapReached);
        }

        self.ensure_capacity(now_ms);
        let entry = self.clients.entry(client_key.to_string()).or_default();
        if now_ms.saturating_sub(entry.miss_window_start_ms) >= WINDOW_MS
            || entry.miss_window_start_ms == 0
        {
            entry.miss_window_start_ms = now_ms;
            entry.misses = 0;
        }
        if entry.misses >= client_miss_limit {
            let elapsed = now_ms.saturating_sub(entry.miss_window_start_ms);
            let remaining_ms = WINDOW_MS.saturating_sub(elapsed);
            return Err(UpstreamLimitReason::ClientRateLimited {
                retry_after_secs: (remaining_ms / 1_000).max(1),
            });
        }

        entry.misses = entry.misses.saturating_add(1);
        self.daily_upstream_calls = self.daily_upstream_calls.saturating_add(1);

        let eighty_percent = (daily_cap.saturating_mul(4)).div_ceil(5).max(1);
        let crossed_alert_threshold =
            !self.alert_logged_for_day && self.daily_upstream_calls >= eighty_percent;
        if crossed_alert_threshold {
            self.alert_logged_for_day = true;
        }

        Ok(UpstreamBudgetStatus {
            daily_count: self.daily_upstream_calls,
            crossed_alert_threshold,
        })
    }

    /// Checks and records one uncached subrequest against only the global daily cap
    /// (used inside batched `/api/resolve` calls after per-client miss rate was checked once).
    pub fn check_daily_upstream_budget(
        &mut self,
        now_ms: u64,
        daily_cap: u32,
    ) -> Result<UpstreamBudgetStatus, UpstreamLimitReason> {
        self.rotate_day_if_needed(now_ms);
        if self.daily_upstream_calls >= daily_cap {
            return Err(UpstreamLimitReason::DailyCapReached);
        }
        self.daily_upstream_calls = self.daily_upstream_calls.saturating_add(1);
        let eighty_percent = (daily_cap.saturating_mul(4)).div_ceil(5).max(1);
        let crossed_alert_threshold =
            !self.alert_logged_for_day && self.daily_upstream_calls >= eighty_percent;
        if crossed_alert_threshold {
            self.alert_logged_for_day = true;
        }
        Ok(UpstreamBudgetStatus {
            daily_count: self.daily_upstream_calls,
            crossed_alert_threshold,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_truthy_kill_switch_flags() {
        assert!(is_truthy_flag(Some("true")));
        assert!(is_truthy_flag(Some(" 1 ")));
        assert!(is_truthy_flag(Some("YES")));
        assert!(!is_truthy_flag(Some("false")));
        assert!(!is_truthy_flag(None));
    }

    #[test]
    fn enforces_per_client_flood_limit_and_window_reset() {
        let mut limiter = RateLimiter::new();
        for _ in 0..5 {
            assert!(limiter.check_request("198.51.100.1", 10_000, 5).is_ok());
        }
        assert!(limiter.check_request("198.51.100.1", 10_500, 5).is_err());
        // Different client is unaffected.
        assert!(limiter.check_request("198.51.100.2", 10_500, 5).is_ok());
        // After 60 seconds, the window resets.
        assert!(limiter.check_request("198.51.100.1", 70_000, 5).is_ok());
    }

    #[test]
    fn enforces_daily_upstream_cap_and_alerts_at_80_percent() {
        let mut limiter = RateLimiter::new();
        let mut alerted = false;
        for i in 0..5 {
            let client = format!("client-{i}");
            let status = limiter
                .check_upstream_miss(&client, 1_000_000, 20, 5)
                .expect("within daily cap");
            if status.crossed_alert_threshold {
                alerted = true;
            }
        }
        assert!(alerted);
        assert_eq!(
            limiter.check_upstream_miss("client-99", 1_000_001, 20, 5),
            Err(UpstreamLimitReason::DailyCapReached)
        );
        // Next UTC day resets the daily counter.
        assert!(
            limiter
                .check_upstream_miss("client-99", 1_000_000 + DAY_MS, 20, 5)
                .is_ok()
        );
    }
}
