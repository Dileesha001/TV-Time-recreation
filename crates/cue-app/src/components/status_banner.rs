//! Shared offline, error, and empty-state copy matching the Cue blueprint.

use dioxus::prelude::*;

use crate::state::AppState;

pub const COPY_OFFLINE: &str =
    "You’re offline. Your list is available; new episodes will update when you reconnect.";
pub const COPY_LOAD_ERROR: &str = "Couldn’t load episodes. Try again, or open your saved copy.";
pub const COPY_EMPTY_UP_NEXT: &str = "Nothing queued. Add a show to see what’s next.";

/// Calm offline notice shown across screens whenever the browser reports no connection.
#[component]
pub fn OfflineBanner() -> Element {
    let state = use_context::<AppState>();
    if !*state.is_offline.read() {
        return rsx! {};
    }

    rsx! {
        div { class: "cue-notice", role: "status",
            "{COPY_OFFLINE}"
        }
    }
}

/// Reusable alert banner for storage or network errors with an optional Retry/Dismiss control.
#[component]
pub fn ErrorBanner(
    message: String,
    #[props(default)] on_retry: Option<EventHandler<()>>,
    #[props(default)] on_dismiss: Option<EventHandler<()>>,
) -> Element {
    rsx! {
        div { class: "cue-notice cue-notice-error", role: "alert",
            div { class: "cue-notice-row",
                p { "{message}" }
                div { style: "display: flex; gap: 6px; flex-shrink: 0;",
                    if let Some(retry) = on_retry {
                        button {
                            r#type: "button",
                            class: "cue-btn cue-btn-sm",
                            onclick: move |_| retry.call(()),
                            "Try again"
                        }
                    }
                    if let Some(dismiss) = on_dismiss {
                        button {
                            r#type: "button",
                            class: "cue-btn cue-btn-ghost cue-btn-sm",
                            aria_label: "Dismiss error",
                            onclick: move |_| dismiss.call(()),
                            "×"
                        }
                    }
                }
            }
        }
    }
}
