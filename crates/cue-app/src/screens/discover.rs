//! Discover tab placeholder (trending and recommendations arrive in Phase 4).

use dioxus::prelude::*;

use crate::app::Route;
use crate::components::status_banner::{ErrorBanner, OfflineBanner};
use crate::state::AppState;

#[component]
pub fn DiscoverScreen() -> Element {
    let mut state = use_context::<AppState>();
    let global_error = state.last_error.read().clone();

    rsx! {
        header { class: "cue-top-bar",
            h1 { class: "cue-page-title", "Discover" }
            Link { to: Route::Search {}, class: "cue-text-link", "Search" }
        }

        OfflineBanner {}

        if let Some(err) = global_error {
            ErrorBanner {
                message: err,
                on_dismiss: move |_| state.clear_error(),
            }
        }

        div { class: "cue-empty",
            p { "Use Search to find shows and movies while weekly trending feeds are prepared." }
            div { style: "margin-top: 14px;",
                Link { to: Route::Search {}, class: "cue-btn cue-btn-accent", "Search titles" }
            }
        }
    }
}
