//! Calendar screen: Monday–Sunday upcoming episodes week view plus local RFC 5545 `.ics` export.

use chrono::{Datelike, Duration};
use dioxus::prelude::*;

use cue_core::{build_calendar_week, collect_upcoming_entries, generate_ics, week_start_monday};

use crate::app::Route;
use crate::clock::{local_today, now_utc};
use crate::components::list_pane::DesktopListPane;
use crate::components::poster::Poster;
use crate::components::status_banner::OfflineBanner;
use crate::state::AppState;
use crate::transfer::trigger_download;

#[component]
pub fn CalendarScreen() -> Element {
    let state = use_context::<AppState>();
    let today = local_today();
    let current_monday = week_start_monday(today);
    let mut week_offset = use_signal(|| 0_i64);
    let mut export_notice = use_signal(|| None::<String>);

    let selected_monday = current_monday + Duration::weeks(*week_offset.read());
    let selected_sunday = selected_monday + Duration::days(6);

    let titles = state.titles.read();
    let tracked = state.tracked.read();
    let episodes = state.episodes.read();
    let watched = state.watched.read();

    let days = build_calendar_week(&titles, &tracked, &episodes, &watched, selected_monday);
    let upcoming_count = days.iter().map(|d| d.entries.len()).sum::<usize>();

    let on_export_ics = move |_| {
        let entries = collect_upcoming_entries(
            &state.titles.read(),
            &state.tracked.read(),
            &state.episodes.read(),
            &state.watched.read(),
            today,
            90,
        );
        if entries.is_empty() {
            export_notice.set(Some(
                "No upcoming episodes with air dates in the next 90 days.".to_string(),
            ));
            return;
        }
        let ics = generate_ics(&entries, now_utc());
        let filename = format!("cue-upcoming-{today}.ics");
        match trigger_download(&filename, "text/calendar;charset=utf-8", &ics) {
            Ok(()) => export_notice.set(Some(format!(
                "Exported {} upcoming episodes to {filename}.",
                entries.len()
            ))),
            Err(err) => export_notice.set(Some(err)),
        }
    };

    rsx! {
        div { class: "cue-split-layout",
            div { class: "cue-split-list cue-split-list-desktop-only",
                DesktopListPane { active_id: None }
            }
            div { class: "cue-split-detail cue-split-detail-always",
                header { class: "cue-top-bar",
                    div {
                        h1 { class: "cue-page-title", "Calendar" }
                        p { class: "cue-page-sub cue-num",
                            "{selected_monday} to {selected_sunday}"
                        }
                    }
                    button {
                        r#type: "button",
                        class: "cue-btn cue-btn-accent cue-btn-sm",
                        onclick: on_export_ics,
                        "Export .ics"
                    }
                }

                OfflineBanner {}

                if let Some(msg) = export_notice.read().clone() {
                    div { class: "cue-notice", role: "status", "{msg}" }
                }

                div { class: "cue-calendar-nav",
                    button {
                        r#type: "button",
                        class: "cue-btn cue-btn-sm",
                        onclick: move |_| {
                            let prev = *week_offset.peek() - 1;
                            week_offset.set(prev);
                        },
                        "← Previous week"
                    }
                    button {
                        r#type: "button",
                        class: if *week_offset.read() == 0 { "cue-btn cue-btn-accent cue-btn-sm" } else { "cue-btn cue-btn-sm" },
                        onclick: move |_| week_offset.set(0),
                        "This week"
                    }
                    button {
                        r#type: "button",
                        class: "cue-btn cue-btn-sm",
                        onclick: move |_| {
                            let next = *week_offset.peek() + 1;
                            week_offset.set(next);
                        },
                        "Next week →"
                    }
                }

                if upcoming_count == 0 {
                    div { class: "cue-empty",
                        p { "No tracked episodes air between {selected_monday} and {selected_sunday} in your saved seasons." }
                    }
                }

                div { class: "cue-calendar-days",
                    for day in days {
                        {
                            let is_today = day.date == today;
                            let day_cls = if is_today { "cue-card-box cue-cal-day is-today" } else { "cue-card-box cue-cal-day" };
                            let weekday_name = day.date.format("%A").to_string();
                            let day_date_str = day.date.to_string();
                            rsx! {
                                section { key: "{day_date_str}", class: "{day_cls}",
                                    div { class: "cue-cal-day-header",
                                        strong {
                                            if is_today {
                                                "Today · {weekday_name}"
                                            } else {
                                                "{weekday_name}"
                                            }
                                        }
                                        span { class: "cue-page-sub cue-num", "{day.date.month():02}/{day.date.day():02}" }
                                    }
                                    if day.entries.is_empty() {
                                        p { class: "cue-page-sub", "No scheduled episodes." }
                                    } else {
                                        div { class: "cue-list",
                                            for entry in day.entries {
                                                {
                                                    let tid = entry.title_id;
                                                    let badge = if entry.watched { "Watched" } else { "Upcoming" };
                                                    rsx! {
                                                        Link {
                                                            key: "{tid.tmdb_id}-{entry.season}-{entry.number}",
                                                            to: Route::EpisodeDetail {
                                                                id: tid.tmdb_id,
                                                                season: entry.season,
                                                                episode: entry.number,
                                                            },
                                                            class: "cue-row",
                                                            Poster {
                                                                title_id: tid,
                                                                name: entry.show_name.clone(),
                                                                poster_path: entry.poster_path.clone(),
                                                                tint: entry.tint.clone(),
                                                            }
                                                            div { class: "cue-row-info",
                                                                div { class: "cue-row-title", "{entry.show_name}" }
                                                                div { class: "cue-row-meta cue-num",
                                                                    "S{entry.season:02} E{entry.number:02} · {entry.episode_name}"
                                                                }
                                                            }
                                                            span { class: "cue-ep-badge", "{badge}" }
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
            }
        }
    }
}
