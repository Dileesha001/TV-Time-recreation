//! Persistent 4-tab application shell wrapping routed screens, update bar, safety notices, and Undo bar.

use dioxus::prelude::*;

use cue_core::export_store_to_json;

use crate::app::Route;
use crate::clock::{local_today, now_utc};
use crate::components::undo_bar::UndoBar;
use crate::pwa::trigger_sw_update;
use crate::state::AppState;
use crate::storage_safety::should_show_export_reminder;
use crate::transfer::{json_backup_filename, trigger_download};

#[component]
pub fn AppShell() -> Element {
    let mut state = use_context::<AppState>();
    let current = use_route::<Route>();
    let notice = state.storage_notice.read().clone();
    let pwa_status = *state.pwa.read();
    let settings = state.settings.read().clone();
    let storage_health = *state.storage_health.read();
    let low_storage_dismissed = *state.low_storage_dismissed.read();
    let mut export_feedback = use_signal(|| None::<String>);

    let has_user_data = !state.tracked.read().is_empty() || !state.watched.read().is_empty();
    let oldest_tracked_at = state.tracked.read().values().map(|t| t.added_at).min();

    let show_low_storage =
        !settings.quiet_mode && storage_health.low_storage && !low_storage_dismissed;
    let show_export_reminder = *state.initialized.read()
        && should_show_export_reminder(
            has_user_data,
            settings.last_exported_at,
            settings.export_reminder_dismissed_at,
            oldest_tracked_at,
            settings.quiet_mode,
            now_utc(),
        );

    let trigger_quick_export = move |_| {
        export_feedback.set(None);
        let store = state.store.read().clone();
        spawn(async move {
            match export_store_to_json(&store, now_utc()).await {
                Ok(json) => {
                    let filename = json_backup_filename(local_today());
                    match trigger_download(&filename, "application/json", &json) {
                        Ok(()) => {
                            state.record_export_now();
                            export_feedback.set(Some(format!("Saved {filename}.")));
                        }
                        Err(err) => export_feedback.set(Some(err)),
                    }
                }
                Err(err) => {
                    export_feedback.set(Some(format!("Couldn’t export JSON ({err}).")));
                }
            }
        });
    };

    let is_next = matches!(current, Route::UpNext {} | Route::Calendar {});
    let is_library = matches!(current, Route::Library {} | Route::Lists {});
    let is_discover = matches!(current, Route::Discover {});
    let is_you = matches!(
        current,
        Route::You {} | Route::Stats {} | Route::About {} | Route::Import {} | Route::Sync {}
    );
    let today_count = if settings.quiet_mode {
        0
    } else {
        state.airing_today_count(local_today())
    };

    rsx! {
        a { href: "#main-content", class: "cue-skip-link", "Skip to content" }

        div { class: "cue-app-frame",
            if pwa_status.update_ready {
                div { class: "cue-update-bar", role: "status", aria_live: "polite",
                    span { "Update available." }
                    button {
                        r#type: "button",
                        class: "cue-btn cue-btn-accent cue-btn-sm",
                        onclick: move |_| trigger_sw_update(),
                        "Reload"
                    }
                }
            }

            if let Some(msg) = notice {
                div { class: "cue-notice", role: "status", "{msg}" }
            }

            if show_low_storage {
                div { class: "cue-notice cue-notice-error", role: "status",
                    div { class: "cue-notice-row",
                        p { "Browser storage is running low. Export a backup so your list stays safe." }
                        div { style: "display: flex; gap: 6px; flex-shrink: 0;",
                            button {
                                r#type: "button",
                                class: "cue-btn cue-btn-accent cue-btn-sm",
                                onclick: trigger_quick_export,
                                "Export JSON"
                            }
                            button {
                                r#type: "button",
                                class: "cue-btn cue-btn-ghost cue-btn-sm",
                                aria_label: "Dismiss storage warning",
                                onclick: move |_| state.dismiss_low_storage_warning(),
                                "×"
                            }
                        }
                    }
                }
            } else if show_export_reminder {
                div { class: "cue-notice", role: "status",
                    div { class: "cue-notice-row",
                        p { "Monthly check-in: export a backup copy of your Cue list." }
                        div { style: "display: flex; gap: 6px; flex-shrink: 0; flex-wrap: wrap;",
                            button {
                                r#type: "button",
                                class: "cue-btn cue-btn-accent cue-btn-sm",
                                onclick: trigger_quick_export,
                                "Export JSON"
                            }
                            button {
                                r#type: "button",
                                class: "cue-btn cue-btn-ghost cue-btn-sm",
                                onclick: move |_| state.dismiss_export_reminder(),
                                "Remind later"
                            }
                        }
                    }
                }
            }

            if let Some(msg) = export_feedback.read().clone() {
                div { class: "cue-notice", role: "status", "{msg}" }
            }

            main {
                id: "main-content",
                tabindex: "-1",
                Outlet::<Route> {}
            }
        }
        UndoBar {}
        nav {
            class: "cue-bottom-nav",
            aria_label: "Primary",
            div { class: "cue-rail-brand", aria_hidden: "true", "Cue" }
            div { class: "cue-bottom-nav-inner",
                Link {
                    to: Route::UpNext {},
                    class: "cue-nav-tab",
                    aria_current: if is_next { "page" } else { "" },
                    "Next"
                    if today_count > 0 {
                        span { class: "cue-nav-badge cue-num", "{today_count}" }
                    }
                }
                Link {
                    to: Route::Library {},
                    class: "cue-nav-tab",
                    aria_current: if is_library { "page" } else { "" },
                    "Library"
                }
                Link {
                    to: Route::Discover {},
                    class: "cue-nav-tab",
                    aria_current: if is_discover { "page" } else { "" },
                    "Discover"
                }
                Link {
                    to: Route::You {},
                    class: "cue-nav-tab",
                    aria_current: if is_you { "page" } else { "" },
                    "You"
                }
            }
        }
    }
}
