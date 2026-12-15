//! Persistent 4-tab application shell wrapping routed screens and the Undo bar.

use dioxus::prelude::*;

use crate::app::Route;
use crate::components::undo_bar::UndoBar;
use crate::state::AppState;

#[component]
pub fn AppShell() -> Element {
    let state = use_context::<AppState>();
    let current = use_route::<Route>();
    let notice = state.storage_notice.read().clone();

    let is_next = matches!(current, Route::UpNext {});
    let is_library = matches!(current, Route::Library {});
    let is_discover = matches!(current, Route::Discover {});
    let is_you = matches!(current, Route::You {});

    rsx! {
        div { class: "cue-app-frame",
            if let Some(msg) = notice {
                div { class: "cue-notice", role: "status", "{msg}" }
            }
            main {
                Outlet::<Route> {}
            }
        }
        UndoBar {}
        nav {
            class: "cue-bottom-nav",
            aria_label: "Primary",
            div { class: "cue-bottom-nav-inner",
                Link {
                    to: Route::UpNext {},
                    class: "cue-nav-tab",
                    aria_current: if is_next { "page" } else { "" },
                    "Next"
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
