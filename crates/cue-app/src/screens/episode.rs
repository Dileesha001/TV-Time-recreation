//! Episode detail screen: still hero, synopsis, watch/rewatch history, 5-star rating
//! (revealing TMDB community rating only after user submission), mood tags, notes, credits, and
//! guest stars.

use dioxus::core::spawn_forever;
use dioxus::prelude::*;

use cue_core::{Episode, EpisodeKey, EpisodeMood, TitleId, has_aired};

use crate::api::{ApiClientError, tmdb_image_url};
use crate::app::Route;
use crate::clock::local_today;
use crate::components::list_pane::DesktopListPane;
use crate::components::status_banner::{COPY_LOAD_ERROR, ErrorBanner, OfflineBanner};
use crate::components::tick::TickButton;
use crate::sanitize::safe_hex_color;
use crate::screens::series_end::{SeriesOutcome, evaluate_series_outcome, is_final_aired_episode};
use crate::state::AppState;
use crate::tint::fallback_tint_for_id;

/// Returns `true` only after the user has submitted a personal rating for this episode.
pub const fn should_show_tmdb_rating(saved_user_rating: Option<u8>) -> bool {
    saved_user_rating.is_some()
}

/// Formats `tmdb_rating_tenths` (`84` -> `"8.4 / 10"`).
pub fn format_tmdb_rating(tenths: u8) -> String {
    let clamped = tenths.min(100);
    format!("{}.{} / 10", clamped / 10, clamped % 10)
}

/// Returns a display badge label for non-standard episodes (`Special`, `Finale`, `Mid-season`).
pub fn episode_type_badge(season: u32, episode_type: Option<&str>) -> Option<&'static str> {
    if season == 0 {
        return Some("Special");
    }
    match episode_type.map(str::trim) {
        Some("finale") => Some("Finale"),
        Some("mid_season") => Some("Mid-season"),
        _ => None,
    }
}

/// `(season, number, name)` reference to an episode for navigation links.
pub type EpisodeRef = (u32, u32, String);

/// Resolves `(prev, next)` episodes around `(season, number)` from `episodes` sorted by `(season, number)`.
///
/// Regular episodes (`season > 0`) navigate across regular episodes, and specials (`season == 0`)
/// navigate across specials.
pub fn adjacent_episodes(
    episodes: &[Episode],
    season: u32,
    number: u32,
) -> (Option<EpisodeRef>, Option<EpisodeRef>) {
    let want_specials = season == 0;
    let mut sorted: Vec<&Episode> = episodes
        .iter()
        .filter(|e| (e.season == 0) == want_specials)
        .collect();
    sorted.sort_by_key(|e| (e.season, e.number));
    sorted.dedup_by_key(|e| (e.season, e.number));

    let Some(idx) = sorted
        .iter()
        .position(|e| e.season == season && e.number == number)
    else {
        return (None, None);
    };

    let prev = idx
        .checked_sub(1)
        .and_then(|i| sorted.get(i))
        .map(|e| (e.season, e.number, e.name.clone()));
    let next = sorted
        .get(idx + 1)
        .map(|e| (e.season, e.number, e.name.clone()));
    (prev, next)
}

/// Groups episode crew lines into `(Directors, Writers)` while preserving order.
pub fn grouped_crew_lines(ep: &Episode) -> (Option<String>, Option<String>) {
    let mut directors = Vec::new();
    let mut writers = Vec::new();
    for member in &ep.crew {
        if member.job == "Director" {
            if !directors.contains(&member.name) {
                directors.push(member.name.clone());
            }
        } else if matches!(
            member.job.as_str(),
            "Writer" | "Screenplay" | "Story" | "Teleplay"
        ) && !writers.contains(&member.name)
        {
            writers.push(member.name.clone());
        }
    }
    let dir_line = (!directors.is_empty()).then(|| directors.join(", "));
    let writ_line = (!writers.is_empty()).then(|| writers.join(", "));
    (dir_line, writ_line)
}

fn initials_for_name(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

fn episode_needs_hydration(ep: Option<&Episode>) -> bool {
    let Some(ep) = ep else {
        return true;
    };
    ep.overview.is_none()
        && ep.still_path.is_none()
        && ep.tmdb_rating_tenths.is_none()
        && ep.crew.is_empty()
        && ep.guest_stars.is_empty()
}

#[component]
pub fn EpisodeDetailScreen(id: u64, season: u32, episode: u32) -> Element {
    let mut state = use_context::<AppState>();
    let nav = use_navigator();
    let title_id = TitleId::tv(id);
    let ep_key = EpisodeKey {
        title_id,
        season,
        number: episode,
    };

    let mut refreshing = use_signal(|| false);
    let mut refresh_error = use_signal(|| None::<String>);
    let mut refresh_was_offline = use_signal(|| false);
    let mut hydrated_key = use_signal(|| None::<EpisodeKey>);

    let mut active_draft_key = use_signal(|| None::<EpisodeKey>);
    let mut draft_rating = use_signal(|| None::<u8>);
    let mut draft_note = use_signal(String::new);

    let feedback_opt = state.episode_feedback.read().get(&ep_key).cloned();
    if *active_draft_key.peek() != Some(ep_key) {
        active_draft_key.set(Some(ep_key));
        draft_rating.set(feedback_opt.as_ref().and_then(|f| f.rating));
        draft_note.set(
            feedback_opt
                .as_ref()
                .and_then(|f| f.note.clone())
                .unwrap_or_default(),
        );
    }

    let current_ep_snapshot = state.episodes.read().get(&title_id).and_then(|eps| {
        eps.iter()
            .find(|e| e.season == season && e.number == episode)
            .cloned()
    });
    let needs_hydration =
        *state.initialized.read() && episode_needs_hydration(current_ep_snapshot.as_ref());
    let is_offline = *state.is_offline.read();

    use_effect(move || {
        if !*state.initialized.read() {
            return;
        }
        if *hydrated_key.read() == Some(ep_key) {
            return;
        }
        if !needs_hydration || is_offline {
            return;
        }
        hydrated_key.set(Some(ep_key));
        refreshing.set(true);
        refresh_error.set(None);
        refresh_was_offline.set(false);
        let mut st = state;
        spawn(async move {
            let res = st.refresh_season_from_api(id, season).await;
            refreshing.set(false);
            if let Err(err) = res {
                refresh_was_offline.set(matches!(err, ApiClientError::Offline));
                refresh_error.set(Some(err.user_message()));
            }
        });
    });

    let title_opt = state.titles.read().get(&title_id).cloned();
    let show_name = title_opt
        .as_ref()
        .map(|t| t.name.clone())
        .unwrap_or_else(|| format!("Show #{id}"));
    let header_tint = title_opt
        .as_ref()
        .and_then(|t| t.tint.as_deref())
        .and_then(safe_hex_color)
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| fallback_tint_for_id(title_id));

    let episodes_for_show = state
        .episodes
        .read()
        .get(&title_id)
        .cloned()
        .unwrap_or_default();
    let ep_opt = episodes_for_show
        .iter()
        .find(|e| e.season == season && e.number == episode)
        .cloned();

    let mut watches_for_ep: Vec<_> = state
        .watched
        .read()
        .iter()
        .filter(|w| w.episode_key() == ep_key)
        .cloned()
        .collect();
    watches_for_ep.sort_by_key(|w| w.watched_at);
    let is_watched = !watches_for_ep.is_empty();

    let ep_name = ep_opt
        .as_ref()
        .map(|e| e.name.clone())
        .unwrap_or_else(|| format!("Episode {episode}"));
    let air_label = ep_opt
        .as_ref()
        .and_then(|e| e.air_date)
        .map(|d| d.to_string())
        .unwrap_or_else(|| "TBA".to_string());
    let runtime_label = ep_opt
        .as_ref()
        .and_then(|e| e.runtime)
        .map(|m| format!(" · {m} min"))
        .unwrap_or_default();
    let badge = episode_type_badge(
        season,
        ep_opt.as_ref().and_then(|e| e.episode_type.as_deref()),
    );
    let still_url = ep_opt
        .as_ref()
        .and_then(|e| tmdb_image_url("w780", e.still_path.as_deref()));

    let saved_rating = feedback_opt.as_ref().and_then(|f| f.rating);
    let saved_mood = feedback_opt.as_ref().and_then(|f| f.mood);
    let saved_note = feedback_opt.as_ref().and_then(|f| f.note.clone());
    let selected_draft_rating = *draft_rating.read();
    let current_note_val = draft_note.read().clone();

    let today = local_today();
    let (prev_ep, next_ep) = adjacent_episodes(&episodes_for_show, season, episode);
    let next_ep_full = next_ep.as_ref().and_then(|(ns, ne, _)| {
        episodes_for_show
            .iter()
            .find(|e| e.season == *ns && e.number == *ne)
    });
    let has_aired_next_episode = next_ep_full.is_some_and(|e| has_aired(e.air_date, today));
    let show_series_end_next = season > 0 && !has_aired_next_episode && ep_opt.is_some();
    let finishing_series_now =
        !is_watched && is_final_aired_episode(&episodes_for_show, season, episode, today);
    let series_outcome = if show_series_end_next {
        title_opt
            .as_ref()
            .map(|t| evaluate_series_outcome(t, &episodes_for_show, today))
            .unwrap_or(SeriesOutcome::Upcoming {
                next_episode: next_ep_full.cloned(),
                release_date: next_ep_full.and_then(|e| e.air_date),
            })
    } else {
        SeriesOutcome::Ended
    };
    let err_banner = refresh_error.read().clone();

    let watch_summary = if let Some(first_watch) = watches_for_ep.first() {
        let date_str = first_watch.watched_at.format("%Y-%m-%d").to_string();
        let rewatch_count = watches_for_ep.len().saturating_sub(1);
        if rewatch_count == 0 {
            format!("Watched {date_str}")
        } else if rewatch_count == 1 {
            format!("Watched {date_str} · 1 rewatch")
        } else {
            format!("Watched {date_str} · {rewatch_count} rewatches")
        }
    } else {
        String::new()
    };

    let (directors_line, writers_line) = ep_opt
        .as_ref()
        .map(grouped_crew_lines)
        .unwrap_or((None, None));
    let guest_stars = ep_opt
        .as_ref()
        .map(|e| e.guest_stars.clone())
        .unwrap_or_default();
    let tmdb_tenths = ep_opt.as_ref().and_then(|e| e.tmdb_rating_tenths);
    let tmdb_votes = ep_opt.as_ref().and_then(|e| e.tmdb_vote_count);
    let overview_text = ep_opt.as_ref().and_then(|e| e.overview.clone());

    rsx! {
        div { class: "cue-split-layout",
            div { class: "cue-split-list cue-split-list-desktop-only",
                DesktopListPane { active_id: Some(title_id) }
            }
            div { class: "cue-split-detail cue-split-detail-always",
                section {
                    class: "cue-ep-hero",
                    style: "background: {header_tint};",
                    div { class: "cue-title-banner-nav",
                        Link {
                            to: Route::TitleDetail {
                                kind: "tv".to_string(),
                                id,
                            },
                            "← {show_name}"
                        }
                        Link { to: Route::UpNext {}, "Next" }
                    }

                    div { class: "cue-ep-still-wrap",
                        if let Some(url) = still_url {
                            img {
                                src: "{url}",
                                alt: "{ep_name} episode still",
                                class: "cue-ep-still-img",
                                loading: "lazy",
                                decoding: "async",
                            }
                        } else {
                            div { class: "cue-ep-still-fallback cue-num",
                                "S{season:02}E{episode:02}"
                            }
                        }
                    }

            div { class: "cue-ep-badges",
                span { class: "cue-ep-code cue-num", "S{season:02}E{episode:02}" }
                if let Some(label) = badge {
                    span { class: "cue-ep-badge", "{label}" }
                }
            }
            h1 { class: "cue-ep-title", "{ep_name}" }
            div { class: "cue-title-meta cue-num",
                "{air_label}{runtime_label}"
            }
        }

        OfflineBanner {}

        if let Some(_msg) = err_banner
            && (!*refresh_was_offline.read() || ep_opt.is_none())
        {
            ErrorBanner {
                message: COPY_LOAD_ERROR.to_string(),
                on_retry: move |_| hydrated_key.set(None),
            }
        }

        if *refreshing.read() && ep_opt.is_none() {
            div { class: "cue-notice", role: "status", "Loading episode details…" }
        }

        // Watch controls & rewatch history
        section { class: "cue-ep-section",
            div { class: "cue-ep-watch-row",
                TickButton {
                    pressed: is_watched,
                    aria_label: if is_watched {
                        format!("Unmark S{season:02}E{episode:02} {ep_name} watched")
                    } else {
                        format!("Mark S{season:02}E{episode:02} {ep_name} watched")
                    },
                    text_label: Some(if is_watched {
                        "Watched".to_string()
                    } else {
                        "Mark watched".to_string()
                    }),
                    on_tap: move |_| {
                        let mut st = state;
                        let nav_handle = nav;
                        spawn_forever(async move {
                            let marked = st.toggle_episode_and_wait(ep_key).await;
                            if marked && finishing_series_now {
                                nav_handle.push(Route::SeriesEnd { id });
                            }
                        });
                    },
                }
                if is_watched {
                    button {
                        r#type: "button",
                        class: "cue-btn",
                        onclick: move |_| state.log_rewatch_episode(ep_key),
                        "Mark rewatched"
                    }
                }
            }
            if is_watched {
                p { class: "cue-page-sub cue-num", "{watch_summary}" }
            }
            if is_watched && show_series_end_next {
                div { class: "cue-card-box cue-next-cta", style: "margin-top: 12px;",
                    match &series_outcome {
                        SeriesOutcome::Ended => rsx! {
                            div {
                                div { style: "font-weight: 700;", "Thank you for watching!" }
                                p { class: "cue-page-sub", "The series {show_name} has ended here." }
                            }
                            Link {
                                to: Route::SeriesEnd { id },
                                class: "cue-btn cue-btn-accent cue-btn-sm",
                                "Continue & rate series →"
                            }
                        },
                        SeriesOutcome::Upcoming {
                            release_date, ..
                        } => {
                            let release_line = release_date
                                .map(|d| format!("Next episode releases on {d}."))
                                .unwrap_or_else(|| "Next season / episode release date: TBA.".to_string());
                            rsx! {
                                div {
                                    div { style: "font-weight: 700;", "You’ve reached the latest episode" }
                                    p { class: "cue-page-sub cue-num", "{release_line}" }
                                }
                                Link {
                                    to: Route::SeriesEnd { id },
                                    class: "cue-btn cue-btn-accent cue-btn-sm",
                                    "See release date and add to Planned →"
                                }
                            }
                        }
                    }
                }
            }
        }

        // Episode description (always visible before and after watching)
        section { class: "cue-ep-section",
            h2 { class: "cue-section-heading", "Synopsis" }
            if let Some(text) = overview_text {
                p { class: "cue-ep-overview", "{text}" }
            } else {
                p { class: "cue-page-sub", "No synopsis available yet." }
            }
        }

        // Personal 5-star rating & TMDB community rating (revealed only after submit)
        section { class: "cue-ep-section",
            h2 { class: "cue-section-heading", "Your rating" }
            div { class: "cue-card-box",
                div { class: "cue-stars", role: "radiogroup", aria_label: "Rate this episode out of 5 stars",
                    for star in 1_u8..=5_u8 {
                        {
                            let active = selected_draft_rating.is_some_and(|r| star <= r);
                            let checked = selected_draft_rating == Some(star);
                            let cls = if active { "cue-star-btn is-active" } else { "cue-star-btn" };
                            rsx! {
                                button {
                                    key: "star-{star}",
                                    r#type: "button",
                                    role: "radio",
                                    aria_checked: if checked { "true" } else { "false" },
                                    aria_label: if star == 1 { "1 star".to_string() } else { format!("{star} stars") },
                                    class: "{cls}",
                                    onclick: move |_| draft_rating.set(Some(star)),
                                    if active { "★" } else { "☆" }
                                }
                            }
                        }
                    }
                }
                div { style: "display: flex; gap: 8px; flex-wrap: wrap; align-items: center;",
                    button {
                        r#type: "button",
                        class: "cue-btn cue-btn-accent cue-btn-sm",
                        disabled: selected_draft_rating.is_none() || selected_draft_rating == saved_rating,
                        onclick: {
                            let note_val = saved_note.clone();
                            move |_| {
                                if let Some(r) = *draft_rating.peek() {
                                    state.save_episode_feedback(ep_key, Some(r), saved_mood, note_val.clone());
                                }
                            }
                        },
                        if saved_rating.is_some() { "Update rating" } else { "Submit rating" }
                    }
                    if saved_rating.is_some() {
                        button {
                            r#type: "button",
                            class: "cue-btn cue-btn-ghost cue-btn-sm",
                            onclick: {
                                let note_val = saved_note.clone();
                                move |_| {
                                    draft_rating.set(None);
                                    state.save_episode_feedback(ep_key, None, saved_mood, note_val.clone());
                                }
                            },
                            "Clear"
                        }
                    }
                    if let Some(r) = saved_rating {
                        span { class: "cue-page-sub cue-num", "Saved: {r} / 5" }
                    }
                }

                div { class: "cue-community-box",
                    if should_show_tmdb_rating(saved_rating) {
                        span { class: "cue-page-sub", "TMDB community rating" }
                        if let Some(tenths) = tmdb_tenths {
                            {
                                let formatted = format_tmdb_rating(tenths);
                                let votes = tmdb_votes
                                    .map(|v| format!(" · {v} votes"))
                                    .unwrap_or_default();
                                rsx! {
                                    span { class: "cue-community-score cue-num",
                                        "{formatted}{votes}"
                                    }
                                }
                            }
                        } else {
                            span { class: "cue-page-sub", "No TMDB rating available yet." }
                        }
                    } else {
                        span { class: "cue-page-sub",
                            "Submit your rating to see the TMDB community score."
                        }
                    }
                }
            }
        }

        // Mood / emotion tag
        section { class: "cue-ep-section",
            h2 { class: "cue-section-heading", "How did it feel?" }
            div { class: "cue-mood-row",
                for mood in EpisodeMood::ALL {
                    {
                        let is_selected = saved_mood == Some(mood);
                        let cls = if is_selected { "cue-mood-pill is-selected" } else { "cue-mood-pill" };
                        let note_val = saved_note.clone();
                        rsx! {
                            button {
                                key: "{mood.label()}",
                                r#type: "button",
                                aria_pressed: if is_selected { "true" } else { "false" },
                                class: "{cls}",
                                onclick: move |_| {
                                    let next_mood = if is_selected { None } else { Some(mood) };
                                    state.save_episode_feedback(ep_key, saved_rating, next_mood, note_val.clone());
                                },
                                "{mood.emoji()} {mood.label()}"
                            }
                        }
                    }
                }
            }
        }

        // Personal note
        section { class: "cue-ep-section",
            h2 { class: "cue-section-heading", "Personal note" }
            textarea {
                class: "cue-note-input",
                placeholder: "Add a private note about this episode…",
                aria_label: "Personal episode note",
                value: "{current_note_val}",
                oninput: move |evt| draft_note.set(evt.value()),
            }
            div { style: "display: flex; gap: 8px; flex-wrap: wrap; margin-top: 8px;",
                button {
                    r#type: "button",
                    class: "cue-btn cue-btn-sm",
                    onclick: move |_| {
                        let text = draft_note.peek().clone();
                        state.save_episode_feedback(ep_key, saved_rating, saved_mood, Some(text));
                    },
                    "Save note"
                }
                if saved_note.is_some() {
                    button {
                        r#type: "button",
                        class: "cue-btn cue-btn-ghost cue-btn-sm",
                        onclick: move |_| {
                            draft_note.set(String::new());
                            state.save_episode_feedback(ep_key, saved_rating, saved_mood, None);
                        },
                        "Clear note"
                    }
                }
            }
        }

        // Director & writer credits
        if directors_line.is_some() || writers_line.is_some() {
            section { class: "cue-ep-section",
                h2 { class: "cue-section-heading", "Credits" }
                div { class: "cue-card-box cue-credits-list",
                    if let Some(dir) = directors_line {
                        div {
                            span { class: "cue-page-sub", "Directed by: " }
                            strong { "{dir}" }
                        }
                    }
                    if let Some(wri) = writers_line {
                        div {
                            span { class: "cue-page-sub", "Written by: " }
                            strong { "{wri}" }
                        }
                    }
                }
            }
        }

        // Guest stars
        if !guest_stars.is_empty() {
            section { class: "cue-ep-section",
                h2 { class: "cue-section-heading", "Guest stars" }
                div { class: "cue-guest-strip",
                    for guest in &guest_stars {
                        {
                            let g_name = guest.name.clone();
                            let g_char = guest.character.clone();
                            let photo = tmdb_image_url("w185", guest.profile_path.as_deref());
                            let initials = initials_for_name(&g_name);
                            rsx! {
                                div { key: "{g_name}", class: "cue-guest-card",
                                    div { class: "cue-guest-avatar",
                                        if let Some(url) = photo {
                                            img {
                                                src: "{url}",
                                                alt: "{g_name}",
                                                width: "64",
                                                height: "64",
                                                loading: "lazy",
                                                decoding: "async",
                                            }
                                        } else {
                                            "{initials}"
                                        }
                                    }
                                    div { class: "cue-guest-name", "{g_name}" }
                                    if let Some(role) = g_char {
                                        div { class: "cue-guest-char", "{role}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Previous / Next episode navigation
        if prev_ep.is_some() || has_aired_next_episode || show_series_end_next {
            nav { class: "cue-ep-nav-bar", aria_label: "Episode navigation",
                if let Some((ps, pe, pname)) = prev_ep {
                    Link {
                        to: Route::EpisodeDetail {
                            id,
                            season: ps,
                            episode: pe,
                        },
                        class: "cue-ep-nav-btn",
                        span { class: "cue-page-sub cue-num", "← Prev · S{ps:02}E{pe:02}" }
                        strong { "{pname}" }
                    }
                } else {
                    div {}
                }
                if has_aired_next_episode
                    && let Some((ns, ne, nname)) = next_ep
                {
                    Link {
                        to: Route::EpisodeDetail {
                            id,
                            season: ns,
                            episode: ne,
                        },
                        class: "cue-ep-nav-btn is-right",
                        span { class: "cue-page-sub cue-num", "S{ns:02}E{ne:02} · Next →" }
                        strong { "{nname}" }
                    }
                } else if show_series_end_next {
                    match &series_outcome {
                        SeriesOutcome::Ended => rsx! {
                            Link {
                                to: Route::SeriesEnd { id },
                                class: "cue-ep-nav-btn is-right",
                                span { class: "cue-page-sub", "Series ended · Next →" }
                                strong { "Rate {show_name}" }
                            }
                        },
                        SeriesOutcome::Upcoming {
                            release_date: Some(d), ..
                        } => rsx! {
                            Link {
                                to: Route::SeriesEnd { id },
                                class: "cue-ep-nav-btn is-right",
                                span { class: "cue-page-sub cue-num", "Releases {d} · Next →" }
                                strong { "Add to Planned" }
                            }
                        },
                        SeriesOutcome::Upcoming {
                            release_date: None, ..
                        } => rsx! {
                            Link {
                                to: Route::SeriesEnd { id },
                                class: "cue-ep-nav-btn is-right",
                                span { class: "cue-page-sub", "Coming soon · Next →" }
                                strong { "Add to Planned" }
                            }
                        },
                    }
                } else {
                    div {}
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
    use chrono::NaiveDate;
    use cue_core::{EpisodeCrewMember, EpisodeGuestStar};

    fn sample_ep(season: u32, number: u32, name: &str) -> Episode {
        Episode {
            title_id: TitleId::tv(95396),
            season,
            number,
            name: name.to_string(),
            air_date: NaiveDate::from_ymd_opt(2024, 3, 15),
            runtime: Some(50),
            overview: None,
            still_path: None,
            episode_type: None,
            tmdb_rating_tenths: None,
            tmdb_vote_count: None,
            crew: Vec::new(),
            guest_stars: Vec::new(),
        }
    }

    #[test]
    fn tmdb_community_rating_only_reveals_after_user_submits_rating() {
        assert!(!should_show_tmdb_rating(None));
        for rating in 1..=5 {
            assert!(should_show_tmdb_rating(Some(rating)));
        }
    }

    #[test]
    fn formats_tmdb_rating_tenths() {
        assert_eq!(format_tmdb_rating(84), "8.4 / 10");
        assert_eq!(format_tmdb_rating(100), "10.0 / 10");
        assert_eq!(format_tmdb_rating(120), "10.0 / 10");
    }

    #[test]
    fn adjacent_episodes_walks_within_and_across_seasons() {
        let eps = vec![
            sample_ep(2, 1, "S2 Opener"),
            sample_ep(1, 2, "Second"),
            sample_ep(1, 1, "First"),
        ];
        assert_eq!(
            adjacent_episodes(&eps, 1, 1),
            (None, Some((1, 2, "Second".to_string())))
        );
        assert_eq!(
            adjacent_episodes(&eps, 1, 2),
            (
                Some((1, 1, "First".to_string())),
                Some((2, 1, "S2 Opener".to_string()))
            )
        );
        assert_eq!(
            adjacent_episodes(&eps, 2, 1),
            (Some((1, 2, "Second".to_string())), None)
        );
    }

    #[test]
    fn grouped_crew_lines_splits_directors_and_writers() {
        let mut ep = sample_ep(1, 1, "Low Tide");
        ep.crew = vec![
            EpisodeCrewMember {
                name: "Maya Lin".to_string(),
                job: "Director".to_string(),
            },
            EpisodeCrewMember {
                name: "Samira Patel".to_string(),
                job: "Writer".to_string(),
            },
            EpisodeCrewMember {
                name: "Samira Patel".to_string(),
                job: "Teleplay".to_string(),
            },
        ];
        ep.guest_stars = vec![EpisodeGuestStar {
            name: "Elena Vance".to_string(),
            character: Some("Dr. Ward".to_string()),
            profile_path: None,
        }];
        let (dir, wri) = grouped_crew_lines(&ep);
        assert_eq!(dir.as_deref(), Some("Maya Lin"));
        assert_eq!(wri.as_deref(), Some("Samira Patel"));
    }
}
