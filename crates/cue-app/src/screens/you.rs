//! You tab: theme selector (System / Dark / Light) and local storage summary.

use dioxus::prelude::*;

use cue_core::ThemePreference;

use crate::state::AppState;

#[component]
pub fn YouScreen() -> Element {
    let mut state = use_context::<AppState>();
    let current_theme = state.settings.read().theme;
    let tracked_count = state.tracked.read().len();
    let watched_count = state.watched.read().len();

    rsx! {
        header { class: "cue-top-bar",
            h1 { class: "cue-page-title", "You" }
        }

        section { style: "margin-bottom: 24px;",
            h2 { class: "cue-section-heading", "Appearance" }
            div { style: "display: flex; gap: 8px; flex-wrap: wrap;",
                for (pref, label) in [
                    (ThemePreference::System, "System"),
                    (ThemePreference::Dark, "Dark (Harbor)"),
                    (ThemePreference::Light, "Light (Paper)"),
                ] {
                    {
                        let active = current_theme == pref;
                        let class = if active { "cue-btn cue-btn-accent" } else { "cue-btn" };
                        rsx! {
                            button {
                                key: "{label}",
                                r#type: "button",
                                aria_pressed: if active { "true" } else { "false" },
                                class: "{class}",
                                onclick: move |_| state.set_theme(pref),
                                "{label}"
                            }
                        }
                    }
                }
            }
        }

        section {
            h2 { class: "cue-section-heading", "On this device" }
            p { class: "cue-page-sub cue-num",
                "{tracked_count} tracked titles · {watched_count} watched entries stored locally."
            }
        }
    }
}
