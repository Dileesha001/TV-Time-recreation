//! About & Credits screen with approved TMDB attribution and open-source licenses.

use dioxus::prelude::*;

use crate::app::Route;
use crate::components::status_banner::OfflineBanner;

const TMDB_LOGO: Asset = asset!("/assets/tmdb-logo.svg");

#[component]
pub fn AboutScreen() -> Element {
    rsx! {
        header { class: "cue-top-bar",
            h1 { class: "cue-page-title", "About Cue" }
            Link { to: Route::You {}, class: "cue-text-link", "← You" }
        }

        OfflineBanner {}

        section { style: "margin-bottom: 24px;",
            h2 { class: "cue-about-brand", "Cue" }
            p { class: "cue-page-sub",
                "A fast, calm TV and movie tracker. Your watch list and history live on your own device with no accounts, no ads, and no tracking."
            }
        }

        section { class: "cue-card-box", style: "margin-bottom: 24px;",
            h2 { class: "cue-section-heading", style: "margin-top: 0;", "Catalog data" }
            div { class: "cue-tmdb-badge",
                img {
                    src: "{TMDB_LOGO}",
                    alt: "The Movie Database (TMDB)",
                    width: "96",
                    height: "69",
                    class: "cue-tmdb-logo",
                    decoding: "async",
                }
            }
            p { class: "cue-page-sub",
                "This product uses TMDB and the TMDB APIs but is not endorsed, certified, or otherwise approved by TMDB."
            }
            p { class: "cue-page-sub", style: "margin-top: 8px;",
                "Streaming and purchase watch options are sourced from "
                a {
                    href: "https://www.justwatch.com/",
                    target: "_blank",
                    rel: "noopener noreferrer",
                    class: "cue-text-link",
                    "JustWatch"
                }
                " via TMDB."
            }
            p { class: "cue-page-sub", style: "margin-top: 8px;",
                "Optional IMDb ratings are fetched via the "
                a {
                    href: "https://www.omdbapi.com/",
                    target: "_blank",
                    rel: "noopener noreferrer",
                    class: "cue-text-link",
                    "OMDb API"
                }
                "."
            }
        }

        section {
            h2 { class: "cue-section-heading", "Open source & fonts" }
            p { class: "cue-page-sub",
                "Cue is open-source software licensed under the MIT License. Typography is self-hosted offline using Bricolage Grotesque and Atkinson Hyperlegible Next under the SIL Open Font License 1.1."
            }
        }
    }
}
