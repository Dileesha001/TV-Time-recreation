//! Fixed-aspect poster thumbnail with tint placeholder to avoid layout shifts.

use dioxus::prelude::*;

use cue_core::TitleId;

use crate::api::tmdb_image_url;
use crate::sanitize::safe_hex_color;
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
        .as_deref()
        .and_then(safe_hex_color)
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| fallback_tint_for_id(props.title_id));
    let (width_attr, height_attr, class) = if props.large {
        ("84", "126", "cue-poster cue-poster-lg")
    } else {
        ("44", "66", "cue-poster")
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
                    width: "{width_attr}",
                    height: "{height_attr}",
                    loading: "lazy",
                    decoding: "async",
                }
            } else {
                span { class: "cue-poster-placeholder", aria_hidden: "true", "{initial}" }
            }
        }
    }
}
