//! Title detail screen: flat poster-tint header, status controls, season chips, and episode ticks.

use std::collections::{BTreeMap, BTreeSet};

use dioxus::core::spawn_forever;
use dioxus::prelude::*;

use cue_core::{
    Episode, RegionWatchProviders, SeasonKey, TitleId, TitleKind, TitleStatus, TrackingState,
    WatchProvider, calculate_title_progress, should_show_season_rating_prompt,
};

use crate::api::{ApiClientError, tmdb_image_url};
use crate::app::Route;
use crate::clock::local_today;
use crate::components::list_pane::DesktopListPane;
use crate::components::poster::Poster;
use crate::components::status_banner::{COPY_LOAD_ERROR, ErrorBanner, OfflineBanner};
use crate::components::tick::TickButton;
use crate::sanitize::{safe_hex_color, safe_https_url};
use crate::screens::episode::format_tmdb_rating;
use crate::screens::series_end::{is_final_aired_episode, season_finishes_aired_episodes};
use crate::state::AppState;
use crate::tint::fallback_tint_for_id;

/// Validates an IMDb ID (`tt...`) and builds a canonical IMDb title URL.
pub fn imdb_url(imdb_id: &str) -> Option<String> {
    let trimmed = imdb_id.trim();
    if trimmed.starts_with("tt")
        && trimmed.len() >= 4
        && trimmed[2..].bytes().all(|b| b.is_ascii_digit())
    {
        Some(format!("https://www.imdb.com/title/{trimmed}/"))
    } else {
        None
    }
}

/// Picks the best watch provider group for `preferred_region`, falling back to `"US"`,
/// then the first available region with listings.
pub fn select_watch_providers<'a>(
    providers: &'a BTreeMap<String, RegionWatchProviders>,
    preferred_region: &str,
) -> Option<(&'a str, &'a RegionWatchProviders)> {
    let pref = preferred_region.trim().to_ascii_uppercase();
    if !pref.is_empty()
        && let Some((k, v)) = providers.get_key_value(&pref)
        && !v.is_empty()
    {
        return Some((k.as_str(), v));
    }
    if pref != "US"
        && let Some((k, v)) = providers.get_key_value("US")
        && !v.is_empty()
    {
        return Some((k.as_str(), v));
    }
    providers
        .iter()
        .find(|(_, v)| !v.is_empty())
        .map(|(k, v)| (k.as_str(), v))
}

fn actor_initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

fn render_provider_group(label: &str, list: &[WatchProvider]) -> Element {
    if list.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "cue-provider-group",
            span { class: "cue-page-sub", "{label}" }
            div { class: "cue-provider-chips",
                for provider in list {
                    {
                        let pname = provider.name.clone();
                        let logo = tmdb_image_url("w92", provider.logo_path.as_deref());
                        rsx! {
                            div { key: "{label}-{pname}", class: "cue-provider-chip",
                                if let Some(url) = logo {
                                    img {
                                        src: "{url}",
                                        alt: "{pname}",
                                        width: "22",
                                        height: "22",
                                        class: "cue-provider-logo",
                                        loading: "lazy",
                                        decoding: "async",
                                    }
                                }
                                span { "{pname}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn parse_kind(raw: &str) -> Option<TitleKind> {
    match raw {
        "tv" => Some(TitleKind::Tv),
        "movie" => Some(TitleKind::Movie),
        _ => None,
    }
}

fn status_label(status: TitleStatus) -> &'static str {
    match status {
        TitleStatus::ReturningSeries => "Returning series",
        TitleStatus::InProduction => "In production",
        TitleStatus::Planned => "Planned",
        TitleStatus::Ended => "Ended",
        TitleStatus::Canceled => "Canceled",
        TitleStatus::Released => "Released",
        TitleStatus::Unknown => "Status unknown",
    }
}

fn tracking_from_str(raw: &str) -> TrackingState {
    match raw {
        "watching" => TrackingState::Watching,
        "planned" => TrackingState::Planned,
        "completed" => TrackingState::Completed,
        "paused" => TrackingState::Paused,
        "dropped" => TrackingState::Dropped,
        _ => TrackingState::Watching,
    }
}

fn tracking_to_str(state: TrackingState) -> &'static str {
    match state {
        TrackingState::Watching => "watching",
        TrackingState::Planned => "planned",
        TrackingState::Completed => "completed",
        TrackingState::Paused => "paused",
        TrackingState::Dropped => "dropped",
    }
}

#[component]
pub fn TitleDetailScreen(kind: String, id: u64) -> Element {
    let Some(parsed_kind) = parse_kind(&kind) else {
        return rsx! {
            div { class: "cue-notice", role: "alert",
                p { "Invalid title address." }
                div { style: "margin-top: 10px;",
                    Link { to: Route::UpNext {}, class: "cue-btn", "Back to Next" }
                }
            }
        };
    };

    let active_id = TitleId::new(parsed_kind, id);
    rsx! {
        div { class: "cue-split-layout",
            div { class: "cue-split-list cue-split-list-desktop-only",
                DesktopListPane { active_id: Some(active_id) }
            }
            div { class: "cue-split-detail cue-split-detail-always",
                TitleDetailBody { kind: parsed_kind, id, embedded: false }
            }
        }
    }
}

/// Reusable title detail body used both on `/title/:kind/:id` and inside wide-screen split panes.
#[component]
pub fn TitleDetailBody(
    kind: TitleKind,
    id: u64,
    #[props(default = false)] embedded: bool,
) -> Element {
    let mut state = use_context::<AppState>();
    let nav = use_navigator();
    let parsed_kind = kind;
    let title_id = TitleId::new(parsed_kind, id);
    let mut refresh_error = use_signal(|| None::<String>);
    let mut refresh_was_offline = use_signal(|| false);
    let mut refreshing = use_signal(|| false);
    let mut selected_season = use_signal(|| None::<u32>);
    let mut fetched_for = use_signal(|| None::<TitleId>);
    let mut active_feedback_id = use_signal(|| None::<TitleId>);
    let mut draft_title_rating = use_signal(|| None::<u8>);
    let mut draft_title_note = use_signal(String::new);
    let mut draft_season_key = use_signal(|| None::<SeasonKey>);
    let mut draft_season_rating = use_signal(|| None::<u8>);

    use_effect(move || {
        if *fetched_for.peek() == Some(title_id) {
            return;
        }
        fetched_for.set(Some(title_id));
        selected_season.set(None);
        refresh_error.set(None);
        refresh_was_offline.set(false);
        refreshing.set(true);

        let mut st = state;
        spawn(async move {
            let res = st.refresh_title_from_api(title_id).await;
            refreshing.set(false);
            if let Err(err) = res {
                refresh_was_offline.set(matches!(err, ApiClientError::Offline));
                refresh_error.set(Some(err.user_message()));
            }
        });
    });

    let title_opt = state.titles.read().get(&title_id).cloned();
    let tracked_opt = state.tracked.read().get(&title_id).cloned();
    let episodes = state
        .episodes
        .read()
        .get(&title_id)
        .cloned()
        .unwrap_or_default();
    let watched_for_title: Vec<_> = state
        .watched
        .read()
        .iter()
        .filter(|w| w.title_id == title_id)
        .cloned()
        .collect();

    let Some(title) = title_opt else {
        return rsx! {
            if !embedded {
                header { class: "cue-top-bar",
                    Link { to: Route::UpNext {}, class: "cue-text-link", "← Back" }
                }
            }
            if *refreshing.read() {
                div { class: "cue-notice", role: "status", "Loading title…" }
            } else if let Some(err_msg) = refresh_error.read().clone() {
                div { class: "cue-notice", role: "alert",
                    p { "{err_msg}" }
                }
            } else {
                div { class: "cue-empty", p { "Title not found in saved data." } }
            }
        };
    };

    let header_tint = title
        .tint
        .as_deref()
        .and_then(safe_hex_color)
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| fallback_tint_for_id(title_id));
    let kind_slug = match parsed_kind {
        TitleKind::Tv => "tv".to_string(),
        TitleKind::Movie => "movie".to_string(),
    };
    let year_part = title
        .first_air_date
        .map(|d| d.format("%Y").to_string())
        .unwrap_or_else(|| "Year TBA".to_string());
    let kind_label = match title.kind {
        TitleKind::Tv => "TV",
        TitleKind::Movie => "Movie",
    };
    let today = local_today();
    let progress = calculate_title_progress(&title, &episodes, &watched_for_title, today);

    let mut seasons_map: BTreeMap<u32, Vec<Episode>> = BTreeMap::new();
    for ep in &episodes {
        seasons_map.entry(ep.season).or_default().push(ep.clone());
    }
    let season_numbers: Vec<u32> = seasons_map.keys().copied().collect();
    let active_season = selected_season
        .read()
        .filter(|s| seasons_map.contains_key(s))
        .or_else(|| {
            season_numbers
                .iter()
                .copied()
                .find(|&s| s > 0)
                .or_else(|| season_numbers.first().copied())
        });

    let watched_set: BTreeSet<(u32, u32)> = watched_for_title
        .iter()
        .map(|w| (w.season, w.number))
        .collect();
    let feedback_map = state.episode_feedback.read().clone();
    let season_feedback_map = state.season_feedback.read().clone();
    let custom_lists = state.custom_lists.read().clone();
    let quiet_mode = state.settings.read().quiet_mode;

    let saved_title_rating = tracked_opt.as_ref().and_then(|t| t.rating);
    let saved_title_note = tracked_opt.as_ref().and_then(|t| t.note.clone());
    if *active_feedback_id.peek() != Some(title_id) {
        active_feedback_id.set(Some(title_id));
        draft_title_rating.set(saved_title_rating);
        draft_title_note.set(saved_title_note.clone().unwrap_or_default());
    }

    let movie_watched = !watched_for_title.is_empty();
    let movie_release_label = title
        .first_air_date
        .map(|d| format!("Release date: {d}"))
        .unwrap_or_else(|| "Release date: TBA".to_string());

    let title_for_add = title.clone();
    let title_for_planned = title.clone();
    let err_banner = refresh_error.read().clone();
    let preferred_region = state.settings.read().region.clone();
    let details = &title.details;
    let imdb_link = details.imdb_id.as_deref().and_then(imdb_url);
    let selected_providers = select_watch_providers(&details.watch_providers, &preferred_region);
    let has_any_details = details.overview.is_some()
        || details.imdb_rating_tenths.is_some()
        || details.tmdb_rating_tenths.is_some()
        || imdb_link.is_some()
        || !details.directors.is_empty()
        || !details.creators.is_empty()
        || !details.networks.is_empty()
        || !details.cast.is_empty()
        || selected_providers.is_some();

    let banner_class = if embedded {
        "cue-title-banner is-embedded"
    } else {
        "cue-title-banner"
    };

    rsx! {
        section {
            class: "{banner_class}",
            style: "background: {header_tint};",
            div { class: "cue-title-banner-nav",
                if embedded {
                    Link { to: Route::TitleDetail { kind: kind_slug, id }, "Open full page →" }
                } else {
                    Link { to: Route::UpNext {}, "← Next" }
                    Link { to: Route::Library {}, "Library" }
                }
            }
            div { class: "cue-title-hero",
                Poster {
                    title_id,
                    name: title.name.clone(),
                    poster_path: title.poster_path.clone(),
                    tint: Some(header_tint.clone()),
                    size: "w342",
                    large: true,
                }
                div { style: "flex: 1; min-width: 0;",
                    h1 { "{title.name}" }
                    div { class: "cue-title-meta cue-num",
                        "{kind_label} · {year_part} · {status_label(title.status)}"
                    }
                    if progress.total_aired > 0 {
                        div { class: "cue-title-meta cue-num",
                            "{progress.watched} of {progress.total_aired} watched ({progress.percent}%)"
                            if let Some(r) = tracked_opt.as_ref().and_then(|t| t.rating) {
                                " · ★ {r}/5"
                            }
                        }
                    } else if let Some(r) = tracked_opt.as_ref().and_then(|t| t.rating) {
                        div { class: "cue-title-meta cue-num", "Your rating: ★ {r}/5" }
                    }
                    div { class: "cue-title-controls",
                        if let Some(ref tr) = tracked_opt {
                            select {
                                aria_label: "Tracking status",
                                value: "{tracking_to_str(tr.state)}",
                                onchange: move |evt| {
                                    state.set_tracking_state(title_id, tracking_from_str(&evt.value()));
                                },
                                option { value: "watching", "Watching" }
                                option { value: "planned", "Planned" }
                                option { value: "completed", "Done" }
                                option { value: "paused", "Paused" }
                                option { value: "dropped", "Dropped" }
                            }
                            if parsed_kind == TitleKind::Tv && (tr.state == TrackingState::Completed || (title.status.is_ended() && progress.total_aired > 0 && progress.watched >= progress.total_aired)) {
                                Link {
                                    to: Route::SeriesEnd { id },
                                    class: "cue-btn cue-btn-sm",
                                    if tr.rating.is_some() { "Update series rating" } else { "Rate series" }
                                }
                            }
                            button {
                                r#type: "button",
                                onclick: move |_| state.remove_from_library(title_id),
                                "Remove"
                            }
                        } else {
                            button {
                                r#type: "button",
                                onclick: move |_| state.track_title(title_for_add.clone(), TrackingState::Watching),
                                "Add to Watching"
                            }
                            button {
                                r#type: "button",
                                onclick: move |_| state.track_title(title_for_planned.clone(), TrackingState::Planned),
                                "Add to Planned"
                            }
                        }
                    }
                }
            }
        }

        if !embedded {
            OfflineBanner {}
        }

        if let Some(_msg) = err_banner
            && !*refresh_was_offline.read()
        {
            ErrorBanner {
                message: COPY_LOAD_ERROR.to_string(),
                on_retry: move |_| fetched_for.set(None),
            }
        }

        if *refreshing.read() && !has_any_details {
            div { class: "cue-notice", role: "status", "Loading show details…" }
        }

        if has_any_details {
            div { class: "cue-title-details",
                // Ratings & IMDb link strip
                if details.imdb_rating_tenths.is_some() || details.tmdb_rating_tenths.is_some() || imdb_link.is_some() {
                    div { class: "cue-rating-strip",
                        if let Some(tenths) = details.imdb_rating_tenths {
                            {
                                let score = format_tmdb_rating(tenths);
                                if let Some(ref href) = imdb_link {
                                    rsx! {
                                        a {
                                            href: "{href}",
                                            target: "_blank",
                                            rel: "noopener noreferrer",
                                            class: "cue-rating-pill cue-imdb-pill cue-num",
                                            "IMDb ★ {score} ↗"
                                        }
                                    }
                                } else {
                                    rsx! {
                                        span { class: "cue-rating-pill cue-imdb-pill cue-num",
                                            "IMDb ★ {score}"
                                        }
                                    }
                                }
                            }
                        } else if let Some(ref href) = imdb_link {
                            a {
                                href: "{href}",
                                target: "_blank",
                                rel: "noopener noreferrer",
                                class: "cue-rating-pill cue-imdb-pill",
                                "IMDb ↗"
                            }
                        }

                        if let Some(tenths) = details.tmdb_rating_tenths {
                            {
                                let score = format_tmdb_rating(tenths);
                                let votes = details
                                    .tmdb_vote_count
                                    .map(|v| format!(" · {v} votes"))
                                    .unwrap_or_default();
                                rsx! {
                                    span { class: "cue-rating-pill cue-num",
                                        "TMDB ★ {score}{votes}"
                                    }
                                }
                            }
                        }
                    }
                }

                // Description / overview
                if let Some(ref overview) = details.overview {
                    section {
                        h2 { class: "cue-section-heading", style: "margin-top: 0;", "Overview" }
                        p { class: "cue-ep-overview", "{overview}" }
                    }
                }

                // Where to watch (TMDB / JustWatch)
                section {
                    h2 { class: "cue-section-heading", style: "margin-top: 0;", "Where to watch" }
                    div { class: "cue-card-box",
                        if let Some((region_code, wp)) = selected_providers {
                            div { class: "cue-notice-row",
                                span { class: "cue-page-sub cue-num", "Region: {region_code}" }
                                if let Some(ref link) = wp.link.as_deref().and_then(safe_https_url) {
                                    a {
                                        href: "{link}",
                                        target: "_blank",
                                        rel: "noopener noreferrer",
                                        class: "cue-text-link",
                                        "View all on TMDB ↗"
                                    }
                                }
                            }
                            {render_provider_group("Stream", &wp.stream)}
                            {render_provider_group("Rent", &wp.rent)}
                            {render_provider_group("Buy", &wp.buy)}
                            p { class: "cue-page-sub", style: "margin-top: 10px;",
                                "Watch options sourced from "
                                a {
                                    href: "https://www.justwatch.com/",
                                    target: "_blank",
                                    rel: "noopener noreferrer",
                                    class: "cue-text-link",
                                    "JustWatch"
                                }
                                " via TMDB."
                            }
                        } else {
                            p { class: "cue-page-sub",
                                "No streaming or purchase listings found for your region ({preferred_region}). Watch options sourced from JustWatch via TMDB."
                            }
                        }
                    }
                }

                // Director / Creators & Broadcasting company / Studio
                if !details.directors.is_empty() || !details.creators.is_empty() || !details.networks.is_empty() {
                    section {
                        h2 { class: "cue-section-heading", style: "margin-top: 0;", "Credits & network" }
                        div { class: "cue-card-box cue-credits-list",
                            if !details.directors.is_empty() {
                                div {
                                    span { class: "cue-page-sub", "Director: " }
                                    strong { "{details.directors.join(\", \")}" }
                                }
                            }
                            if !details.creators.is_empty() {
                                div {
                                    span { class: "cue-page-sub", "Created by: " }
                                    strong { "{details.creators.join(\", \")}" }
                                }
                            }
                            if !details.networks.is_empty() {
                                div {
                                    span { class: "cue-page-sub",
                                        if parsed_kind == TitleKind::Tv { "Broadcasting company:" } else { "Studio:" }
                                    }
                                    div { class: "cue-company-list",
                                        for company in &details.networks {
                                            {
                                                let cname = company.name.clone();
                                                let logo = tmdb_image_url("w92", company.logo_path.as_deref());
                                                rsx! {
                                                    div { key: "net-{cname}", class: "cue-provider-chip",
                                                        if let Some(url) = logo {
                                                            img {
                                                                src: "{url}",
                                                                alt: "{cname}",
                                                                width: "22",
                                                                height: "22",
                                                                class: "cue-provider-logo",
                                                                loading: "lazy",
                                                                decoding: "async",
                                                            }
                                                        }
                                                        span { "{cname}" }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Main actors
                if !details.cast.is_empty() {
                    section {
                        h2 { class: "cue-section-heading", style: "margin-top: 0;", "Main actors" }
                        div { class: "cue-guest-strip",
                            for actor in &details.cast {
                                {
                                    let aname = actor.name.clone();
                                    let achar = actor.character.clone();
                                    let photo = tmdb_image_url("w185", actor.profile_path.as_deref());
                                    let initials = actor_initials(&aname);
                                    rsx! {
                                        div { key: "cast-{aname}", class: "cue-guest-card",
                                            div { class: "cue-guest-avatar",
                                                if let Some(url) = photo {
                                                    img {
                                                        src: "{url}",
                                                        alt: "{aname}",
                                                        width: "64",
                                                        height: "64",
                                                        loading: "lazy",
                                                        decoding: "async",
                                                    }
                                                } else {
                                                    "{initials}"
                                                }
                                            }
                                            div { class: "cue-guest-name", "{aname}" }
                                            if let Some(role) = achar {
                                                div { class: "cue-guest-char", "{role}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if let Some(ref tr) = tracked_opt {
            {
                let cur_title_rating = *draft_title_rating.read();
                let cur_title_note = draft_title_note.read().clone();
                let saved_note_for_clear = saved_title_note.clone();
                let available_lists: Vec<_> = custom_lists
                    .iter()
                    .filter(|l| !l.items.contains(&title_id))
                    .cloned()
                    .collect();
                let member_lists: Vec<_> = custom_lists
                    .iter()
                    .filter(|l| l.items.contains(&title_id))
                    .cloned()
                    .collect();
                rsx! {
                    section { style: "margin-bottom: 22px;",
                        h2 { class: "cue-section-heading", style: "margin-top: 0;", "Your rating & private note" }
                        div { class: "cue-card-box",
                            div { class: "cue-stars", role: "radiogroup", aria_label: "Rate this title out of 5 stars",
                                for star in 1_u8..=5_u8 {
                                    {
                                        let active = cur_title_rating.is_some_and(|r| star <= r);
                                        let checked = cur_title_rating == Some(star);
                                        let cls = if active { "cue-star-btn is-active" } else { "cue-star-btn" };
                                        rsx! {
                                            button {
                                                key: "title-star-{star}",
                                                r#type: "button",
                                                role: "radio",
                                                aria_checked: if checked { "true" } else { "false" },
                                                aria_label: if star == 1 { "1 star".to_string() } else { format!("{star} stars") },
                                                class: "{cls}",
                                                onclick: move |_| draft_title_rating.set(Some(star)),
                                                if active { "★" } else { "☆" }
                                            }
                                        }
                                    }
                                }
                            }
                            textarea {
                                class: "cue-note-input",
                                aria_label: "Private title note",
                                placeholder: "Add a private note about this show or movie…",
                                value: "{cur_title_note}",
                                oninput: move |evt| draft_title_note.set(evt.value()),
                            }
                            div { style: "display: flex; gap: 8px; flex-wrap: wrap; align-items: center; margin-top: 10px;",
                                button {
                                    r#type: "button",
                                    class: "cue-btn cue-btn-accent cue-btn-sm",
                                    onclick: move |_| {
                                        let r = *draft_title_rating.peek();
                                        let n = draft_title_note.peek().clone();
                                        state.save_title_feedback(title_id, r, Some(n));
                                    },
                                    "Save"
                                }
                                if saved_title_rating.is_some() || saved_note_for_clear.is_some() {
                                    button {
                                        r#type: "button",
                                        class: "cue-btn cue-btn-ghost cue-btn-sm",
                                        onclick: move |_| {
                                            draft_title_rating.set(None);
                                            draft_title_note.set(String::new());
                                            state.save_title_feedback(title_id, None, None);
                                        },
                                        "Clear"
                                    }
                                }
                                if !tr.state.eq(&TrackingState::Dropped) && !custom_lists.is_empty() {
                                    span { class: "cue-page-sub",
                                        if member_lists.is_empty() { "Not in any custom list." } else { "In lists:" }
                                    }
                                }
                                for ml in member_lists {
                                    {
                                        let lid = ml.id.clone();
                                        let lname = ml.name.clone();
                                        rsx! {
                                            button {
                                                key: "inlist-{lid}",
                                                r#type: "button",
                                                class: "cue-btn cue-btn-sm",
                                                aria_label: format!("Remove from {lname}"),
                                                onclick: move |_| state.remove_from_list(&lid, title_id),
                                                "✓ {lname} ×"
                                            }
                                        }
                                    }
                                }
                                if !available_lists.is_empty() {
                                    select {
                                        class: "cue-select",
                                        aria_label: "Add to custom list",
                                        style: "width: auto; min-height: 36px; padding: 4px 10px; font-size: var(--fs-12);",
                                        onchange: move |evt| {
                                            let lid = evt.value();
                                            if !lid.is_empty() {
                                                state.add_to_list(&lid, title_id);
                                            }
                                        },
                                        option { value: "", selected: true, "+ Add to list…" }
                                        for al in available_lists {
                                            option { key: "addlist-{al.id}", value: "{al.id}", "{al.name}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if parsed_kind == TitleKind::Movie {
            div { style: "display: flex; flex-direction: column; gap: 16px;",
                p { class: "cue-page-sub cue-num", "{movie_release_label}" }
                div {
                    TickButton {
                        pressed: movie_watched,
                        aria_label: if movie_watched { "Unmark movie watched".to_string() } else { "Mark movie watched".to_string() },
                        text_label: Some(if movie_watched { "Watched".to_string() } else { "Mark watched".to_string() }),
                        on_tap: move |_| state.toggle_movie(title_id),
                    }
                }
            }
        } else if season_numbers.is_empty() {
            div { class: "cue-empty",
                if *refreshing.read() {
                    p { "Loading episodes…" }
                } else {
                    p { "No episode list saved yet." }
                }
            }
        } else {
            div { class: "cue-chips-bar",
                div { class: "cue-chips", role: "tablist", aria_label: "Seasons",
                    for s_num in &season_numbers {
                        {
                            let s = *s_num;
                            let is_active = active_season == Some(s);
                            let chip_class = if is_active { "cue-chip is-active cue-num" } else { "cue-chip cue-num" };
                            let label = if s == 0 { "Specials".to_string() } else { format!("Season {s}") };
                            rsx! {
                                button {
                                    key: "s-{s}",
                                    r#type: "button",
                                    role: "tab",
                                    aria_selected: if is_active { "true" } else { "false" },
                                    class: "{chip_class}",
                                    onclick: move |_| selected_season.set(Some(s)),
                                    "{label}"
                                }
                            }
                        }
                    }
                }
                div { style: "display: flex; gap: 8px; flex-wrap: wrap;",
                    if let Some(s) = active_season {
                        {
                            let season_completes =
                                season_finishes_aired_episodes(&episodes, &watched_set, s, today);
                            rsx! {
                                button {
                                    r#type: "button",
                                    class: "cue-btn cue-btn-sm",
                                    onclick: move |_| {
                                        let mut st = state;
                                        let nav_handle = nav;
                                        spawn_forever(async move {
                                            let marked = st.mark_season_watched_and_wait(title_id, s).await;
                                            if marked && season_completes {
                                                nav_handle.push(Route::SeriesEnd { id });
                                            }
                                        });
                                    },
                                    "Mark season watched"
                                }
                            }
                        }
                    }
                    {
                        let has_eps = !episodes.is_empty();
                        rsx! {
                            button {
                                r#type: "button",
                                class: "cue-btn cue-btn-sm",
                                onclick: move |_| {
                                    let mut st = state;
                                    let nav_handle = nav;
                                    spawn_forever(async move {
                                        let marked = st.mark_whole_show_and_wait(title_id).await;
                                        if marked && has_eps {
                                            nav_handle.push(Route::SeriesEnd { id });
                                        }
                                    });
                                },
                                "Mark show watched"
                            }
                        }
                    }
                }
            }

            if let Some(s) = active_season
                && let Some(season_eps) = seasons_map.get(&s)
            {
                {
                    let sk = SeasonKey { title_id, season: s };
                    let sf_opt = season_feedback_map.get(&sk).cloned();
                    let show_season_prompt = should_show_season_rating_prompt(
                        &episodes,
                        &watched_for_title,
                        sf_opt.as_ref(),
                        s,
                        today,
                        quiet_mode,
                    );
                    if *draft_season_key.peek() != Some(sk) {
                        draft_season_key.set(Some(sk));
                        draft_season_rating.set(sf_opt.as_ref().and_then(|f| f.rating));
                    }
                    let sel_sr = *draft_season_rating.read();
                    let sf_note_existing = sf_opt.as_ref().and_then(|f| f.note.clone());
                    let saved_sr = sf_opt.as_ref().and_then(|f| f.rating);
                    if show_season_prompt {
                        rsx! {
                            div { class: "cue-card-box cue-season-rate-row", style: "margin-bottom: 12px;",
                                div { class: "cue-notice-row", style: "flex-wrap: wrap;",
                                    span { style: "font-weight: 600;", "Rate this season (Season {s})" }
                                    div { style: "display: flex; gap: 4px; align-items: center; flex-wrap: wrap;",
                                        for star in 1_u8..=5_u8 {
                                            {
                                                let active = sel_sr.is_some_and(|r| star <= r);
                                                let cls = if active { "cue-star-btn is-active" } else { "cue-star-btn" };
                                                rsx! {
                                                    button {
                                                        key: "s-{s}-star-{star}",
                                                        r#type: "button",
                                                        aria_label: if star == 1 { "1 star".to_string() } else { format!("{star} stars") },
                                                        class: "{cls}",
                                                        style: "min-width: 36px; min-height: 36px; font-size: 18px;",
                                                        onclick: {
                                                            let note_c = sf_note_existing.clone();
                                                            move |_| {
                                                                draft_season_rating.set(Some(star));
                                                                state.save_season_feedback(title_id, s, Some(star), note_c.clone(), false);
                                                            }
                                                        },
                                                        if active { "★" } else { "☆" }
                                                    }
                                                }
                                            }
                                        }
                                        button {
                                            r#type: "button",
                                            class: "cue-btn cue-btn-ghost cue-btn-sm",
                                            aria_label: "Dismiss season rating prompt",
                                            onclick: {
                                                let note_c = sf_note_existing.clone();
                                                move |_| state.save_season_feedback(title_id, s, saved_sr, note_c.clone(), true)
                                            },
                                            "Dismiss"
                                        }
                                    }
                                }
                            }
                        }
                    } else if let Some(sr) = saved_sr {
                        rsx! {
                            p { class: "cue-page-sub cue-num", style: "margin-bottom: 8px;",
                                "Season {s} rating: ★ {sr}/5"
                            }
                        }
                    } else {
                        rsx! {}
                    }
                }
                div { class: "cue-list",
                    for ep in season_eps {
                        {
                            let ep_key = ep.key();
                            let is_watched = watched_set.contains(&(ep.season, ep.number));
                            let air_label = ep
                                .air_date
                                .map(|d| d.to_string())
                                .unwrap_or_else(|| "TBA".to_string());
                            let runtime_label = ep
                                .runtime
                                .map(|m| format!(" · {m} min"))
                                .unwrap_or_default();
                            let ep_name = ep.name.clone();
                            let ep_num = ep.number;
                            let ep_rating_label = feedback_map
                                .get(&ep_key)
                                .and_then(|fb| fb.rating)
                                .map(|r| format!(" · ★ {r}/5"))
                                .unwrap_or_default();
                            rsx! {
                                div { key: "{ep.season}-{ep.number}", class: "cue-row",
                                    Link {
                                        to: Route::EpisodeDetail {
                                            id,
                                            season: ep.season,
                                            episode: ep.number,
                                        },
                                        class: "cue-row-main",
                                        div { class: "cue-row-info",
                                            div { class: "cue-row-title cue-num",
                                                "E{ep_num:02} · {ep_name}"
                                            }
                                            div { class: "cue-row-meta cue-num",
                                                "{air_label}{runtime_label}{ep_rating_label}"
                                            }
                                        }
                                    }
                                    {
                                        let finishing_series = !is_watched
                                            && is_final_aired_episode(
                                                &episodes,
                                                ep.season,
                                                ep.number,
                                                today,
                                            );
                                        rsx! {
                                            TickButton {
                                                pressed: is_watched,
                                                aria_label: if is_watched {
                                                    format!("Unmark E{ep_num:02} {ep_name} watched")
                                                } else {
                                                    format!("Mark E{ep_num:02} {ep_name} watched")
                                                },
                                                on_tap: move |_| {
                                                    let mut st = state;
                                                    let nav_handle = nav;
                                                    spawn_forever(async move {
                                                        let marked = st.toggle_episode_and_wait(ep_key).await;
                                                        if marked && finishing_series {
                                                            nav_handle.push(Route::SeriesEnd { id });
                                                        }
                                                    });
                                                },
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cue_core::WatchProvider;

    #[test]
    fn imdb_url_validates_tt_ids() {
        assert_eq!(
            imdb_url("tt11280740").as_deref(),
            Some("https://www.imdb.com/title/tt11280740/")
        );
        assert_eq!(imdb_url(""), None);
        assert_eq!(imdb_url("nm12345"), None);
        assert_eq!(imdb_url("ttabc"), None);
    }

    #[test]
    fn select_watch_providers_prefers_region_then_us_then_first() {
        let mut map = BTreeMap::new();
        map.insert(
            "US".to_string(),
            RegionWatchProviders {
                link: None,
                stream: vec![WatchProvider {
                    name: "Netflix US".to_string(),
                    logo_path: None,
                }],
                rent: Vec::new(),
                buy: Vec::new(),
            },
        );
        map.insert(
            "GB".to_string(),
            RegionWatchProviders {
                link: None,
                stream: vec![WatchProvider {
                    name: "BBC iPlayer".to_string(),
                    logo_path: None,
                }],
                rent: Vec::new(),
                buy: Vec::new(),
            },
        );

        assert_eq!(
            select_watch_providers(&map, "gb").map(|(r, _)| r),
            Some("GB")
        );
        assert_eq!(
            select_watch_providers(&map, "lk").map(|(r, _)| r),
            Some("US")
        );

        map.remove("US");
        assert_eq!(
            select_watch_providers(&map, "lk").map(|(r, _)| r),
            Some("GB")
        );
        assert_eq!(select_watch_providers(&BTreeMap::new(), "US"), None);
    }
}
