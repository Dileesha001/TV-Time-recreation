//! Discover tab placeholder (trending and recommendations arrive in Phase 4).

use dioxus::prelude::*;

use crate::app::Route;

#[component]
pub fn DiscoverScreen() -> Element {
    rsx! {
        header { class: "cue-top-bar",
            h1 { class: "cue-page-title", "Discover" }
            Link { to: Route::Search {}, class: "cue-text-link", "Search" }
        }
        div { class: "cue-empty",
            p { "Use Search to find shows and movies while weekly trending feeds are prepared." }
            div { style: "margin-top: 14px;",
                Link { to: Route::Search {}, class: "cue-btn cue-btn-accent", "Search titles" }
            }
        }
    }
}
