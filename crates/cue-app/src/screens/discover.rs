//! Discover screen: weekly trending & new releases from cache/API with one-tap Add to Planned.

use chrono::{Duration, NaiveDate};
use dioxus::core::spawn_forever;
use dioxus::prelude::*;

use cue_core::{Title, TitleId, TitleKind, TrackingState};
use cue_tmdb::{TmdbMediaSummary, map_movie_summary, map_tv_summary};

use crate::app::Route;
use crate::clock::local_today;
use crate::components::poster::Poster;
use crate::components::status_banner::{COPY_OFFLINE, ErrorBanner, OfflineBanner};
use crate::local_cache::SearchMediaFilter;
use crate::screens::title::TitleDetailBody;
use crate::state::AppState;

fn trigger_discover_refresh(
    mut state: AppState,
    mut load_error: Signal<Option<String>>,
    mut loading: Signal<bool>,
) {
    load_error.set(None);
    if *state.is_offline.peek() {
        load_error.set(Some(COPY_OFFLINE.to_string()));
        return;
    }
    loading.set(true);
    spawn_forever(async move {
        let res = state.refresh_trending_if_needed(true).await;
        loading.set(false);
        if let Err(err) = res {
            load_error.set(Some(err.user_message()));
        }
    });
}

#[derive(Clone, PartialEq)]
struct DiscoverItem {
    title: Title,
    year: Option<String>,
    is_new_this_week: bool,
}

fn build_discover_items(
    raw: &[TmdbMediaSummary],
    filter: SearchMediaFilter,
    today: NaiveDate,
) -> Vec<DiscoverItem> {
    let recent_cutoff = today - Duration::days(30);
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();

    for summary in raw {
        if !filter.matches_media_type(summary.media_type.as_deref()) {
            continue;
        }
        let (title, raw_date) = match summary.media_type.as_deref() {
            Some("tv") => match map_tv_summary(summary) {
                Ok(t) => (t, summary.first_air_date.as_deref()),
                Err(_) => continue,
            },
            Some("movie") => match map_movie_summary(summary) {
                Ok(t) => (t, summary.release_date.as_deref()),
                Err(_) => continue,
            },
            _ => continue,
        };
        if !seen.insert(title.id()) {
            continue;
        }
        let year = raw_date
            .and_then(|d| d.get(0..4))
            .filter(|y| y.len() == 4 && y.chars().all(|c| c.is_ascii_digit()))
            .map(ToOwned::to_owned);
        let is_new_this_week = title
            .first_air_date
            .is_some_and(|d| d >= recent_cutoff && d <= today);
        out.push(DiscoverItem {
            title,
            year,
            is_new_this_week,
        });
    }
    out
}

fn route_parts(id: TitleId) -> (String, u64) {
    let kind = match id.kind {
        TitleKind::Tv => "tv".to_string(),
        TitleKind::Movie => "movie".to_string(),
    };
    (kind, id.tmdb_id)
}

fn status_badge_label(state: TrackingState) -> &'static str {
    match state {
        TrackingState::Watching => "Watching",
        TrackingState::Planned => "Planned",
        TrackingState::Completed => "Done",
        TrackingState::Paused => "Paused",
        TrackingState::Dropped => "Dropped",
    }
}

#[component]
pub fn DiscoverScreen() -> Element {
    let mut state = use_context::<AppState>();
    let global_error = state.last_error.read().clone();

    let mut filter = use_signal(|| SearchMediaFilter::All);
    let mut loading = use_signal(|| false);
    let mut load_error = use_signal(|| None::<String>);
    let mut requested_initial = use_signal(|| false);

    use_effect(move || {
        if *requested_initial.peek() {
            return;
        }
        requested_initial.set(true);
        let had_cache = !state.trending_items.peek().is_empty();
        let mut st = state;
        spawn_forever(async move {
            if !had_cache {
                loading.set(true);
            }
            let res = st.refresh_trending_if_needed(false).await;
            loading.set(false);
            if let Err(err) = res
                && st.trending_items.peek().is_empty()
            {
                load_error.set(Some(err.user_message()));
            }
        });
    });

    let active_filter = *filter.read();
    let today = local_today();
    let items = build_discover_items(&state.trending_items.read(), active_filter, today);
    let new_items: Vec<DiscoverItem> = items
        .iter()
        .filter(|i| i.is_new_this_week)
        .cloned()
        .collect();
    let trending_only: Vec<DiscoverItem> = items
        .iter()
        .filter(|i| !i.is_new_this_week)
        .cloned()
        .collect();
    let preview_title_id = items.first().map(|i| i.title.id());
    let tracked_map = state.tracked.read();
    let is_offline = *state.is_offline.read();

    rsx! {
        div { class: "cue-split-layout",
            div { class: "cue-split-list",
                header { class: "cue-top-bar",
                    div {
                        h1 { class: "cue-page-title", "Discover" }
                        p { class: "cue-page-sub", "Trending and recent releases this week." }
                    }
                    div { style: "display: flex; align-items: center; gap: 4px;",
                        button {
                            r#type: "button",
                            class: "cue-btn cue-btn-sm",
                            disabled: *loading.read(),
                            onclick: move |_| trigger_discover_refresh(state, load_error, loading),
                            if *loading.read() { "Refreshing…" } else { "Refresh" }
                        }
                        Link { to: Route::Search {}, class: "cue-text-link", "Search" }
                    }
                }

                OfflineBanner {}

                if let Some(err) = global_error {
                    ErrorBanner {
                        message: err,
                        on_dismiss: move |_| state.clear_error(),
                    }
                }

                if let Some(err) = load_error.read().clone() {
                    ErrorBanner {
                        message: err,
                        on_retry: move |_| trigger_discover_refresh(state, load_error, loading),
                        on_dismiss: move |_| load_error.set(None),
                    }
                }

                div { class: "cue-chips", role: "group", aria_label: "Filter discover feed", style: "margin-bottom: 14px;",
                    for (opt, label) in [
                        (SearchMediaFilter::All, "All"),
                        (SearchMediaFilter::Tv, "TV shows"),
                        (SearchMediaFilter::Movie, "Movies"),
                    ] {
                        {
                            let active = active_filter == opt;
                            let cls = if active { "cue-chip is-active" } else { "cue-chip" };
                            rsx! {
                                button {
                                    key: "{label}",
                                    r#type: "button",
                                    aria_pressed: if active { "true" } else { "false" },
                                    class: "{cls}",
                                    onclick: move |_| filter.set(opt),
                                    "{label}"
                                }
                            }
                        }
                    }
                }

                if *loading.read() && items.is_empty() {
                    div { class: "cue-notice", role: "status", "Loading weekly trending titles…" }
                } else if items.is_empty() {
                    div { class: "cue-empty",
                        if is_offline {
                            p { "Connect once to cache weekly trending titles for offline browsing." }
                        } else {
                            p { "No matching titles in this week’s feed." }
                        }
                        div { style: "margin-top: 14px;",
                            Link { to: Route::Search {}, class: "cue-btn cue-btn-accent", "Search titles" }
                        }
                    }
                } else {
                    if !new_items.is_empty() {
                        h2 { class: "cue-section-heading", "New this week" }
                        div { class: "cue-list",
                            for item in new_items {
                                {
                                    let id = item.title.id();
                                    let (kind_str, tmdb_id) = route_parts(id);
                                    let kind_label = match id.kind {
                                        TitleKind::Tv => "TV",
                                        TitleKind::Movie => "Movie",
                                    };
                                    let meta = match &item.year {
                                        Some(y) => format!("{kind_label} · {y}"),
                                        None => kind_label.to_string(),
                                    };
                                    let existing_state = tracked_map.get(&id).map(|t| t.state);
                                    let title_for_plan = item.title.clone();
                                    rsx! {
                                        div { key: "new-{kind_str}-{tmdb_id}", class: "cue-row",
                                            Link {
                                                to: Route::TitleDetail { kind: kind_str, id: tmdb_id },
                                                class: "cue-row-main",
                                                Poster {
                                                    title_id: id,
                                                    name: item.title.name.clone(),
                                                    poster_path: item.title.poster_path.clone(),
                                                    tint: item.title.tint.clone(),
                                                }
                                                div { class: "cue-row-info",
                                                    div { class: "cue-row-title", "{item.title.name}" }
                                                    div { class: "cue-row-meta cue-num", "{meta}" }
                                                }
                                            }
                                            if let Some(st) = existing_state {
                                                span { class: "cue-btn cue-btn-sm", "{status_badge_label(st)}" }
                                            } else {
                                                button {
                                                    r#type: "button",
                                                    class: "cue-btn cue-btn-accent cue-btn-sm",
                                                    onclick: move |_| state.track_title(title_for_plan.clone(), TrackingState::Planned),
                                                    "Add to Planned"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    if !trending_only.is_empty() {
                        h2 { class: "cue-section-heading", "Trending this week" }
                        div { class: "cue-list",
                            for item in trending_only {
                                {
                                    let id = item.title.id();
                                    let (kind_str, tmdb_id) = route_parts(id);
                                    let kind_label = match id.kind {
                                        TitleKind::Tv => "TV",
                                        TitleKind::Movie => "Movie",
                                    };
                                    let meta = match &item.year {
                                        Some(y) => format!("{kind_label} · {y}"),
                                        None => kind_label.to_string(),
                                    };
                                    let existing_state = tracked_map.get(&id).map(|t| t.state);
                                    let title_for_plan = item.title.clone();
                                    rsx! {
                                        div { key: "tr-{kind_str}-{tmdb_id}", class: "cue-row",
                                            Link {
                                                to: Route::TitleDetail { kind: kind_str, id: tmdb_id },
                                                class: "cue-row-main",
                                                Poster {
                                                    title_id: id,
                                                    name: item.title.name.clone(),
                                                    poster_path: item.title.poster_path.clone(),
                                                    tint: item.title.tint.clone(),
                                                }
                                                div { class: "cue-row-info",
                                                    div { class: "cue-row-title", "{item.title.name}" }
                                                    div { class: "cue-row-meta cue-num", "{meta}" }
                                                }
                                            }
                                            if let Some(st) = existing_state {
                                                span { class: "cue-btn cue-btn-sm", "{status_badge_label(st)}" }
                                            } else {
                                                button {
                                                    r#type: "button",
                                                    class: "cue-btn cue-btn-accent cue-btn-sm",
                                                    onclick: move |_| state.track_title(title_for_plan.clone(), TrackingState::Planned),
                                                    "Add to Planned"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            div { class: "cue-split-detail",
                if let Some(tid) = preview_title_id {
                    TitleDetailBody { kind: tid.kind, id: tid.tmdb_id, embedded: true }
                } else {
                    div { class: "cue-empty",
                        p { "Select a trending title to preview details." }
                    }
                }
            }
        }
    }
}
