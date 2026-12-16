//! Library screen with status tabs, sorting, in-library search, and 500+-item virtualised list.

use dioxus::prelude::*;

use cue_core::{TitleKind, TrackingState};

use crate::app::Route;
use crate::clock::local_today;
use crate::components::poster::Poster;
use crate::components::status_banner::{ErrorBanner, OfflineBanner};
use crate::library_logic::{
    LibraryQuery, LibrarySort, build_library_rows, compute_status_counts, compute_virtual_window,
};
use crate::screens::title::TitleDetailBody;
use crate::state::AppState;

const ROW_HEIGHT_PX: f64 = 76.0;
const VIEWPORT_HEIGHT_PX: f64 = 560.0;
const OVERSCAN_ROWS: usize = 5;

const STATUS_TABS: [(TrackingState, &str); 5] = [
    (TrackingState::Watching, "Watching"),
    (TrackingState::Planned, "Planned"),
    (TrackingState::Completed, "Done"),
    (TrackingState::Paused, "Paused"),
    (TrackingState::Dropped, "Dropped"),
];

#[component]
pub fn LibraryScreen() -> Element {
    let mut state = use_context::<AppState>();
    let mut active_status = use_signal(|| TrackingState::Watching);
    let mut sort_mode = use_signal(|| LibrarySort::LastWatched);
    let mut filter_query = use_signal(String::new);
    let mut scroll_top = use_signal(|| 0.0_f64);
    let global_error = state.last_error.read().clone();

    let titles_map = state.titles.read();
    let tracked_vec: Vec<_> = state.tracked.read().values().cloned().collect();
    let episodes_map = state.episodes.read();
    let watched_vec = state.watched.read();

    let counts = compute_status_counts(&tracked_vec);
    let current_status = *active_status.read();
    let current_sort = *sort_mode.read();
    let query_val = filter_query.read().clone();

    let rows = build_library_rows(
        &titles_map,
        &tracked_vec,
        &episodes_map,
        &watched_vec,
        LibraryQuery {
            status_filter: current_status,
            search_query: &query_val,
            sort: current_sort,
            today: local_today(),
        },
    );

    let total = rows.len();
    let window = compute_virtual_window(
        total,
        *scroll_top.read(),
        VIEWPORT_HEIGHT_PX,
        ROW_HEIGHT_PX,
        OVERSCAN_ROWS,
    );
    let preview_title_id = rows.first().map(|r| r.title.id());

    rsx! {
        div { class: "cue-split-layout",
            div { class: "cue-split-list",
                header { class: "cue-top-bar",
                    h1 { class: "cue-page-title", "Library" }
                    div { style: "display: flex; align-items: center; gap: 6px;",
                        Link { to: Route::Lists {}, class: "cue-text-link", "Lists" }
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

                div { class: "cue-filter-tabs", role: "tablist", aria_label: "Library status",
                    for (tab_state, tab_label) in STATUS_TABS {
                        {
                            let count = counts.for_state(tab_state);
                            let is_active = tab_state == current_status;
                            let class = if is_active {
                                "cue-filter-tab is-active cue-num"
                            } else {
                                "cue-filter-tab cue-num"
                            };
                            rsx! {
                                button {
                                    key: "{tab_label}",
                                    r#type: "button",
                                    role: "tab",
                                    aria_selected: if is_active { "true" } else { "false" },
                                    class: "{class}",
                                    onclick: move |_| {
                                        active_status.set(tab_state);
                                        scroll_top.set(0.0);
                                    },
                                    "{tab_label} ({count})"
                                }
                            }
                        }
                    }
                }

                div { class: "cue-library-tools",
                    input {
                        r#type: "search",
                        class: "cue-input",
                        aria_label: "Filter library",
                        placeholder: "Filter within library…",
                        value: "{query_val}",
                        oninput: move |evt| {
                            filter_query.set(evt.value());
                            scroll_top.set(0.0);
                        },
                    }
                    select {
                        class: "cue-select",
                        aria_label: "Sort library",
                        onchange: move |evt| {
                            let next = match evt.value().as_str() {
                                "name" => LibrarySort::Name,
                                "progress" => LibrarySort::Progress,
                                _ => LibrarySort::LastWatched,
                            };
                            sort_mode.set(next);
                        },
                        option { value: "last_watched", selected: current_sort == LibrarySort::LastWatched, "Sort: {LibrarySort::LastWatched.label()}" }
                        option { value: "name", selected: current_sort == LibrarySort::Name, "Sort: {LibrarySort::Name.label()}" }
                        option { value: "progress", selected: current_sort == LibrarySort::Progress, "Sort: {LibrarySort::Progress.label()}" }
                    }
                }

                if total == 0 {
                    div { class: "cue-empty",
                        if !query_val.trim().is_empty() {
                            p { "No titles in this tab match “{query_val}”." }
                        } else {
                            p { "Nothing in this status yet." }
                        }
                    }
                } else {
                    div {
                        class: "cue-virtual-viewport",
                        role: "region",
                        aria_label: "Tracked titles",
                        onscroll: move |evt| {
                            scroll_top.set(evt.data().scroll_top());
                        },
                        div { style: "height: {window.total_height}px; position: relative;",
                            div { style: "position: absolute; top: {window.offset_y}px; left: 0; right: 0;",
                                for idx in window.start_idx..window.end_idx {
                                    {
                                        let row = &rows[idx];
                                        let title_id = row.title.id();
                                        let kind_str = match title_id.kind {
                                            TitleKind::Tv => "tv".to_string(),
                                            TitleKind::Movie => "movie".to_string(),
                                        };
                                        let progress_text = if row.progress.total_aired == 0 {
                                            "No aired episodes".to_string()
                                        } else {
                                            format!(
                                                "{}/{} ({}%)",
                                                row.progress.watched,
                                                row.progress.total_aired,
                                                row.progress.percent
                                            )
                                        };
                                        let kind_badge = match title_id.kind {
                                            TitleKind::Tv => "TV",
                                            TitleKind::Movie => "Movie",
                                        };
                                        rsx! {
                                            Link {
                                                key: "{kind_str}-{title_id.tmdb_id}",
                                                to: Route::TitleDetail { kind: kind_str, id: title_id.tmdb_id },
                                                class: "cue-virtual-row",
                                                Poster {
                                                    title_id,
                                                    name: row.title.name.clone(),
                                                    poster_path: row.title.poster_path.clone(),
                                                    tint: row.title.tint.clone(),
                                                }
                                                div { class: "cue-row-info",
                                                    div { class: "cue-row-title", "{row.title.name}" }
                                                    div { class: "cue-row-meta cue-num", "{kind_badge} · {progress_text}" }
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
                        p { "Select a title in your library to view details." }
                    }
                }
            }
        }
    }
}
