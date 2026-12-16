//! Throttled background refresh policy for active `Watching` shows.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};

use crate::model::{Title, TitleId, TitleKind, TrackedTitle, TrackingState};

/// Refresh throttling limits keeping background updates well below `cue-api` rate limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefreshConfig {
    /// Minimum age before a cached show's episode data is refreshed again.
    pub stale_after_secs: i64,
    /// Maximum number of `Watching` shows refreshed during a single app-open session.
    pub max_per_session: usize,
    /// Delay between consecutive show refreshes to spread requests smoothly.
    pub min_spacing_ms: i32,
}

impl Default for RefreshConfig {
    fn default() -> Self {
        Self {
            stale_after_secs: 21_600, // 6 hours, matching cue-api season TTL
            max_per_session: 8,
            min_spacing_ms: 3_500,
        }
    }
}

/// Selects the oldest/stale `Watching` TV shows to refresh on app open, capped at `config.max_per_session`.
pub fn plan_watching_refresh(
    tracked: &BTreeMap<TitleId, TrackedTitle>,
    titles: &BTreeMap<TitleId, Title>,
    last_refreshed: &BTreeMap<TitleId, DateTime<Utc>>,
    now: DateTime<Utc>,
    config: RefreshConfig,
) -> Vec<TitleId> {
    let stale_window = Duration::seconds(config.stale_after_secs.max(60));
    let mut candidates: Vec<(Option<DateTime<Utc>>, TitleId)> = Vec::new();

    for (id, tr) in tracked {
        if tr.state != TrackingState::Watching || id.kind != TitleKind::Tv {
            continue;
        }
        // Only refresh shows whose title record exists locally.
        if !titles.contains_key(id) {
            continue;
        }
        let last = last_refreshed.get(id).copied();
        let is_stale = match last {
            None => true,
            Some(ts) => now.signed_duration_since(ts) >= stale_window,
        };
        if is_stale {
            candidates.push((last, *id));
        }
    }

    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    candidates
        .into_iter()
        .take(config.max_per_session)
        .map(|(_, id)| id)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use crate::model::{TitleDetails, TitleStatus};

    use super::*;

    #[test]
    fn refreshing_50_shows_stays_throttled_and_covers_all_shows_across_sessions() {
        let mut tracked = BTreeMap::new();
        let mut titles = BTreeMap::new();
        let mut last_refreshed = BTreeMap::new();
        let start = DateTime::from_timestamp(1_765_800_000, 0).expect("valid ts");
        let cfg = RefreshConfig::default();

        for i in 1_u64..=50 {
            let id = TitleId::tv(i);
            titles.insert(
                id,
                Title {
                    tmdb_id: i,
                    kind: TitleKind::Tv,
                    name: format!("Show {i}"),
                    poster_path: None,
                    status: TitleStatus::ReturningSeries,
                    first_air_date: None,
                    tint: None,
                    details: TitleDetails::default(),
                },
            );
            tracked.insert(
                id,
                TrackedTitle {
                    title_id: id,
                    state: TrackingState::Watching,
                    added_at: start,
                    rating: None,
                    note: None,
                },
            );
        }

        // Spacing stays below 20 req/min rate limit (60_000 / 3_500 ~= 17 req/min).
        assert!(60_000 / cfg.min_spacing_ms <= 17);

        let mut covered = BTreeSet::new();
        let mut now = start;
        for session in 0..7 {
            let batch = plan_watching_refresh(&tracked, &titles, &last_refreshed, now, cfg);
            assert!(
                batch.len() <= cfg.max_per_session,
                "session {session} batch too large: {}",
                batch.len()
            );
            assert!(!batch.is_empty());
            for id in batch {
                assert!(covered.insert(id), "fresh show refreshed twice in window");
                last_refreshed.insert(id, now);
            }
            now += Duration::minutes(5);
        }

        // All 50 shows were refreshed across throttled batches within 1 hour, and next check skips all.
        assert_eq!(covered.len(), 50);
        assert!(plan_watching_refresh(&tracked, &titles, &last_refreshed, now, cfg).is_empty());
    }
}
