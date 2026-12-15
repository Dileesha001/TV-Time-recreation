//! Reactive application state, local-first actions, background hydration, and 5-second Undo.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use dioxus::prelude::*;

use cue_core::{
    Episode, EpisodeFeedback, EpisodeKey, EpisodeMood, Settings, Store, StoreResult,
    ThemePreference, Title, TitleId, TitleKind, TrackedTitle, TrackingState, WatchChangeSet,
    WatchedEpisode, mark_movie, mark_season, mark_show, mark_up_to, rewatch_episode,
    undo_watch_change, unmark_episode, unmark_movie,
};
use cue_tmdb::{map_movie_details, map_season_episodes, map_tv_details};

use crate::api::{ApiClient, ApiClientError, tmdb_image_url};
use crate::clock::{local_today, now_utc};
use crate::storage::AppStore;
use crate::tint::fallback_tint_for_id;

/// Reversible change stored in the 5-second Undo bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoAction {
    Watch(WatchChangeSet),
    RestoreTracked {
        tracked: TrackedTitle,
        watched: Vec<WatchedEpisode>,
    },
    RestoreStatus {
        title_id: TitleId,
        previous: Option<TrackedTitle>,
    },
}

/// Active Undo banner displayed at the bottom of the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoBanner {
    pub label: String,
    pub action: UndoAction,
}

fn tracking_status_label(state: TrackingState) -> &'static str {
    match state {
        TrackingState::Watching => "Watching",
        TrackingState::Planned => "Planned",
        TrackingState::Completed => "Done",
        TrackingState::Paused => "Paused",
        TrackingState::Dropped => "Dropped",
    }
}

/// Toggles an episode using "mark everything up to here" on unwatched episodes and
/// single-episode unmark on already-watched episodes.
pub async fn toggle_episode_with_up_to<S: Store>(
    store: &S,
    key: EpisodeKey,
    already_watched: bool,
    now: DateTime<Utc>,
) -> StoreResult<WatchChangeSet> {
    if already_watched {
        unmark_episode(store, key).await
    } else {
        mark_up_to(store, key, now).await
    }
}

/// Persists a tracking status update and returns the previous record for Undo.
pub async fn persist_status_change<S: Store>(
    store: &S,
    title_id: TitleId,
    new_state: TrackingState,
    now: DateTime<Utc>,
) -> StoreResult<(Option<TrackedTitle>, TrackedTitle)> {
    let previous = store.get_tracked_title(title_id).await?;
    let mut updated = previous.clone().unwrap_or(TrackedTitle {
        title_id,
        state: new_state,
        added_at: now,
        rating: None,
        note: None,
    });
    updated.state = new_state;
    store.put_tracked_title(updated.clone()).await?;
    Ok((previous, updated))
}

/// Reverts a tracked-title status change or library removal back to `previous`.
pub async fn revert_tracked_record<S: Store>(
    store: &S,
    title_id: TitleId,
    previous: Option<TrackedTitle>,
) -> StoreResult<()> {
    match previous {
        Some(prev) => store.put_tracked_title(prev).await,
        None => {
            let _ = store.delete_tracked_title(title_id).await?;
            Ok(())
        }
    }
}

/// Shared reactive state provided at the root of the Dioxus tree.
#[derive(Clone, Copy)]
pub struct AppState {
    pub store: Signal<AppStore>,
    pub initialized: Signal<bool>,
    pub storage_notice: Signal<Option<String>>,
    pub is_offline: Signal<bool>,
    pub last_error: Signal<Option<String>>,
    pub titles: Signal<BTreeMap<TitleId, Title>>,
    pub tracked: Signal<BTreeMap<TitleId, TrackedTitle>>,
    pub episodes: Signal<BTreeMap<TitleId, Vec<Episode>>>,
    pub watched: Signal<Vec<WatchedEpisode>>,
    pub episode_feedback: Signal<BTreeMap<EpisodeKey, EpisodeFeedback>>,
    pub settings: Signal<Settings>,
    pub undo: Signal<Option<UndoBanner>>,
    pub undo_seq: Signal<u64>,
    pub api: Signal<ApiClient>,
}

impl AppState {
    pub fn use_init() -> Self {
        let store = use_signal(AppStore::memory);
        let initialized = use_signal(|| false);
        let storage_notice = use_signal(|| None);
        let is_offline = use_signal(browser_is_offline);
        let last_error = use_signal(|| None);
        let titles = use_signal(BTreeMap::new);
        let tracked = use_signal(BTreeMap::new);
        let episodes = use_signal(BTreeMap::new);
        let watched = use_signal(Vec::new);
        let episode_feedback = use_signal(BTreeMap::new);
        let settings = use_signal(Settings::default);
        let undo = use_signal(|| None);
        let undo_seq = use_signal(|| 0_u64);
        let api = use_signal(ApiClient::default);

        let state = Self {
            store,
            initialized,
            storage_notice,
            is_offline,
            last_error,
            titles,
            tracked,
            episodes,
            watched,
            episode_feedback,
            settings,
            undo,
            undo_seq,
            api,
        };

        use_effect(move || {
            if *state.initialized.peek() {
                return;
            }
            install_connectivity_listeners(state.is_offline);
            let mut st = state;
            spawn(async move {
                st.open_and_hydrate().await;
            });
        });

        state
    }

    /// Opens IndexedDB (with fallback notice on error) and hydrates all reactive signals.
    pub async fn open_and_hydrate(&mut self) {
        let (opened_store, notice) = AppStore::open_default().await;
        self.store.set(opened_store);
        self.storage_notice.set(notice);
        self.reload_from_store().await;
        self.initialized.set(true);
    }

    pub async fn reload_from_store(&mut self) {
        let store = self.store.read().clone();
        match store.list_titles().await {
            Ok(title_list) => {
                let mut map = BTreeMap::new();
                let mut ep_map = BTreeMap::new();
                for title in title_list {
                    let id = title.id();
                    if let Ok(eps) = store.list_episodes(id).await {
                        ep_map.insert(id, eps);
                    }
                    map.insert(id, title);
                }
                self.titles.set(map);
                self.episodes.set(ep_map);
            }
            Err(err) => {
                self.last_error
                    .set(Some(format!("Couldn’t read saved titles ({err}).")));
            }
        }
        if let Ok(tracked_list) = store.list_tracked_titles().await {
            let map = tracked_list
                .into_iter()
                .map(|item| (item.title_id, item))
                .collect();
            self.tracked.set(map);
        }
        if let Ok(watched_list) = store.list_watched_episodes(None).await {
            self.watched.set(watched_list);
        }
        if let Ok(feedback_list) = store.list_episode_feedback(None).await {
            let map = feedback_list
                .into_iter()
                .map(|item| (item.episode_key(), item))
                .collect();
            self.episode_feedback.set(map);
        }
        if let Ok(loaded_settings) = store.get_settings().await {
            self.settings.set(loaded_settings);
        }
    }

    pub fn api_client(&self) -> ApiClient {
        self.api.read().clone()
    }

    pub fn clear_error(&mut self) {
        self.last_error.set(None);
    }

    fn show_undo(&mut self, label: impl Into<String>, action: UndoAction) {
        let next_seq = *self.undo_seq.peek() + 1;
        self.undo_seq.set(next_seq);
        self.undo.set(Some(UndoBanner {
            label: label.into(),
            action,
        }));

        #[cfg(target_arch = "wasm32")]
        {
            let mut undo_sig = self.undo;
            let seq_sig = self.undo_seq;
            spawn(async move {
                sleep_ms_browser(5_000).await;
                if *seq_sig.peek() == next_seq {
                    undo_sig.set(None);
                }
            });
        }
    }

    pub fn dismiss_undo(&mut self) {
        let next_seq = *self.undo_seq.peek() + 1;
        self.undo_seq.set(next_seq);
        self.undo.set(None);
    }

    fn apply_watch_change_to_signal(&mut self, changes: &WatchChangeSet) {
        if changes.is_empty() {
            return;
        }
        let mut list = self.watched.write();
        if !changes.removed.is_empty() {
            list.retain(|item| !changes.removed.contains(item));
        }
        for added in &changes.added {
            if !list.contains(added) {
                list.push(added.clone());
            }
        }
    }

    /// Saves a title + tracking state locally first, then hydrates full details/seasons if TV.
    pub fn track_title(&mut self, mut title: Title, new_state: TrackingState) {
        let id = title.id();
        if let Some(existing) = self.titles.peek().get(&id)
            && title.tint.is_none()
        {
            title.tint = existing.tint.clone();
        }
        if title.tint.is_none() && title.poster_path.is_none() {
            title.tint = Some(fallback_tint_for_id(id));
        }

        let previous_tracked = self.tracked.peek().get(&id).cloned();
        let tracked_record = TrackedTitle {
            title_id: id,
            state: new_state,
            added_at: previous_tracked
                .as_ref()
                .map(|t| t.added_at)
                .unwrap_or_else(now_utc),
            rating: previous_tracked.as_ref().and_then(|t| t.rating),
            note: previous_tracked.as_ref().and_then(|t| t.note.clone()),
        };

        self.titles.write().insert(id, title.clone());
        self.tracked.write().insert(id, tracked_record.clone());

        if previous_tracked
            .as_ref()
            .is_none_or(|prev| prev.state != new_state)
        {
            self.show_undo(
                format!("Added to {}.", tracking_status_label(new_state)),
                UndoAction::RestoreStatus {
                    title_id: id,
                    previous: previous_tracked,
                },
            );
        }

        let store = self.store.read().clone();
        let mut state_clone = *self;
        spawn(async move {
            if let Err(err) = store.put_title(title.clone()).await {
                state_clone
                    .last_error
                    .set(Some(format!("Couldn’t save title ({err}).")));
                return;
            }
            if let Err(err) = store.put_tracked_title(tracked_record).await {
                state_clone
                    .last_error
                    .set(Some(format!("Couldn’t save tracking status ({err}).")));
                return;
            }
            let _ = state_clone.refresh_title_from_api(id).await;
        });
    }

    /// Updates tracking status for an already-known title with 5-second Undo.
    pub fn set_tracking_state(&mut self, title_id: TitleId, new_state: TrackingState) {
        let previous = self.tracked.peek().get(&title_id).cloned();
        if previous.as_ref().is_some_and(|p| p.state == new_state) {
            return;
        }
        let now = now_utc();
        let mut tracked_record = previous.clone().unwrap_or(TrackedTitle {
            title_id,
            state: new_state,
            added_at: now,
            rating: None,
            note: None,
        });
        tracked_record.state = new_state;
        self.tracked
            .write()
            .insert(title_id, tracked_record.clone());

        self.show_undo(
            format!("Moved to {}.", tracking_status_label(new_state)),
            UndoAction::RestoreStatus { title_id, previous },
        );

        let store = self.store.read().clone();
        let mut state = *self;
        spawn(async move {
            if let Err(err) = persist_status_change(&store, title_id, new_state, now).await {
                state
                    .last_error
                    .set(Some(format!("Couldn’t update status ({err}).")));
            }
        });
    }

    /// Removes a title from the user's library immediately with 5-second Undo.
    pub fn remove_from_library(&mut self, title_id: TitleId) {
        let Some(prev_tracked) = self.tracked.write().remove(&title_id) else {
            return;
        };
        let store = self.store.read().clone();
        let mut state = *self;
        spawn(async move {
            if let Err(err) = store.delete_tracked_title(title_id).await {
                state
                    .last_error
                    .set(Some(format!("Couldn’t remove title ({err}).")));
            }
        });
        self.show_undo(
            "Removed from library.",
            UndoAction::RestoreTracked {
                tracked: prev_tracked,
                watched: Vec::new(),
            },
        );
    }

    /// Marks all non-special episodes up to and including `key` watched (or unmarks `key` if already watched)
    /// immediately, writing locally first and offering 5-second Undo.
    pub fn toggle_episode(&mut self, key: EpisodeKey) {
        let already_watched = self.watched.peek().iter().any(|w| w.episode_key() == key);
        let needs_tracking = !already_watched
            && !self.tracked.peek().contains_key(&key.title_id)
            && self.titles.peek().contains_key(&key.title_id);
        let store = self.store.read().clone();
        let mut state = *self;
        let now = now_utc();

        if needs_tracking {
            let tracked_record = TrackedTitle {
                title_id: key.title_id,
                state: TrackingState::Watching,
                added_at: now,
                rating: None,
                note: None,
            };
            state.tracked.write().insert(key.title_id, tracked_record);
        }

        spawn(async move {
            if needs_tracking {
                let _ =
                    persist_status_change(&store, key.title_id, TrackingState::Watching, now).await;
            }
            match toggle_episode_with_up_to(&store, key, already_watched, now).await {
                Ok(changes) if !changes.is_empty() => {
                    let added_count = changes.added.len();
                    state.apply_watch_change_to_signal(&changes);
                    let label = if already_watched {
                        "Unmarked watched.".to_string()
                    } else if added_count == 1 {
                        "Marked watched.".to_string()
                    } else {
                        format!("Marked {added_count} episodes watched.")
                    };
                    state.show_undo(label, UndoAction::Watch(changes));
                }
                Ok(_) => {}
                Err(err) => {
                    state
                        .last_error
                        .set(Some(format!("Couldn’t save watch change ({err}).")));
                }
            }
        });
    }

    /// Appends a rewatch record for `key` with 5-second Undo.
    pub fn log_rewatch_episode(&mut self, key: EpisodeKey) {
        let store = self.store.read().clone();
        let mut state = *self;
        let now = now_utc();

        spawn(async move {
            match rewatch_episode(&store, key, now).await {
                Ok(changes) if !changes.is_empty() => {
                    state.apply_watch_change_to_signal(&changes);
                    state.show_undo("Logged rewatch.", UndoAction::Watch(changes));
                }
                Ok(_) => {}
                Err(err) => {
                    state
                        .last_error
                        .set(Some(format!("Couldn’t save rewatch ({err}).")));
                }
            }
        });
    }

    /// Saves or clears personal rating (1..=5), mood tag, and private note for an episode.
    pub fn save_episode_feedback(
        &mut self,
        key: EpisodeKey,
        rating: Option<u8>,
        mood: Option<EpisodeMood>,
        note: Option<String>,
    ) {
        let clamped_rating = rating.map(|r| r.clamp(1, 5));
        let cleaned_note = note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        let feedback = EpisodeFeedback {
            title_id: key.title_id,
            season: key.season,
            number: key.number,
            rating: clamped_rating,
            mood,
            note: cleaned_note,
            updated_at: now_utc(),
        };

        let remove_record = feedback.is_empty();
        if remove_record {
            self.episode_feedback.write().remove(&key);
        } else {
            self.episode_feedback.write().insert(key, feedback.clone());
        }

        let store = self.store.read().clone();
        let mut state = *self;
        spawn(async move {
            let res = if remove_record {
                store.delete_episode_feedback(key).await.map(|_| ())
            } else {
                store.put_episode_feedback(feedback).await
            };
            if let Err(err) = res {
                state
                    .last_error
                    .set(Some(format!("Couldn’t save episode notes ({err}).")));
            }
        });
    }

    /// Marks or unmarks a movie immediately with 5-second Undo.
    pub fn toggle_movie(&mut self, title_id: TitleId) {
        let already_watched = self.watched.peek().iter().any(|w| w.title_id == title_id);
        let store = self.store.read().clone();
        let mut state = *self;
        let now = now_utc();

        spawn(async move {
            let res = if already_watched {
                unmark_movie(&store, title_id).await
            } else {
                mark_movie(&store, title_id, now).await
            };
            match res {
                Ok(changes) if !changes.is_empty() => {
                    state.apply_watch_change_to_signal(&changes);
                    let label = if already_watched {
                        "Unmarked watched."
                    } else {
                        "Marked watched."
                    };
                    state.show_undo(label, UndoAction::Watch(changes));
                }
                Ok(_) => {}
                Err(err) => {
                    state
                        .last_error
                        .set(Some(format!("Couldn’t save movie watch change ({err}).")));
                }
            }
        });
    }

    /// Marks every aired episode in `season` watched with 5-second Undo.
    pub fn mark_season_watched(&mut self, title_id: TitleId, season: u32) {
        let store = self.store.read().clone();
        let mut state = *self;
        let today = local_today();
        let now = now_utc();

        spawn(async move {
            if let Ok(changes) = mark_season(&store, title_id, season, Some(today), now).await
                && !changes.is_empty()
            {
                let count = changes.added.len();
                state.apply_watch_change_to_signal(&changes);
                state.show_undo(
                    format!("Marked {count} episodes watched."),
                    UndoAction::Watch(changes),
                );
            }
        });
    }

    /// Marks the entire show (all known aired episodes) watched with 5-second Undo.
    pub fn mark_whole_show(&mut self, title_id: TitleId) {
        let store = self.store.read().clone();
        let mut state = *self;
        let today = local_today();
        let now = now_utc();

        spawn(async move {
            if let Ok(changes) = mark_show(&store, title_id, Some(today), now).await
                && !changes.is_empty()
            {
                let count = changes.added.len();
                state.apply_watch_change_to_signal(&changes);
                state.show_undo(
                    format!("Marked {count} episodes watched."),
                    UndoAction::Watch(changes),
                );
            }
        });
    }

    /// Reverses the active Undo banner action and clears the banner.
    pub fn undo_last(&mut self) {
        let Some(banner) = self.undo.peek().clone() else {
            return;
        };
        self.dismiss_undo();
        let store = self.store.read().clone();
        let mut state = *self;

        spawn(async move {
            match banner.action {
                UndoAction::Watch(changes) => {
                    if undo_watch_change(&store, &changes).await.is_ok() {
                        let reverse = WatchChangeSet {
                            added: changes.removed,
                            removed: changes.added,
                        };
                        state.apply_watch_change_to_signal(&reverse);
                    }
                }
                UndoAction::RestoreTracked { tracked, watched } => {
                    if revert_tracked_record(&store, tracked.title_id, Some(tracked.clone()))
                        .await
                        .is_ok()
                    {
                        state.tracked.write().insert(tracked.title_id, tracked);
                        for w in watched {
                            let _ = store.put_watched_episode(w.clone()).await;
                            state.watched.write().push(w);
                        }
                    }
                }
                UndoAction::RestoreStatus { title_id, previous } => {
                    if revert_tracked_record(&store, title_id, previous.clone())
                        .await
                        .is_ok()
                    {
                        match previous {
                            Some(prev) => {
                                state.tracked.write().insert(title_id, prev);
                            }
                            None => {
                                state.tracked.write().remove(&title_id);
                            }
                        }
                    }
                }
            }
        });
    }

    fn persist_settings(&mut self, next: Settings) {
        self.settings.set(next.clone());
        let store = self.store.read().clone();
        let mut state = *self;
        spawn(async move {
            if let Err(err) = store.put_settings(next).await {
                state
                    .last_error
                    .set(Some(format!("Couldn’t save settings ({err}).")));
            }
        });
    }

    /// Persists and applies a theme preference (`system`, `dark`, `light`).
    pub fn set_theme(&mut self, theme: ThemePreference) {
        let mut next = self.settings.peek().clone();
        next.theme = theme;
        self.persist_settings(next);
    }

    /// Persists and applies the user's region code (e.g. `"US"`, `"GB"`).
    pub fn set_region(&mut self, region: String) {
        let mut next = self.settings.peek().clone();
        next.region = region;
        self.persist_settings(next);
    }

    /// Persists and applies quiet mode (hides optional prompts and hints).
    pub fn set_quiet_mode(&mut self, quiet_mode: bool) {
        let mut next = self.settings.peek().clone();
        next.quiet_mode = quiet_mode;
        self.persist_settings(next);
    }

    /// Deletes all tracked data, cached titles/episodes, watch history, and settings on this device.
    pub async fn delete_all_data(&mut self) -> Result<(), String> {
        self.dismiss_undo();
        let store = self.store.read().clone();
        store
            .clear_all()
            .await
            .map_err(|err| format!("Couldn’t delete local data ({err})."))?;
        self.titles.set(BTreeMap::new());
        self.tracked.set(BTreeMap::new());
        self.episodes.set(BTreeMap::new());
        self.watched.set(Vec::new());
        self.episode_feedback.set(BTreeMap::new());
        self.settings.set(Settings::default());
        Ok(())
    }

    /// Seeds 500 demo titles into the local store in debug builds only.
    #[cfg(debug_assertions)]
    pub async fn seed_demo_500(&mut self) -> Result<usize, String> {
        let store = self.store.read().clone();
        let count = crate::demo::seed_demo_data(&store, 500, local_today(), now_utc())
            .await
            .map_err(|err| format!("Couldn’t seed demo titles ({err})."))?;
        self.reload_from_store().await;
        Ok(count)
    }

    /// Refreshes title details + seasons from `cue-api` and computes poster tint if missing.
    pub async fn refresh_title_from_api(&mut self, id: TitleId) -> Result<(), ApiClientError> {
        let api = self.api_client();
        let store = self.store.read().clone();
        let existing_tint = self.titles.peek().get(&id).and_then(|t| t.tint.clone());

        let result: Result<(), ApiClientError> = async {
            match id.kind {
                TitleKind::Tv => {
                    let details = api.get_tv_details(id.tmdb_id).await?;
                    let mut title = map_tv_details(&details)
                        .map_err(|err| ApiClientError::Decode(err.to_string()))?;
                    title.tint = existing_tint;
                    if title.tint.is_none() {
                        title.tint = Some(resolve_tint(&title).await);
                    }

                    let mut season_numbers: Vec<u32> = details
                        .seasons
                        .iter()
                        .filter_map(|s| s.season_number)
                        .filter(|&n| n >= 0)
                        .filter_map(|n| u32::try_from(n).ok())
                        .collect();
                    if season_numbers.is_empty()
                        && let Some(count) = details.number_of_seasons
                    {
                        season_numbers = (1..=count).collect();
                    }

                    let mut all_episodes = Vec::new();
                    for season_num in season_numbers {
                        if let Ok(season_details) = api.get_season(id.tmdb_id, season_num).await
                            && let Ok(eps) = map_season_episodes(&season_details, id.tmdb_id)
                        {
                            all_episodes.extend(eps);
                        }
                    }

                    let _ = store.put_title(title.clone()).await;
                    self.titles.write().insert(id, title);

                    if !all_episodes.is_empty() {
                        let _ = store.put_episodes(all_episodes.clone()).await;
                        let mut merged = all_episodes;
                        merged.sort_by_key(Episode::key);
                        self.episodes.write().insert(id, merged);
                    }
                }
                TitleKind::Movie => {
                    let details = api.get_movie_details(id.tmdb_id).await?;
                    let mut title = map_movie_details(&details)
                        .map_err(|err| ApiClientError::Decode(err.to_string()))?;
                    title.tint = existing_tint;
                    if title.tint.is_none() {
                        title.tint = Some(resolve_tint(&title).await);
                    }
                    let _ = store.put_title(title.clone()).await;
                    self.titles.write().insert(id, title);
                }
            }
            Ok(())
        }
        .await;

        if matches!(result, Err(ApiClientError::Offline)) {
            self.is_offline.set(true);
        }
        result
    }

    /// Hydrates a single TV season (and parent title if missing) from `cue-api`.
    pub async fn refresh_season_from_api(
        &mut self,
        tv_id: u64,
        season: u32,
    ) -> Result<(), ApiClientError> {
        let api = self.api_client();
        let store = self.store.read().clone();
        let title_id = TitleId::tv(tv_id);

        if !self.titles.peek().contains_key(&title_id) {
            let details = api.get_tv_details(tv_id).await?;
            let mut title =
                map_tv_details(&details).map_err(|err| ApiClientError::Decode(err.to_string()))?;
            if title.tint.is_none() {
                title.tint = Some(resolve_tint(&title).await);
            }
            let _ = store.put_title(title.clone()).await;
            self.titles.write().insert(title_id, title);
        }

        let season_details = api.get_season(tv_id, season).await?;
        let eps = map_season_episodes(&season_details, tv_id)
            .map_err(|err| ApiClientError::Decode(err.to_string()))?;

        if !eps.is_empty() {
            let _ = store.put_episodes(eps.clone()).await;
            let mut existing = self
                .episodes
                .peek()
                .get(&title_id)
                .cloned()
                .unwrap_or_default();
            existing.retain(|ep| ep.season != season);
            existing.extend(eps);
            existing.sort_by_key(Episode::key);
            self.episodes.write().insert(title_id, existing);
        }
        Ok(())
    }
}

fn browser_is_offline() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .map(|w| !w.navigator().on_line())
            .unwrap_or(false)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        false
    }
}

fn install_connectivity_listeners(mut is_offline: Signal<bool>) {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        use wasm_bindgen::closure::Closure;

        let Some(window) = web_sys::window() else {
            return;
        };
        is_offline.set(!window.navigator().on_line());

        let mut offline_sig = is_offline;
        let on_offline = Closure::wrap(Box::new(move || {
            offline_sig.set(true);
        }) as Box<dyn FnMut()>);

        let mut online_sig = is_offline;
        let on_online = Closure::wrap(Box::new(move || {
            online_sig.set(false);
        }) as Box<dyn FnMut()>);

        let _ =
            window.add_event_listener_with_callback("offline", on_offline.as_ref().unchecked_ref());
        let _ =
            window.add_event_listener_with_callback("online", on_online.as_ref().unchecked_ref());
        on_offline.forget();
        on_online.forget();
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = &mut is_offline;
    }
}

async fn resolve_tint(title: &Title) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(url) = tmdb_image_url("w92", title.poster_path.as_deref()) {
            return crate::tint::extract_poster_tint(&url, title.id()).await;
        }
    }
    let _ = tmdb_image_url("w92", title.poster_path.as_deref());
    fallback_tint_for_id(title.id())
}

#[cfg(target_arch = "wasm32")]
async fn sleep_ms_browser(ms: i32) {
    use wasm_bindgen::JsValue;
    use wasm_bindgen_futures::JsFuture;

    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        if let Some(window) = web_sys::window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
        } else {
            let _ = resolve.call0(&JsValue::UNDEFINED);
        }
    });
    let _ = JsFuture::from(promise).await;
}

#[cfg(test)]
mod tests {
    use futures_executor::block_on;

    use super::*;
    use crate::storage::codec::{KeyedStore, SimKvDb};

    #[test]
    fn status_change_and_removal_are_both_reversible() {
        block_on(async {
            let store = KeyedStore::new(SimKvDb::new());
            let id = TitleId::tv(95396);
            let now = DateTime::from_timestamp(1_765_800_000, 0).expect("valid ts");

            let (prev_initial, added) =
                persist_status_change(&store, id, TrackingState::Watching, now)
                    .await
                    .expect("add watching");
            assert_eq!(prev_initial, None);
            assert_eq!(added.state, TrackingState::Watching);

            let (prev_watching, paused) =
                persist_status_change(&store, id, TrackingState::Paused, now)
                    .await
                    .expect("change to paused");
            assert_eq!(
                prev_watching.as_ref().map(|t| t.state),
                Some(TrackingState::Watching)
            );
            assert_eq!(paused.state, TrackingState::Paused);

            // Undo status change -> restores Watching.
            revert_tracked_record(&store, id, prev_watching)
                .await
                .expect("revert to watching");
            assert_eq!(
                store.get_tracked_title(id).await.unwrap().map(|t| t.state),
                Some(TrackingState::Watching)
            );

            // Remove from library and undo -> restores Watching.
            let before_remove = store.get_tracked_title(id).await.unwrap();
            assert!(store.delete_tracked_title(id).await.unwrap());
            assert_eq!(store.get_tracked_title(id).await.unwrap(), None);

            revert_tracked_record(&store, id, before_remove)
                .await
                .expect("undo removal");
            assert_eq!(
                store.get_tracked_title(id).await.unwrap().map(|t| t.state),
                Some(TrackingState::Watching)
            );
        });
    }

    #[test]
    fn toggle_episode_marks_up_to_target_and_unmarks_single_episode() {
        use chrono::NaiveDate;

        block_on(async {
            let store = KeyedStore::new(SimKvDb::new());
            let id = TitleId::tv(95396);
            let now = DateTime::from_timestamp(1_765_800_000, 0).expect("valid ts");

            let make_ep = |season: u32, number: u32| Episode {
                title_id: id,
                season,
                number,
                name: format!("S{season:02}E{number:02}"),
                air_date: NaiveDate::from_ymd_opt(2024, 1, 1),
                runtime: Some(45),
                overview: None,
                still_path: None,
                episode_type: None,
                tmdb_rating_tenths: None,
                tmdb_vote_count: None,
                crew: Vec::new(),
                guest_stars: Vec::new(),
            };
            store
                .put_episodes(vec![
                    make_ep(0, 1),
                    make_ep(1, 1),
                    make_ep(1, 2),
                    make_ep(1, 3),
                    make_ep(1, 4),
                ])
                .await
                .unwrap();

            let s1e3 = EpisodeKey {
                title_id: id,
                season: 1,
                number: 3,
            };
            let added = toggle_episode_with_up_to(&store, s1e3, false, now)
                .await
                .expect("mark up to s1e3");
            assert_eq!(added.added.len(), 3);
            let watched_nums: Vec<(u32, u32)> = store
                .list_watched_episodes(Some(id))
                .await
                .unwrap()
                .into_iter()
                .map(|w| (w.season, w.number))
                .collect();
            assert_eq!(watched_nums, vec![(1, 1), (1, 2), (1, 3)]);

            // Tapping an already-watched episode unmarks only that single episode.
            let unmarked = toggle_episode_with_up_to(&store, s1e3, true, now)
                .await
                .expect("unmark s1e3");
            assert_eq!(unmarked.removed.len(), 1);
            let remaining: Vec<(u32, u32)> = store
                .list_watched_episodes(Some(id))
                .await
                .unwrap()
                .into_iter()
                .map(|w| (w.season, w.number))
                .collect();
            assert_eq!(remaining, vec![(1, 1), (1, 2)]);

            // Specials mark only that special episode.
            let special = EpisodeKey {
                title_id: id,
                season: 0,
                number: 1,
            };
            let special_change = toggle_episode_with_up_to(&store, special, false, now)
                .await
                .expect("mark special");
            assert_eq!(special_change.added.len(), 1);
            assert_eq!(special_change.added[0].season, 0);
        });
    }
}
