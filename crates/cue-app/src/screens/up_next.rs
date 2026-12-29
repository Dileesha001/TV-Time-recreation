//! Up Next home screen: next unwatched aired episodes, swipe-right to mark, and Caught up list.

use std::collections::BTreeMap;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;

use cue_core::{
    Episode, Title, TitleId, TitleUpNext, TrackingState, WatchedEpisode, evaluate_title_up_next,
    is_airing_today,
};

use crate::app::Route;
use crate::clock::local_today;
use crate::components::poster::Poster;
use crate::components::status_banner::{COPY_EMPTY_UP_NEXT, ErrorBanner, OfflineBanner};
use crate::components::tick::TickButton;
use crate::import_session::has_resumable_import_session;
use crate::screens::title::TitleDetailBody;
use crate::state::AppState;

const SWIPE_THRESHOLD_PX: f64 = 72.0;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
const KEY_ONBOARDING_IMPORT_DISMISSED: &str = "cue_onboarding_import_dismissed_v1";

#[cfg(target_arch = "wasm32")]
fn is_onboarding_import_dismissed() -> bool {
    web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .and_then(|s| s.get_item(KEY_ONBOARDING_IMPORT_DISMISSED).ok().flatten())
        .is_some_and(|v| v == "1")
}

#[cfg(not(target_arch = "wasm32"))]
fn is_onboarding_import_dismissed() -> bool {
    false
}

#[cfg(target_arch = "wasm32")]
fn dismiss_onboarding_import_card() {
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.set_item(KEY_ONBOARDING_IMPORT_DISMISSED, "1");
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn dismiss_onboarding_import_card() {}

/// Returns `true` when the quiet first-run import shortcut card should appear on empty `Up Next`.
pub fn should_show_onboarding_import_card(
    has_tracked_titles: bool,
    dismissed: bool,
    quiet_mode: bool,
) -> bool {
    !has_tracked_titles && !dismissed && !quiet_mode
}

#[derive(Clone, PartialEq)]
struct UpNextRowData {
    title: Title,
    episode: Option<Episode>,
    watched_aired: usize,
    total_aired: usize,
    is_airing_today: bool,
}

#[derive(Clone, PartialEq)]
struct CaughtUpRowData {
    title: Title,
    next_air_label: String,
}

fn title_route_parts(id: TitleId) -> (String, u64) {
    let kind = match id.kind {
        cue_core::TitleKind::Tv => "tv".to_string(),
        cue_core::TitleKind::Movie => "movie".to_string(),
    };
    (kind, id.tmdb_id)
}

#[component]
pub fn UpNextScreen() -> Element {
    let mut state = use_context::<AppState>();
    let mut onboarding_dismissed = use_signal(is_onboarding_import_dismissed);
    let today = local_today();
    let global_error = state.last_error.read().clone();

    let titles_map = state.titles.read();
    let tracked_map = state.tracked.read();
    let episodes_map = state.episodes.read();
    let watched_list = state.watched.read();

    let mut watched_by_title: BTreeMap<TitleId, Vec<WatchedEpisode>> = BTreeMap::new();
    for w in watched_list.iter() {
        watched_by_title
            .entry(w.title_id)
            .or_default()
            .push(w.clone());
    }

    let mut up_next_rows: Vec<UpNextRowData> = Vec::new();
    let mut caught_up_rows: Vec<CaughtUpRowData> = Vec::new();
    let mut airing_today_count: usize = 0;

    for (id, tracked_item) in tracked_map.iter() {
        if tracked_item.state != TrackingState::Watching {
            continue;
        }
        let Some(title) = titles_map.get(id) else {
            continue;
        };
        let eps = episodes_map.get(id).map(Vec::as_slice).unwrap_or(&[]);
        let title_watched = watched_by_title.get(id).map(Vec::as_slice).unwrap_or(&[]);

        // Count unwatched non-special episodes airing today across Watching TV shows.
        if title.kind == cue_core::TitleKind::Tv {
            for ep in eps {
                if !ep.is_special()
                    && is_airing_today(ep.air_date, today)
                    && !title_watched
                        .iter()
                        .any(|w| w.season == ep.season && w.number == ep.number)
                {
                    airing_today_count += 1;
                }
            }
        }

        match evaluate_title_up_next(title, tracked_item, eps, title_watched, today) {
            TitleUpNext::NextEpisode {
                episode,
                watched_aired,
                total_aired,
                ..
            } => {
                let airing_today = is_airing_today(episode.air_date, today);
                up_next_rows.push(UpNextRowData {
                    title: title.clone(),
                    episode: Some(episode),
                    watched_aired,
                    total_aired,
                    is_airing_today: airing_today,
                });
            }
            TitleUpNext::NextMovie { .. } => {
                let airing_today = is_airing_today(title.first_air_date, today);
                up_next_rows.push(UpNextRowData {
                    title: title.clone(),
                    episode: None,
                    watched_aired: 0,
                    total_aired: 1,
                    is_airing_today: airing_today,
                });
            }
            TitleUpNext::CaughtUp { next_air_date, .. } => {
                let next_air_label = match next_air_date {
                    Some(d) => format!("Next episode {d}"),
                    None => "Next episode TBA".to_string(),
                };
                caught_up_rows.push(CaughtUpRowData {
                    title: title.clone(),
                    next_air_label,
                });
            }
            TitleUpNext::Completed { .. } | TitleUpNext::NotWatching { .. } => {}
        }
    }

    up_next_rows.sort_by(|a, b| {
        b.is_airing_today
            .cmp(&a.is_airing_today)
            .then_with(|| a.title.name.cmp(&b.title.name))
    });
    caught_up_rows.sort_by(|a, b| a.title.name.cmp(&b.title.name));

    let today_subtitle = match airing_today_count {
        1 => "1 episode airs today".to_string(),
        n => format!("{n} episodes air today"),
    };

    let has_any = !up_next_rows.is_empty() || !caught_up_rows.is_empty();
    let preview_title_id = up_next_rows
        .first()
        .map(|r| r.title.id())
        .or_else(|| caught_up_rows.first().map(|r| r.title.id()));

    rsx! {
        div { class: "cue-split-layout",
            div { class: "cue-split-list",
                header { class: "cue-top-bar",
                    div {
                        h1 { class: "cue-page-title", "Tonight" }
                        p { class: "cue-page-sub cue-num", "{today_subtitle}" }
                    }
                    div { style: "display: flex; align-items: center; gap: 6px; flex-wrap: wrap;",
                        if airing_today_count > 0 && !state.settings.read().quiet_mode {
                            Link {
                                to: Route::Calendar {},
                                class: "cue-release-pill cue-num",
                                "Airing today · {airing_today_count}"
                            }
                        }
                        Link { to: Route::Calendar {}, class: "cue-text-link", "Calendar" }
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

                if !has_any {
                    div { class: "cue-empty",
                        p { "{COPY_EMPTY_UP_NEXT}" }
                        div { style: "margin-top: 14px;",
                            Link { to: Route::Search {}, class: "cue-btn cue-btn-accent", "Search titles" }
                        }
                    }
                    if should_show_onboarding_import_card(
                        !tracked_map.is_empty(),
                        *onboarding_dismissed.read(),
                        state.settings.read().quiet_mode,
                    ) {
                        section { class: "cue-card-box", style: "margin-top: 18px;", aria_label: "Import existing history",
                            h2 { class: "cue-section-heading", style: "margin-top: 0;", "Moving from another tracker?" }
                            p { class: "cue-page-sub", style: "margin-bottom: 12px;",
                                "Import your history from TV Time, Trakt, Letterboxd, or CSV. Everything stays on your device."
                            }
                            div { style: "display: flex; gap: 8px; flex-wrap: wrap;",
                                Link { to: Route::Import {}, class: "cue-btn", style: "display: inline-flex; align-items: center;",
                                    if has_resumable_import_session() {
                                        "Resume import"
                                    } else {
                                        "Import history"
                                    }
                                }
                                button {
                                    r#type: "button",
                                    class: "cue-btn cue-btn-ghost",
                                    onclick: move |_| {
                                        dismiss_onboarding_import_card();
                                        onboarding_dismissed.set(true);
                                    },
                                    "Dismiss"
                                }
                            }
                        }
                    }
                } else {
                    if !up_next_rows.is_empty() {
                        div { class: "cue-list",
                            for row in up_next_rows {
                                UpNextRow { key: "{row.title.id().tmdb_id}-{row.title.kind:?}", row }
                            }
                        }
                    }

                    if !caught_up_rows.is_empty() {
                        h2 { class: "cue-section-heading", "Caught up" }
                        div { class: "cue-list",
                            for item in caught_up_rows {
                                {
                                    let (kind, id) = title_route_parts(item.title.id());
                                    rsx! {
                                        Link {
                                            key: "cu-{kind}-{id}",
                                            to: Route::TitleDetail { kind, id },
                                            class: "cue-row",
                                            Poster {
                                                title_id: item.title.id(),
                                                name: item.title.name.clone(),
                                                poster_path: item.title.poster_path.clone(),
                                                tint: item.title.tint.clone(),
                                            }
                                            div { class: "cue-row-info",
                                                div { class: "cue-row-title", "{item.title.name}" }
                                                div { class: "cue-row-meta", "{item.next_air_label}" }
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
                        p { "Select or add a title to preview its details here." }
                    }
                }
            }
        }
    }
}

#[component]
fn UpNextRow(row: UpNextRowData) -> Element {
    let mut state = use_context::<AppState>();
    let nav = use_navigator();
    let mut drag_start_x = use_signal(|| None::<f64>);
    let mut drag_dx = use_signal(|| 0.0_f64);

    let title_id = row.title.id();
    let (kind, id) = title_route_parts(title_id);
    let offset = *drag_dx.read();

    let subtitle = match &row.episode {
        Some(ep) => {
            let runtime_part = ep
                .runtime
                .map(|m| format!(" · {m} min"))
                .unwrap_or_default();
            format!(
                "S{:02} E{:02} · {}{runtime_part}",
                ep.season, ep.number, ep.name
            )
        }
        None => "Movie · ready to watch".to_string(),
    };

    let pct = (row.watched_aired * 100)
        .checked_div(row.total_aired)
        .unwrap_or(0);

    let ep_key_opt = row.episode.as_ref().map(|e| e.key());
    let finishes_tv_series =
        ep_key_opt.is_some() && row.total_aired > 0 && row.watched_aired + 1 >= row.total_aired;
    let title_name = row.title.name.clone();

    let mut trigger_mark = move || {
        if let Some(key) = ep_key_opt {
            let mut st = state;
            let nav_handle = nav;
            spawn_forever(async move {
                let marked = st.toggle_episode_and_wait(key).await;
                if marked && finishes_tv_series {
                    nav_handle.push(Route::SeriesEnd { id });
                }
            });
        } else {
            state.toggle_movie(title_id);
        }
    };

    rsx! {
        div {
            class: "cue-row",
            style: "transform: translateX({offset}px);",
            onpointerdown: move |evt| {
                drag_start_x.set(Some(evt.client_coordinates().x));
                drag_dx.set(0.0);
            },
            onpointermove: move |evt| {
                if let Some(start_x) = *drag_start_x.peek() {
                    let dx = (evt.client_coordinates().x - start_x).clamp(0.0, 110.0);
                    drag_dx.set(dx);
                }
            },
            onpointerup: move |_| {
                if *drag_dx.peek() >= SWIPE_THRESHOLD_PX {
                    trigger_mark();
                }
                drag_start_x.set(None);
                drag_dx.set(0.0);
            },
            onpointercancel: move |_| {
                drag_start_x.set(None);
                drag_dx.set(0.0);
            },
            div { class: "cue-row-main",
                Link {
                    to: Route::TitleDetail { kind: kind.clone(), id },
                    Poster {
                        title_id,
                        name: row.title.name.clone(),
                        poster_path: row.title.poster_path.clone(),
                        tint: row.title.tint.clone(),
                    }
                }
                div { class: "cue-row-info",
                    Link {
                        to: Route::TitleDetail { kind, id },
                        class: "cue-row-title",
                        "{row.title.name}"
                    }
                    if let Some(ref ep) = row.episode {
                        Link {
                            to: Route::EpisodeDetail {
                                id: title_id.tmdb_id,
                                season: ep.season,
                                episode: ep.number,
                            },
                            class: "cue-ep-link cue-row-meta cue-num",
                            "{subtitle}"
                        }
                    } else {
                        div { class: "cue-row-meta cue-num", "{subtitle}" }
                    }
                    div { class: "cue-progress-line cue-num",
                        div {
                            class: "cue-progress-track",
                            role: "progressbar",
                            aria_valuenow: "{pct}",
                            aria_valuemin: "0",
                            aria_valuemax: "100",
                            aria_label: "Show progress",
                            div { class: "cue-progress-fill", style: "width: {pct}%;" }
                        }
                        span { "{row.watched_aired} of {row.total_aired}" }
                    }
                }
            }
            TickButton {
                pressed: false,
                aria_label: format!("Mark {title_name} watched"),
                on_tap: move |_| trigger_mark(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::should_show_onboarding_import_card;

    #[test]
    fn onboarding_import_card_shows_only_when_empty_undismissed_and_not_quiet() {
        assert!(should_show_onboarding_import_card(false, false, false));
        assert!(!should_show_onboarding_import_card(true, false, false));
        assert!(!should_show_onboarding_import_card(false, true, false));
        assert!(!should_show_onboarding_import_card(false, false, true));
        assert!(!should_show_onboarding_import_card(true, true, true));
    }
}
