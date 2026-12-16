//! Post-finale & upcoming-release screen (`/title/tv/:id/status`): thanks the viewer when a
//! series has ended (showing the series name and overall 5-star series rating), or shows the next
//! unreleased episode/season release date with an "Add to Planned" action.

use std::collections::BTreeSet;

use chrono::NaiveDate;
use dioxus::prelude::*;

use cue_core::{
    Episode, Title, TitleId, TrackingState, calculate_title_progress, days_until_air_date,
    has_aired,
};

use crate::api::ApiClientError;
use crate::app::Route;
use crate::clock::local_today;
use crate::components::list_pane::DesktopListPane;
use crate::components::poster::Poster;
use crate::components::status_banner::{COPY_LOAD_ERROR, ErrorBanner, OfflineBanner};
use crate::sanitize::safe_hex_color;
use crate::state::AppState;
use crate::tint::fallback_tint_for_id;

/// Outcome after reaching the end of currently released episodes of a TV series.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum SeriesOutcome {
    /// The series has ended or been canceled and has no unreleased episodes.
    Ended,
    /// More episodes or another season are expected / not yet released.
    Upcoming {
        next_episode: Option<Episode>,
        release_date: Option<NaiveDate>,
    },
}

/// Evaluates whether `title` has ended here or has an upcoming unreleased episode/season.
pub fn evaluate_series_outcome(
    title: &Title,
    episodes: &[Episode],
    today: NaiveDate,
) -> SeriesOutcome {
    let title_id = title.id();
    let mut upcoming: Vec<Episode> = episodes
        .iter()
        .filter(|ep| ep.title_id == title_id && !ep.is_special() && !has_aired(ep.air_date, today))
        .cloned()
        .collect();
    upcoming.sort_by_key(|ep| (ep.air_date.is_none(), ep.air_date, ep.season, ep.number));

    if let Some(next_ep) = upcoming.into_iter().next() {
        let release_date = next_ep.air_date;
        return SeriesOutcome::Upcoming {
            next_episode: Some(next_ep),
            release_date,
        };
    }

    if title.status.is_ended() {
        SeriesOutcome::Ended
    } else {
        SeriesOutcome::Upcoming {
            next_episode: None,
            release_date: None,
        }
    }
}

/// Human-readable countdown label for an upcoming release date.
pub fn format_release_countdown(release_date: NaiveDate, today: NaiveDate) -> String {
    let days = days_until_air_date(Some(release_date), today);
    match days {
        Some(d) if d <= 0 => "Airs today".to_string(),
        Some(1) => "Tomorrow".to_string(),
        Some(d) => format!("In {d} days"),
        None => "Release date TBA".to_string(),
    }
}

/// Returns `true` when marking `(season, number)` finishes all currently released non-special
/// episodes of the series (no later non-special episode has aired on or before `today`).
pub fn is_final_aired_episode(
    episodes: &[Episode],
    season: u32,
    number: u32,
    today: NaiveDate,
) -> bool {
    if season == 0 {
        return false;
    }
    let has_non_special = episodes.iter().any(|e| !e.is_special());
    if !has_non_special {
        return false;
    }
    !episodes.iter().any(|e| {
        !e.is_special() && (e.season, e.number) > (season, number) && has_aired(e.air_date, today)
    })
}

/// Returns `true` when marking `season` watched finishes all remaining aired non-special
/// episodes of the series.
pub fn season_finishes_aired_episodes(
    episodes: &[Episode],
    watched: &BTreeSet<(u32, u32)>,
    season: u32,
    today: NaiveDate,
) -> bool {
    if season == 0 {
        return false;
    }
    let season_has_unwatched_aired = episodes.iter().any(|e| {
        e.season == season
            && has_aired(e.air_date, today)
            && !watched.contains(&(e.season, e.number))
    });
    if !season_has_unwatched_aired {
        return false;
    }
    episodes
        .iter()
        .filter(|e| !e.is_special() && e.season != season && has_aired(e.air_date, today))
        .all(|e| watched.contains(&(e.season, e.number)))
}

#[component]
pub fn SeriesEndScreen(id: u64) -> Element {
    let mut state = use_context::<AppState>();
    let title_id = TitleId::tv(id);

    let mut refreshing = use_signal(|| false);
    let mut refresh_error = use_signal(|| None::<String>);
    let mut refresh_was_offline = use_signal(|| false);
    let mut hydrated_id = use_signal(|| None::<u64>);

    let mut active_rating_id = use_signal(|| None::<u64>);
    let mut draft_rating = use_signal(|| None::<u8>);

    let tracked_opt = state.tracked.read().get(&title_id).cloned();
    let saved_rating = tracked_opt.as_ref().and_then(|t| t.rating);

    if *active_rating_id.peek() != Some(id) {
        active_rating_id.set(Some(id));
        draft_rating.set(saved_rating);
    }

    let needs_title = *state.initialized.read() && !state.titles.read().contains_key(&title_id);
    let is_offline = *state.is_offline.read();

    use_effect(move || {
        if !*state.initialized.read() || *hydrated_id.read() == Some(id) {
            return;
        }
        if !needs_title || is_offline {
            return;
        }
        hydrated_id.set(Some(id));
        refreshing.set(true);
        refresh_error.set(None);
        refresh_was_offline.set(false);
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
    let show_name = title_opt
        .as_ref()
        .map(|t| t.name.clone())
        .unwrap_or_else(|| format!("Series #{id}"));
    let header_tint = title_opt
        .as_ref()
        .and_then(|t| t.tint.as_deref())
        .and_then(safe_hex_color)
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| fallback_tint_for_id(title_id));
    let poster_path = title_opt.as_ref().and_then(|t| t.poster_path.clone());

    let episodes_for_show = state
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

    let today = local_today();
    let outcome = match &title_opt {
        Some(title) => evaluate_series_outcome(title, &episodes_for_show, today),
        None => SeriesOutcome::Upcoming {
            next_episode: None,
            release_date: None,
        },
    };
    let progress_summary = title_opt
        .as_ref()
        .map(|t| calculate_title_progress(t, &episodes_for_show, &watched_for_title, today));

    let err_banner = refresh_error.read().clone();
    let selected_draft_rating = *draft_rating.read();
    let is_planned = tracked_opt
        .as_ref()
        .is_some_and(|t| t.state == TrackingState::Planned);

    rsx! {
        div { class: "cue-split-layout",
            div { class: "cue-split-list cue-split-list-desktop-only",
                DesktopListPane { active_id: Some(title_id) }
            }
            div { class: "cue-split-detail cue-split-detail-always",
                section {
                    class: "cue-title-banner",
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
                    div { class: "cue-title-hero",
                        Poster {
                            title_id,
                            name: show_name.clone(),
                            poster_path,
                            tint: Some(header_tint.clone()),
                            size: "w342",
                            large: true,
                        }
                div { style: "flex: 1; min-width: 0;",
                    h1 { "{show_name}" }
                    if let Some(ref prog) = progress_summary
                        && prog.total_aired > 0
                    {
                        div { class: "cue-title-meta cue-num",
                            "{prog.watched} of {prog.total_aired} aired episodes watched ({prog.percent}%)"
                        }
                    }
                }
            }
        }

        OfflineBanner {}

        if let Some(_msg) = err_banner
            && (!*refresh_was_offline.read() || title_opt.is_none())
        {
            ErrorBanner {
                message: COPY_LOAD_ERROR.to_string(),
                on_retry: move |_| hydrated_id.set(None),
            }
        }

        if *refreshing.read() && title_opt.is_none() {
            div { class: "cue-notice", role: "status", "Loading series status…" }
        }

        match outcome {
            SeriesOutcome::Ended => {
                rsx! {
                    section { class: "cue-card-box cue-series-end-card",
                        h2 { class: "cue-series-end-title", "Thank you for watching!" }
                        p { class: "cue-ep-overview",
                            "The series {show_name} has ended here."
                        }
                        if let Some(ref prog) = progress_summary
                            && prog.total_aired > 0
                        {
                            p { class: "cue-page-sub cue-num", style: "margin-top: 6px;",
                                if prog.watched >= prog.total_aired {
                                    "Done · All {prog.watched} episodes watched"
                                } else {
                                    "{prog.watched} of {prog.total_aired} episodes watched"
                                }
                            }
                        }
                    }

                    section { class: "cue-ep-section", style: "margin-top: 18px;",
                        h2 { class: "cue-section-heading", "Rate the overall series" }
                        div { class: "cue-card-box",
                            div { class: "cue-stars", role: "radiogroup", aria_label: "Rate overall series out of 5 stars",
                                for star in 1_u8..=5_u8 {
                                    {
                                        let active = selected_draft_rating.is_some_and(|r| star <= r);
                                        let checked = selected_draft_rating == Some(star);
                                        let cls = if active { "cue-star-btn is-active" } else { "cue-star-btn" };
                                        rsx! {
                                            button {
                                                key: "series-star-{star}",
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
                                    onclick: move |_| {
                                        if let Some(r) = *draft_rating.peek() {
                                            state.set_title_rating(title_id, Some(r));
                                        }
                                    },
                                    if saved_rating.is_some() { "Update rating" } else { "Submit rating" }
                                }
                                if saved_rating.is_some() {
                                    button {
                                        r#type: "button",
                                        class: "cue-btn cue-btn-ghost cue-btn-sm",
                                        onclick: move |_| {
                                            draft_rating.set(None);
                                            state.set_title_rating(title_id, None);
                                        },
                                        "Clear"
                                    }
                                }
                                if let Some(r) = saved_rating {
                                    span { class: "cue-page-sub cue-num", "Your series rating: {r} / 5 ★" }
                                }
                            }
                        }
                    }
                }
            }
            SeriesOutcome::Upcoming {
                next_episode,
                release_date,
            } => {
                let countdown = release_date.map(|d| format_release_countdown(d, today));
                rsx! {
                    section { class: "cue-card-box cue-series-end-card",
                        h2 { class: "cue-series-end-title", "You’re caught up on {show_name}!" }
                        if let Some(ref ep) = next_episode {
                            p { class: "cue-ep-overview cue-num", style: "margin-top: 6px; font-weight: 600;",
                                "Next: S{ep.season:02}E{ep.number:02} · {ep.name}"
                            }
                        }
                        if let Some(date) = release_date {
                            div { style: "display: flex; flex-wrap: wrap; align-items: center; gap: 10px; margin-top: 10px;",
                                span { class: "cue-ep-overview cue-num",
                                    "Releases on {date}"
                                }
                                if let Some(cd) = countdown {
                                    span { class: "cue-release-pill cue-num", "{cd}" }
                                }
                            }
                        } else {
                            p { class: "cue-page-sub", style: "margin-top: 8px;",
                                "Next season / episode release date: TBA. The next episode hasn’t been announced with a release date yet."
                            }
                        }

                        div { style: "display: flex; flex-wrap: wrap; align-items: center; gap: 10px; margin-top: 16px;",
                            if is_planned {
                                span { class: "cue-release-pill", "✓ Added to Planned" }
                                Link { to: Route::Library {}, class: "cue-btn cue-btn-sm", "View in Library" }
                            } else {
                                button {
                                    r#type: "button",
                                    class: "cue-btn cue-btn-accent",
                                    onclick: move |_| state.set_tracking_state(title_id, TrackingState::Planned),
                                    "Add to Planned"
                                }
                            }
                        }
                    }
                }
            }
        }

        nav { class: "cue-ep-nav-bar", aria_label: "Series summary navigation",
            Link {
                to: Route::TitleDetail {
                    kind: "tv".to_string(),
                    id,
                },
                class: "cue-ep-nav-btn",
                span { class: "cue-page-sub", "← Back to show" }
                strong { "{show_name}" }
            }
            Link {
                to: Route::Library {},
                class: "cue-ep-nav-btn is-right",
                span { class: "cue-page-sub", "Browse list" }
                strong { "Go to Library →" }
            }
        }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cue_core::{TitleKind, TitleStatus};

    fn tv_title(status: TitleStatus) -> Title {
        Title {
            tmdb_id: 95396,
            kind: TitleKind::Tv,
            name: "Severance".to_string(),
            poster_path: None,
            status,
            first_air_date: NaiveDate::from_ymd_opt(2022, 2, 18),
            tint: None,
            details: Default::default(),
        }
    }

    fn ep(season: u32, number: u32, air_date: Option<NaiveDate>) -> Episode {
        Episode {
            title_id: TitleId::tv(95396),
            season,
            number,
            name: format!("S{season:02}E{number:02}"),
            air_date,
            runtime: Some(45),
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
    fn evaluate_series_outcome_detects_ended_vs_upcoming_with_dates() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 15).expect("valid date");

        let ended_title = tv_title(TitleStatus::Ended);
        let past_eps = vec![ep(1, 1, NaiveDate::from_ymd_opt(2024, 1, 1))];
        assert_eq!(
            evaluate_series_outcome(&ended_title, &past_eps, today),
            SeriesOutcome::Ended
        );

        let returning_title = tv_title(TitleStatus::ReturningSeries);
        let future_date = NaiveDate::from_ymd_opt(2027, 1, 20);
        let mixed_eps = vec![
            ep(1, 1, NaiveDate::from_ymd_opt(2024, 1, 1)),
            ep(2, 1, future_date),
        ];
        match evaluate_series_outcome(&returning_title, &mixed_eps, today) {
            SeriesOutcome::Upcoming {
                next_episode,
                release_date,
            } => {
                assert_eq!(next_episode.map(|e| (e.season, e.number)), Some((2, 1)));
                assert_eq!(release_date, future_date);
            }
            SeriesOutcome::Ended => panic!("expected Upcoming outcome"),
        }

        // Returning series with no future episode in cache yet still counts as Upcoming (TBA).
        match evaluate_series_outcome(&returning_title, &past_eps, today) {
            SeriesOutcome::Upcoming {
                next_episode,
                release_date,
            } => {
                assert_eq!(next_episode, None);
                assert_eq!(release_date, None);
            }
            SeriesOutcome::Ended => panic!("expected Upcoming TBA outcome"),
        }
    }

    #[test]
    fn format_release_countdown_handles_today_tomorrow_and_days() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 15).expect("valid date");
        assert_eq!(format_release_countdown(today, today), "Airs today");
        assert_eq!(
            format_release_countdown(NaiveDate::from_ymd_opt(2026, 12, 16).unwrap(), today),
            "Tomorrow"
        );
        assert_eq!(
            format_release_countdown(NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(), today),
            "In 5 days"
        );
    }

    #[test]
    fn final_aired_episode_and_season_completion_helpers_work() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 15).expect("valid date");
        let eps = vec![
            ep(0, 1, NaiveDate::from_ymd_opt(2024, 1, 1)),
            ep(1, 1, NaiveDate::from_ymd_opt(2024, 1, 1)),
            ep(1, 2, NaiveDate::from_ymd_opt(2024, 1, 8)),
            ep(2, 1, NaiveDate::from_ymd_opt(2027, 3, 1)),
        ];

        assert!(!is_final_aired_episode(&eps, 0, 1, today));
        assert!(!is_final_aired_episode(&eps, 1, 1, today));
        assert!(is_final_aired_episode(&eps, 1, 2, today));

        let mut watched = BTreeSet::new();
        assert!(season_finishes_aired_episodes(&eps, &watched, 1, today));

        let multi_aired = vec![
            ep(1, 1, NaiveDate::from_ymd_opt(2024, 1, 1)),
            ep(2, 1, NaiveDate::from_ymd_opt(2025, 1, 1)),
        ];
        assert!(!season_finishes_aired_episodes(
            &multi_aired,
            &watched,
            1,
            today
        ));
        watched.insert((1, 1));
        assert!(season_finishes_aired_episodes(
            &multi_aired,
            &watched,
            2,
            today
        ));
    }
}
