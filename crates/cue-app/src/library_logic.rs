//! Library filtering, sorting, counts, and fixed-height virtual list windowing.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use cue_core::{
    Episode, Progress, Title, TitleId, TrackedTitle, TrackingState, WatchedEpisode,
    calculate_title_progress,
};

/// Sort order options for the Library screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibrarySort {
    #[default]
    LastWatched,
    Name,
    Progress,
}

impl LibrarySort {
    pub const fn label(self) -> &'static str {
        match self {
            Self::LastWatched => "Last watched",
            Self::Name => "Name",
            Self::Progress => "Progress",
        }
    }
}

/// Counts of tracked titles across each [`TrackingState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LibraryCounts {
    pub watching: usize,
    pub planned: usize,
    pub completed: usize,
    pub paused: usize,
    pub dropped: usize,
}

impl LibraryCounts {
    pub const fn for_state(self, state: TrackingState) -> usize {
        match state {
            TrackingState::Watching => self.watching,
            TrackingState::Planned => self.planned,
            TrackingState::Completed => self.completed,
            TrackingState::Paused => self.paused,
            TrackingState::Dropped => self.dropped,
        }
    }
}

/// Computes counts per [`TrackingState`] for the status tab bar.
pub fn compute_status_counts(tracked: &[TrackedTitle]) -> LibraryCounts {
    let mut counts = LibraryCounts::default();
    for item in tracked {
        match item.state {
            TrackingState::Watching => counts.watching += 1,
            TrackingState::Planned => counts.planned += 1,
            TrackingState::Completed => counts.completed += 1,
            TrackingState::Paused => counts.paused += 1,
            TrackingState::Dropped => counts.dropped += 1,
        }
    }
    counts
}

/// Precomputed row view model for the virtualised Library list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRow {
    pub title: Title,
    pub tracked: TrackedTitle,
    pub progress: Progress,
    pub last_watched: Option<DateTime<Utc>>,
}

/// Query parameters for filtering and sorting the Library list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LibraryQuery<'a> {
    pub status_filter: TrackingState,
    pub search_query: &'a str,
    pub sort: LibrarySort,
    pub today: NaiveDate,
}

/// Filters tracked titles by status tab and search query, computes progress, and sorts rows.
pub fn build_library_rows(
    titles: &BTreeMap<TitleId, Title>,
    tracked: &[TrackedTitle],
    episodes_by_title: &BTreeMap<TitleId, Vec<Episode>>,
    watched: &[WatchedEpisode],
    query: LibraryQuery<'_>,
) -> Vec<LibraryRow> {
    let query_lower = query.search_query.trim().to_lowercase();

    let mut watched_by_title: BTreeMap<TitleId, Vec<WatchedEpisode>> = BTreeMap::new();
    let mut last_watched_by_title: BTreeMap<TitleId, DateTime<Utc>> = BTreeMap::new();
    for w in watched {
        watched_by_title
            .entry(w.title_id)
            .or_default()
            .push(w.clone());
        last_watched_by_title
            .entry(w.title_id)
            .and_modify(|ts| {
                if w.watched_at > *ts {
                    *ts = w.watched_at;
                }
            })
            .or_insert(w.watched_at);
    }

    let mut rows = Vec::new();
    for tracked_item in tracked {
        if tracked_item.state != query.status_filter {
            continue;
        }
        let Some(title) = titles.get(&tracked_item.title_id) else {
            continue;
        };
        if !query_lower.is_empty() && !title.name.to_lowercase().contains(&query_lower) {
            continue;
        }
        let eps = episodes_by_title
            .get(&tracked_item.title_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let title_watched = watched_by_title
            .get(&tracked_item.title_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let progress = calculate_title_progress(title, eps, title_watched, query.today);
        let last_watched = last_watched_by_title.get(&tracked_item.title_id).copied();
        rows.push(LibraryRow {
            title: title.clone(),
            tracked: tracked_item.clone(),
            progress,
            last_watched,
        });
    }

    match query.sort {
        LibrarySort::LastWatched => {
            rows.sort_by(|a, b| {
                b.last_watched
                    .cmp(&a.last_watched)
                    .then_with(|| b.tracked.added_at.cmp(&a.tracked.added_at))
                    .then_with(|| a.title.name.cmp(&b.title.name))
            });
        }
        LibrarySort::Name => {
            rows.sort_by(|a, b| {
                a.title
                    .name
                    .to_lowercase()
                    .cmp(&b.title.name.to_lowercase())
                    .then_with(|| a.title.tmdb_id.cmp(&b.title.tmdb_id))
            });
        }
        LibrarySort::Progress => {
            rows.sort_by(|a, b| {
                b.progress
                    .percent
                    .cmp(&a.progress.percent)
                    .then_with(|| b.progress.watched.cmp(&a.progress.watched))
                    .then_with(|| a.title.name.cmp(&b.title.name))
            });
        }
    }

    rows
}

/// Slice bounds and offset computed for a fixed-row-height virtualised list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VirtualWindow {
    pub start_idx: usize,
    pub end_idx: usize,
    pub offset_y: f64,
    pub total_height: f64,
}

/// Calculates the visible slice `[start_idx..end_idx]` and CSS top offset for `total` rows.
pub fn compute_virtual_window(
    total: usize,
    scroll_top: f64,
    viewport_height: f64,
    row_height: f64,
    overscan: usize,
) -> VirtualWindow {
    if total == 0 || row_height <= 0.0 {
        return VirtualWindow {
            start_idx: 0,
            end_idx: 0,
            offset_y: 0.0,
            total_height: 0.0,
        };
    }

    let safe_scroll = scroll_top.max(0.0);
    let safe_viewport = viewport_height.max(row_height);
    let start_idx =
        ((safe_scroll / row_height).floor() as isize - overscan as isize).max(0) as usize;
    let visible_count = (safe_viewport / row_height).ceil() as usize + overscan * 2;
    let end_idx = (start_idx + visible_count).min(total);
    let total_height = total as f64 * row_height;
    let offset_y = start_idx as f64 * row_height;

    VirtualWindow {
        start_idx,
        end_idx,
        offset_y,
        total_height,
    }
}

#[cfg(test)]
mod tests {
    use cue_core::{TitleKind, TitleStatus};

    use super::*;

    fn ts(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(secs, 0).expect("valid ts")
    }

    #[test]
    fn virtual_window_mounts_only_visible_slice_for_500_titles() {
        let top = compute_virtual_window(500, 0.0, 600.0, 76.0, 5);
        assert_eq!(top.start_idx, 0);
        assert!(top.end_idx <= 20);
        assert_eq!(top.total_height, 500.0 * 76.0);

        let mid = compute_virtual_window(500, 15_200.0, 600.0, 76.0, 5);
        assert_eq!(mid.start_idx, 195);
        assert_eq!(mid.end_idx, 213);
        assert_eq!(mid.offset_y, 195.0 * 76.0);
        assert_eq!(mid.end_idx - mid.start_idx, 18);
    }

    #[test]
    fn filters_and_sorts_library_rows_by_all_modes() {
        let today = NaiveDate::from_ymd_opt(2026, 6, 1).expect("date");
        let id_a = TitleId::tv(1);
        let id_b = TitleId::tv(2);
        let id_c = TitleId::movie(3);

        let mut titles = BTreeMap::new();
        titles.insert(
            id_a,
            Title {
                tmdb_id: 1,
                kind: TitleKind::Tv,
                name: "Zulu".into(),
                poster_path: None,
                status: TitleStatus::ReturningSeries,
                first_air_date: None,
                tint: None,
                details: Default::default(),
            },
        );
        titles.insert(
            id_b,
            Title {
                tmdb_id: 2,
                kind: TitleKind::Tv,
                name: "Alpha".into(),
                poster_path: None,
                status: TitleStatus::ReturningSeries,
                first_air_date: None,
                tint: None,
                details: Default::default(),
            },
        );
        titles.insert(
            id_c,
            Title {
                tmdb_id: 3,
                kind: TitleKind::Movie,
                name: "Planned Movie".into(),
                poster_path: None,
                status: TitleStatus::Released,
                first_air_date: None,
                tint: None,
                details: Default::default(),
            },
        );

        let tracked = vec![
            TrackedTitle {
                title_id: id_a,
                state: TrackingState::Watching,
                added_at: ts(100),
                rating: None,
                note: None,
            },
            TrackedTitle {
                title_id: id_b,
                state: TrackingState::Watching,
                added_at: ts(200),
                rating: None,
                note: None,
            },
            TrackedTitle {
                title_id: id_c,
                state: TrackingState::Planned,
                added_at: ts(300),
                rating: None,
                note: None,
            },
        ];

        let mut episodes = BTreeMap::new();
        episodes.insert(
            id_a,
            vec![
                Episode {
                    title_id: id_a,
                    season: 1,
                    number: 1,
                    name: "E1".into(),
                    air_date: NaiveDate::from_ymd_opt(2024, 1, 1),
                    runtime: None,
                    overview: None,
                    still_path: None,
                    episode_type: None,
                    tmdb_rating_tenths: None,
                    tmdb_vote_count: None,
                    crew: Vec::new(),
                    guest_stars: Vec::new(),
                },
                Episode {
                    title_id: id_a,
                    season: 1,
                    number: 2,
                    name: "E2".into(),
                    air_date: NaiveDate::from_ymd_opt(2024, 1, 8),
                    runtime: None,
                    overview: None,
                    still_path: None,
                    episode_type: None,
                    tmdb_rating_tenths: None,
                    tmdb_vote_count: None,
                    crew: Vec::new(),
                    guest_stars: Vec::new(),
                },
            ],
        );
        episodes.insert(
            id_b,
            vec![Episode {
                title_id: id_b,
                season: 1,
                number: 1,
                name: "E1".into(),
                air_date: NaiveDate::from_ymd_opt(2024, 1, 1),
                runtime: None,
                overview: None,
                still_path: None,
                episode_type: None,
                tmdb_rating_tenths: None,
                tmdb_vote_count: None,
                crew: Vec::new(),
                guest_stars: Vec::new(),
            }],
        );

        let watched = vec![WatchedEpisode::episode(id_a, 1, 1, ts(500))];

        let counts = compute_status_counts(&tracked);
        assert_eq!(counts.watching, 2);
        assert_eq!(counts.planned, 1);

        let by_last = build_library_rows(
            &titles,
            &tracked,
            &episodes,
            &watched,
            LibraryQuery {
                status_filter: TrackingState::Watching,
                search_query: "",
                sort: LibrarySort::LastWatched,
                today,
            },
        );
        assert_eq!(by_last[0].title.name, "Zulu");

        let by_name = build_library_rows(
            &titles,
            &tracked,
            &episodes,
            &watched,
            LibraryQuery {
                status_filter: TrackingState::Watching,
                search_query: "",
                sort: LibrarySort::Name,
                today,
            },
        );
        assert_eq!(by_name[0].title.name, "Alpha");

        let by_progress = build_library_rows(
            &titles,
            &tracked,
            &episodes,
            &watched,
            LibraryQuery {
                status_filter: TrackingState::Watching,
                search_query: "",
                sort: LibrarySort::Progress,
                today,
            },
        );
        assert_eq!(by_progress[0].title.name, "Zulu");
        assert_eq!(by_progress[0].progress.percent, 50);

        let filtered = build_library_rows(
            &titles,
            &tracked,
            &episodes,
            &watched,
            LibraryQuery {
                status_filter: TrackingState::Watching,
                search_query: "alp",
                sort: LibrarySort::Name,
                today,
            },
        );
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].title.name, "Alpha");
    }
}
