//! Debounced search screen with TV/Movie filters, local recent searches, and offline cache lookup.

use dioxus::prelude::*;

use cue_core::{Title, TitleId, TitleKind, TrackingState};
use cue_tmdb::{TmdbMediaSummary, map_movie_summary, map_tv_summary};

use crate::app::Route;
use crate::clock::now_utc;
use crate::components::poster::Poster;
use crate::components::status_banner::{ErrorBanner, OfflineBanner};
use crate::local_cache::{
    CachedSearchEntry, SearchMediaFilter, clear_recent_searches_storage, filter_summaries_by_kind,
    load_recent_searches, load_search_cache, lookup_offline_search, push_recent_search,
    save_recent_searches, save_search_cache, upsert_search_cache,
};
use crate::screens::title::TitleDetailBody;
use crate::state::AppState;

#[cfg(target_arch = "wasm32")]
const DEBOUNCE_MS: i32 = 300;

#[derive(Clone, PartialEq)]
enum SearchPhase {
    Idle,
    Loading,
    Loaded(Vec<SearchRowItem>),
    Error(String),
}

#[derive(Clone, PartialEq)]
struct SearchRowItem {
    title: Title,
    year: Option<String>,
}

fn map_search_results(items: &[TmdbMediaSummary], filter: SearchMediaFilter) -> Vec<SearchRowItem> {
    filter_summaries_by_kind(items, filter)
        .iter()
        .filter_map(|summary| {
            let (title, raw_date) = match summary.media_type.as_deref() {
                Some("tv") => (
                    map_tv_summary(summary).ok()?,
                    summary.first_air_date.as_deref(),
                ),
                Some("movie") => (
                    map_movie_summary(summary).ok()?,
                    summary.release_date.as_deref(),
                ),
                _ => return None,
            };
            let year = raw_date
                .and_then(|d| d.get(0..4))
                .filter(|y| y.len() == 4 && y.chars().all(|c| c.is_ascii_digit()))
                .map(ToOwned::to_owned);
            Some(SearchRowItem { title, year })
        })
        .collect()
}

fn route_parts(id: TitleId) -> (String, u64) {
    let kind = match id.kind {
        TitleKind::Tv => "tv".to_string(),
        TitleKind::Movie => "movie".to_string(),
    };
    (kind, id.tmdb_id)
}

fn tracking_label(state: TrackingState) -> &'static str {
    match state {
        TrackingState::Watching => "Watching",
        TrackingState::Planned => "Planned",
        TrackingState::Completed => "Done",
        TrackingState::Paused => "Paused",
        TrackingState::Dropped => "Dropped",
    }
}

#[component]
pub fn SearchScreen() -> Element {
    let mut state = use_context::<AppState>();
    let mut query = use_signal(String::new);
    let mut media_filter = use_signal(|| SearchMediaFilter::All);
    let mut raw_results = use_signal(Vec::<TmdbMediaSummary>::new);
    let mut phase = use_signal(|| SearchPhase::Idle);
    let mut search_seq = use_signal(|| 0_u64);
    let mut recent_searches = use_signal(load_recent_searches);
    let mut cached_entries = use_signal(load_search_cache);
    let mut offline_cached_hit = use_signal(|| false);

    let tracked_map = state.tracked.read();
    let current_query = query.read().clone();
    let active_filter = *media_filter.read();
    let recent_list = recent_searches.read().clone();

    let mut trigger_search = move |raw: String, filter_choice: SearchMediaFilter| {
        let trimmed = raw.trim().to_string();
        let next_seq = *search_seq.peek() + 1;
        search_seq.set(next_seq);
        offline_cached_hit.set(false);

        if trimmed.is_empty() {
            raw_results.set(Vec::new());
            phase.set(SearchPhase::Idle);
            return;
        }

        if *state.is_offline.peek() {
            let entries: Vec<CachedSearchEntry> = cached_entries.peek().clone();
            let offline_raw = lookup_offline_search(
                &trimmed,
                SearchMediaFilter::All,
                &entries,
                &state.titles.peek(),
            );
            raw_results.set(offline_raw.clone());
            offline_cached_hit.set(true);
            phase.set(SearchPhase::Loaded(map_search_results(
                &offline_raw,
                filter_choice,
            )));
            return;
        }

        phase.set(SearchPhase::Loading);
        let api = state.api_client();
        spawn(async move {
            #[cfg(target_arch = "wasm32")]
            {
                let promise = js_sys::Promise::new(&mut |resolve, _| {
                    if let Some(w) = web_sys::window() {
                        let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(
                            &resolve,
                            DEBOUNCE_MS,
                        );
                    }
                });
                let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
                if *search_seq.peek() != next_seq {
                    return;
                }
            }

            match api.search(&trimmed).await {
                Ok(resp) => {
                    if *search_seq.peek() == next_seq {
                        let now_ms = now_utc().timestamp_millis();
                        let updated_history =
                            push_recent_search(recent_searches.peek().clone(), &trimmed);
                        save_recent_searches(&updated_history);
                        recent_searches.set(updated_history);

                        let updated_cache = upsert_search_cache(
                            cached_entries.peek().clone(),
                            &trimmed,
                            resp.results.clone(),
                            now_ms,
                        );
                        save_search_cache(&updated_cache);
                        cached_entries.set(updated_cache);

                        raw_results.set(resp.results.clone());
                        let current_f = *media_filter.peek();
                        phase.set(SearchPhase::Loaded(map_search_results(
                            &resp.results,
                            current_f,
                        )));
                    }
                }
                Err(err) => {
                    if *search_seq.peek() == next_seq {
                        phase.set(SearchPhase::Error(err.user_message()));
                    }
                }
            }
        });
    };

    let preview_title_id = match &*phase.read() {
        SearchPhase::Loaded(items) => items.first().map(|item| item.title.id()),
        _ => None,
    };

    rsx! {
        div { class: "cue-split-layout",
            div { class: "cue-split-list",
                header { class: "cue-top-bar",
                    h1 { class: "cue-page-title", "Search" }
                    Link { to: Route::UpNext {}, class: "cue-text-link", "Done" }
                }

                OfflineBanner {}

                div { style: "margin-bottom: 10px;",
                    input {
                        r#type: "search",
                        class: "cue-input",
                        autofocus: true,
                        aria_label: "Search TV shows and movies",
                        placeholder: "Search TV shows and movies…",
                        value: "{current_query}",
                        oninput: move |evt| {
                            let val = evt.value();
                            query.set(val.clone());
                            trigger_search(val, *media_filter.peek());
                        },
                    }
                }

                div { class: "cue-chips", role: "group", aria_label: "Filter search results", style: "margin-bottom: 14px;",
                    for (opt, label) in [
                        (SearchMediaFilter::All, "All"),
                        (SearchMediaFilter::Tv, "TV"),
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
                                    onclick: move |_| {
                                        media_filter.set(opt);
                                        if matches!(&*phase.peek(), SearchPhase::Loaded(_)) {
                                            let mapped = map_search_results(&raw_results.peek(), opt);
                                            phase.set(SearchPhase::Loaded(mapped));
                                        }
                                    },
                                    "{label}"
                                }
                            }
                        }
                    }
                }

                if *offline_cached_hit.read() {
                    div { class: "cue-notice", role: "status",
                        "Showing offline cached matches."
                    }
                }

                match &*phase.read() {
                    SearchPhase::Idle => rsx! {
                        if !recent_list.is_empty() {
                            section { style: "margin-bottom: 18px;",
                                div { class: "cue-notice-row", style: "margin-bottom: 8px;",
                                    h2 { class: "cue-section-heading", style: "margin: 0;", "Recent searches" }
                                    button {
                                        r#type: "button",
                                        class: "cue-btn cue-btn-ghost cue-btn-sm",
                                        onclick: move |_| {
                                            clear_recent_searches_storage();
                                            recent_searches.set(Vec::new());
                                        },
                                        "Clear recent"
                                    }
                                }
                                div { class: "cue-mood-row",
                                    for term in recent_list {
                                        {
                                            let term_c = term.clone();
                                            rsx! {
                                                button {
                                                    key: "rec-{term}",
                                                    r#type: "button",
                                                    class: "cue-mood-pill",
                                                    onclick: move |_| {
                                                        query.set(term_c.clone());
                                                        trigger_search(term_c.clone(), *media_filter.peek());
                                                    },
                                                    "{term}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        div { class: "cue-empty",
                            p { "Type a show or movie name to add it to your list." }
                        }
                    },
                    SearchPhase::Loading => rsx! {
                        div { class: "cue-notice", role: "status", "Searching…" }
                    },
                    SearchPhase::Error(msg) => rsx! {
                        ErrorBanner {
                            message: msg.clone(),
                            on_retry: move |_| trigger_search(query.read().clone(), *media_filter.peek()),
                        }
                    },
                    SearchPhase::Loaded(items) if items.is_empty() => rsx! {
                        div { class: "cue-empty",
                            if *state.is_offline.read() {
                                p { "You’re offline and no cached matches exist for “{current_query}”." }
                            } else {
                                p { "No matching shows or movies found." }
                            }
                        }
                    },
                    SearchPhase::Loaded(items) => rsx! {
                        div { class: "cue-list",
                            for item in items {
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
                                    let title_for_watch = item.title.clone();
                                    let title_for_plan = item.title.clone();
                                    rsx! {
                                        div { key: "{kind_str}-{tmdb_id}", class: "cue-row",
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
                                                span { class: "cue-btn cue-btn-sm", "{tracking_label(st)}" }
                                            } else {
                                                div { style: "display: flex; gap: 6px; flex-shrink: 0;",
                                                    button {
                                                        r#type: "button",
                                                        class: "cue-btn cue-btn-accent cue-btn-sm",
                                                        onclick: move |_| state.track_title(title_for_watch.clone(), TrackingState::Watching),
                                                        "Watching"
                                                    }
                                                    button {
                                                        r#type: "button",
                                                        class: "cue-btn cue-btn-sm",
                                                        onclick: move |_| state.track_title(title_for_plan.clone(), TrackingState::Planned),
                                                        "Planned"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },
                }
            }

            div { class: "cue-split-detail",
                if let Some(tid) = preview_title_id {
                    TitleDetailBody { kind: tid.kind, id: tid.tmdb_id, embedded: true }
                } else {
                    div { class: "cue-empty",
                        p { "Search results preview here on wide screens." }
                    }
                }
            }
        }
    }
}
