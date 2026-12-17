//! Root Dioxus component, router, and theme host.

use dioxus::prelude::*;

use cue_core::ThemePreference;

use crate::crash::CrashFallback;
use crate::pwa::sync_document_theme;
use crate::state::AppState;
use crate::styles::build_stylesheet;

mod route_def {
    // `dioxus-router-macro 0.7.10` emits an internal `unreachable_code` pattern
    // on sibling generated `impl` items under newer `rustc` versions.
    #![allow(unreachable_code)]

    use dioxus::prelude::*;

    use crate::components::shell::AppShell;
    use crate::screens::about::AboutScreen as About;
    use crate::screens::calendar::CalendarScreen as Calendar;
    use crate::screens::discover::DiscoverScreen as Discover;
    use crate::screens::episode::EpisodeDetailScreen as EpisodeDetail;
    use crate::screens::import::ImportScreen as Import;
    use crate::screens::library::LibraryScreen as Library;
    use crate::screens::lists::ListsScreen as Lists;
    use crate::screens::search::SearchScreen as Search;
    use crate::screens::series_end::SeriesEndScreen as SeriesEnd;
    use crate::screens::stats::StatsScreen as Stats;
    use crate::screens::sync::SyncScreen as Sync;
    use crate::screens::title::TitleDetailScreen as TitleDetail;
    use crate::screens::up_next::UpNextScreen as UpNext;
    use crate::screens::you::YouScreen as You;

    /// Client-side routes for the 4 tabs plus Search, Title detail, and About/Credits pages.
    #[derive(Routable, Clone, PartialEq)]
    pub enum Route {
        #[layout(AppShell)]
        #[route("/")]
        UpNext {},
        #[route("/library")]
        Library {},
        #[route("/lists")]
        Lists {},
        #[route("/calendar")]
        Calendar {},
        #[route("/stats")]
        Stats {},
        #[route("/discover")]
        Discover {},
        #[route("/you")]
        You {},
        #[route("/search")]
        Search {},
        #[route("/title/:kind/:id")]
        TitleDetail { kind: String, id: u64 },
        #[route("/title/tv/:id/s/:season/e/:episode")]
        EpisodeDetail { id: u64, season: u32, episode: u32 },
        #[route("/title/tv/:id/status")]
        SeriesEnd { id: u64 },
        #[route("/about")]
        About {},
        #[route("/import")]
        Import {},
        #[route("/sync")]
        Sync {},
        #[end_layout]
        #[route("/:..segments")]
        NotFound { segments: Vec<String> },
    }

    #[component]
    fn NotFound(segments: Vec<String>) -> Element {
        let _ = segments;
        rsx! {
            div { class: "cue-app-frame",
                div { class: "cue-empty",
                    p { "Page not found." }
                    div { style: "margin-top: 14px;",
                        Link { to: Route::UpNext {}, class: "cue-btn cue-btn-accent", "Go to Next" }
                    }
                }
            }
        }
    }
}

pub use route_def::Route;

#[component]
pub fn App() -> Element {
    let state = AppState::use_init();
    use_context_provider(|| state);

    let pref = state.settings.read().theme;
    let theme_attr = match pref {
        ThemePreference::System => "system",
        ThemePreference::Dark => "dark",
        ThemePreference::Light => "light",
    };

    use_effect(move || {
        let current_pref = state.settings.read().theme;
        sync_document_theme(current_pref);
    });

    let css = use_memo(build_stylesheet);

    rsx! {
        style { "{css}" }
        div {
            class: "cue-theme-root",
            "data-theme": "{theme_attr}",
            ErrorBoundary {
                handle_error: move |errors| rsx! { CrashFallback { errors } },
                Router::<Route> {}
            }
        }
    }
}
