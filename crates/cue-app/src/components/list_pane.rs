//! Desktop left navigation list shown alongside detail screens on wide viewports (>= 900 px).

use dioxus::prelude::*;

use cue_core::{TitleId, TitleKind, TrackingState};

use crate::app::Route;
use crate::components::poster::Poster;
use crate::state::AppState;

fn route_parts(id: TitleId) -> (String, u64) {
    let kind = match id.kind {
        TitleKind::Tv => "tv".to_string(),
        TitleKind::Movie => "movie".to_string(),
    };
    (kind, id.tmdb_id)
}

fn state_label(state: TrackingState) -> &'static str {
    match state {
        TrackingState::Watching => "Watching",
        TrackingState::Planned => "Planned",
        TrackingState::Completed => "Done",
        TrackingState::Paused => "Paused",
        TrackingState::Dropped => "Dropped",
    }
}

#[component]
pub fn DesktopListPane(#[props(default)] active_id: Option<TitleId>) -> Element {
    let state = use_context::<AppState>();
    let titles_map = state.titles.read();
    let tracked_map = state.tracked.read();

    let mut items: Vec<_> = tracked_map
        .values()
        .filter_map(|tr| titles_map.get(&tr.title_id).map(|t| (tr.state, t.clone())))
        .collect();

    items.sort_by(|a, b| {
        let rank = |s: TrackingState| match s {
            TrackingState::Watching => 0_u8,
            TrackingState::Planned => 1,
            TrackingState::Paused => 2,
            TrackingState::Completed => 3,
            TrackingState::Dropped => 4,
        };
        rank(a.0)
            .cmp(&rank(b.0))
            .then_with(|| a.1.name.cmp(&b.1.name))
    });

    rsx! {
        aside { class: "cue-desktop-pane", aria_label: "Your titles",
            div { class: "cue-top-bar", style: "margin-bottom: 10px;",
                h2 { class: "cue-section-heading", style: "margin: 0;", "Your titles" }
                Link { to: Route::Library {}, class: "cue-text-link", "All" }
            }
            if items.is_empty() {
                p { class: "cue-page-sub", "No tracked titles saved yet." }
            } else {
                div { class: "cue-list",
                    for (tr_state, title) in items.into_iter().take(40) {
                        {
                            let id = title.id();
                            let (kind, tmdb_id) = route_parts(id);
                            let is_current = active_id == Some(id);
                            let cls = if is_current {
                                "cue-virtual-row cue-pane-item is-active"
                            } else {
                                "cue-virtual-row cue-pane-item"
                            };
                            rsx! {
                                Link {
                                    key: "pane-{kind}-{tmdb_id}",
                                    to: Route::TitleDetail { kind, id: tmdb_id },
                                    class: "{cls}",
                                    aria_current: if is_current { "true" } else { "" },
                                    Poster {
                                        title_id: id,
                                        name: title.name.clone(),
                                        poster_path: title.poster_path.clone(),
                                        tint: title.tint.clone(),
                                    }
                                    div { class: "cue-row-info",
                                        div { class: "cue-row-title", "{title.name}" }
                                        div { class: "cue-row-meta", "{state_label(tr_state)}" }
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
