//! Five-second bottom Undo banner for reversible tracking and watch actions.

use dioxus::prelude::*;

use crate::state::AppState;

#[component]
pub fn UndoBar() -> Element {
    let mut state = use_context::<AppState>();
    let banner = state.undo.read().clone();

    let Some(active) = banner else {
        return rsx! {};
    };

    rsx! {
        div {
            class: "cue-undo-bar",
            role: "status",
            aria_live: "polite",
            span { "{active.label}" }
            div { style: "display: flex; align-items: center; gap: 6px;",
                button {
                    r#type: "button",
                    class: "cue-undo-btn",
                    onclick: move |_| state.undo_last(),
                    "Undo"
                }
                button {
                    r#type: "button",
                    class: "cue-btn cue-btn-ghost cue-btn-sm",
                    aria_label: "Dismiss",
                    onclick: move |_| state.dismiss_undo(),
                    "×"
                }
            }
        }
    }
}
