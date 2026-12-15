//! Fixed-aspect poster thumbnail with tint placeholder to avoid layout shifts.

use dioxus::prelude::*;

use cue_core::TitleId;

use crate::api::tmdb_image_url;
use crate::tint::fallback_tint_for_id;

#[derive(Props, Clone, PartialEq)]
pub struct PosterProps {
    pub title_id: TitleId,
    pub name: String,
    pub poster_path: Option<String>,
    pub tint: Option<String>,
    #[props(default = "w92")]
    pub size: &'static str,
    #[props(default = false)]
    pub large: bool,
}

#[component]
pub fn Poster(props: PosterProps) -> Element {
    let bg = props
        .tint
        .clone()
        .unwrap_or_else(|| fallback_tint_for_id(props.title_id));
    let class = if props.large {
        "cue-poster cue-poster-lg"
    } else {
        "cue-poster"
    };
    let initial = props
        .name
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".to_string());

    let url = tmdb_image_url(props.size, props.poster_path.as_deref());

    rsx! {
        div {
            class: "{class}",
            style: "background: {bg};",
            if let Some(src) = url {
                img {
                    src: "{src}",
                    alt: "{props.name} poster",
                    loading: "lazy",
                }
            } else {
                span { class: "cue-poster-placeholder", aria_hidden: "true", "{initial}" }
            }
        }
    }
}
