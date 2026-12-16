//! Stats screen: local watch totals, hours/minutes, top genres, and yearly recap.

use dioxus::prelude::*;

use cue_core::{RuntimeUnits, compute_watch_stats, format_watch_duration};

use crate::app::Route;
use crate::components::list_pane::DesktopListPane;
use crate::components::status_banner::OfflineBanner;
use crate::state::AppState;

#[component]
pub fn StatsScreen() -> Element {
    let state = use_context::<AppState>();
    let titles = state.titles.read();
    let tracked = state.tracked.read();
    let episodes = state.episodes.read();
    let watched = state.watched.read();
    let units = state.settings.read().units;

    let stats = compute_watch_stats(&titles, &tracked, &episodes, &watched);
    let duration_label = format_watch_duration(stats.total_minutes, RuntimeUnits::HoursAndMinutes);
    let max_genre_count = stats
        .top_genres
        .first()
        .map(|g| g.watch_count)
        .unwrap_or(1)
        .max(1);

    rsx! {
        div { class: "cue-split-layout",
            div { class: "cue-split-list cue-split-list-desktop-only",
                DesktopListPane { active_id: None }
            }
            div { class: "cue-split-detail cue-split-detail-always",
                header { class: "cue-top-bar",
                    div {
                        h1 { class: "cue-page-title", "Watch stats" }
                        p { class: "cue-page-sub", "Computed privately on this device from your watch history." }
                    }
                    Link { to: Route::You {}, class: "cue-text-link", "← You" }
                }

                OfflineBanner {}

                if stats.episodes_watched == 0 && stats.movies_watched == 0 {
                    div { class: "cue-empty",
                        p { "Mark episodes or movies watched to see your time watched, top genres, and yearly recap." }
                    }
                } else {
                    section { class: "cue-stats-grid", aria_label: "Summary totals",
                        div { class: "cue-card-box cue-stat-card",
                            div { class: "cue-stat-value cue-num", "{stats.episodes_watched}" }
                            div { class: "cue-page-sub", "Episodes watched" }
                        }
                        div { class: "cue-card-box cue-stat-card",
                            div { class: "cue-stat-value cue-num", "{stats.movies_watched}" }
                            div { class: "cue-page-sub", "Movies watched" }
                        }
                        div { class: "cue-card-box cue-stat-card",
                            div { class: "cue-stat-value cue-num", "{duration_label}" }
                            div { class: "cue-page-sub cue-num", "{stats.total_minutes} min total" }
                        }
                        div { class: "cue-card-box cue-stat-card",
                            div { class: "cue-stat-value cue-num", "{stats.completed_titles}" }
                            div { class: "cue-page-sub", "Completed titles" }
                        }
                    }

                    section { style: "margin-top: 24px;",
                        h2 { class: "cue-section-heading", "Top genres" }
                        if stats.top_genres.is_empty() {
                            div { class: "cue-card-box",
                                p { class: "cue-page-sub",
                                    "Open any tracked show or movie once online to cache its genres for your stats."
                                }
                            }
                        } else {
                            div { class: "cue-card-box cue-genre-list",
                                for g in stats.top_genres {
                                    {
                                        let pct = (g.watch_count * 100) / max_genre_count;
                                        let g_time = format_watch_duration(g.minutes, units);
                                        rsx! {
                                            div { key: "{g.name}", class: "cue-genre-item",
                                                div { class: "cue-notice-row",
                                                    strong { "{g.name}" }
                                                    span { class: "cue-page-sub cue-num",
                                                        "{g.watch_count} watches · {g.title_count} titles · {g_time}"
                                                    }
                                                }
                                                div { class: "cue-progress-track", style: "flex: none; width: 100%;",
                                                    div { class: "cue-progress-fill", style: "width: {pct}%;" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    section { style: "margin-top: 24px;",
                        h2 { class: "cue-section-heading", "Yearly recap" }
                        div { style: "display: flex; flex-direction: column; gap: 10px;",
                            for recap in stats.yearly_recap {
                                {
                                    let time_str = format_watch_duration(recap.minutes_watched, RuntimeUnits::HoursAndMinutes);
                                    rsx! {
                                        div { key: "{recap.year}", class: "cue-card-box cue-notice-row",
                                            div {
                                                strong { class: "cue-num", style: "font-size: var(--fs-20);", "{recap.year}" }
                                                p { class: "cue-page-sub cue-num",
                                                    "{recap.episodes_watched} episodes · {recap.movies_watched} movies"
                                                }
                                            }
                                            span { class: "cue-rating-pill cue-num", "{time_str}" }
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
}
