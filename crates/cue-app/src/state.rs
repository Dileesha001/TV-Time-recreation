//! Reactive application state, local-first actions, background hydration, and 5-second Undo.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, Utc};
use dioxus::core::spawn_forever;
use dioxus::prelude::*;

use cue_core::{
    CustomList, Episode, EpisodeFeedback, EpisodeKey, EpisodeMood, RefreshConfig, SeasonFeedback,
    SeasonKey, Settings, Store, StoreResult, SyncScheduleConfig, SyncSchedulerState,
    ThemePreference, Title, TitleId, TitleKind, TrackedTitle, TrackingState, WatchChangeSet,
    WatchedEpisode, add_title_to_list, collect_synced_title_ids, create_custom_list, has_aired,
    is_airing_today, mark_movie, mark_season, mark_show, mark_up_to, move_list_item,
    plan_watching_refresh, remove_title_from_list, rename_custom_list, rewatch_episode,
    undo_watch_change, unmark_episode, unmark_movie,
};
use cue_tmdb::{
    TmdbMediaSummary, map_episode, map_movie_details, map_season_episodes, map_tv_details,
    map_watch_providers_response,
};

use crate::api::{ApiClient, ApiClientError, tmdb_image_url};
use crate::clock::{local_today, now_utc};
use crate::local_cache::{
    CachedTrending, is_trending_fresh, load_cached_trending, load_refresh_log,
    save_cached_trending, save_refresh_log,
};
use crate::pwa::{PwaStatus, install_pwa_listener, read_pwa_status};
use crate::storage::AppStore;
use crate::storage_safety::{StorageHealth, probe_and_persist_storage};
use crate::sync_client::{load_sync_credentials, load_sync_state, run_sync_cycle};
use crate::tint::fallback_tint_for_id;

/// Reversible change stored in the 5-second Undo bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoAction {
    Watch {
        changes: WatchChangeSet,
        previous_tracked: Option<(TitleId, Option<TrackedTitle>)>,
    },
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

/// Computes automatic tracking-state transitions after watch history changes.
///
/// - Watching an episode of a `Planned` (or untracked) title transitions it to `Watching`.
/// - Watching the final episode of an ended TV series (or watching a movie) transitions it to
///   `Completed` ("Done").
/// - Unwatching from `Completed` returns the title to `Watching`.
pub fn resolve_auto_tracking_state(
    title: &Title,
    current: Option<TrackingState>,
    episodes: &[Episode],
    watched: &[WatchedEpisode],
    today: NaiveDate,
) -> Option<TrackingState> {
    let title_id = title.id();
    let has_any_watch = watched.iter().any(|w| w.title_id == title_id);

    if title.kind == TitleKind::Movie {
        return if has_any_watch {
            (current != Some(TrackingState::Completed)).then_some(TrackingState::Completed)
        } else if current == Some(TrackingState::Completed) {
            Some(TrackingState::Watching)
        } else {
            None
        };
    }

    let mut non_special: Vec<&Episode> = episodes
        .iter()
        .filter(|ep| ep.title_id == title_id && !ep.is_special())
        .collect();
    non_special.sort_by_key(|ep| (ep.season, ep.number));
    non_special.dedup_by_key(|ep| (ep.season, ep.number));

    let watched_non_special: BTreeSet<(u32, u32)> = watched
        .iter()
        .filter(|w| w.title_id == title_id && w.season > 0)
        .map(|w| (w.season, w.number))
        .collect();

    let all_non_special_watched = !non_special.is_empty()
        && non_special
            .iter()
            .all(|ep| watched_non_special.contains(&(ep.season, ep.number)));
    let has_unreleased_next = non_special.iter().any(|ep| !has_aired(ep.air_date, today));

    if all_non_special_watched && title.status.is_ended() {
        (current != Some(TrackingState::Completed)).then_some(TrackingState::Completed)
    } else if has_any_watch {
        if current.is_none()
            || current == Some(TrackingState::Planned)
            || (current == Some(TrackingState::Completed)
                && (!all_non_special_watched || !title.status.is_ended() || has_unreleased_next))
        {
            Some(TrackingState::Watching)
        } else {
            None
        }
    } else if current == Some(TrackingState::Completed) {
        Some(TrackingState::Watching)
    } else {
        None
    }
}

/// Synchronizes persisted [`TrackedTitle`] state in `store` based on current title/episodes/watched
/// state. Returns `Some((previous_tracked, updated_tracked))` if the status changed.
pub async fn sync_auto_tracking_state_in_store<S: Store>(
    store: &S,
    title_id: TitleId,
    today: NaiveDate,
    now: DateTime<Utc>,
) -> StoreResult<Option<(Option<TrackedTitle>, TrackedTitle)>> {
    let Some(title) = store.get_title(title_id).await? else {
        return Ok(None);
    };
    let previous = store.get_tracked_title(title_id).await?;
    let current_state = previous.as_ref().map(|t| t.state);
    let episodes = if title.kind == TitleKind::Tv {
        store.list_episodes(title_id).await?
    } else {
        Vec::new()
    };
    let watched = store.list_watched_episodes(Some(title_id)).await?;

    let Some(next_state) =
        resolve_auto_tracking_state(&title, current_state, &episodes, &watched, today)
    else {
        return Ok(None);
    };
    if current_state == Some(next_state) {
        return Ok(None);
    }

    let (prev, updated) = persist_status_change(store, title_id, next_state, now).await?;
    Ok(Some((prev, updated)))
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
    pub season_feedback: Signal<BTreeMap<SeasonKey, SeasonFeedback>>,
    pub custom_lists: Signal<Vec<CustomList>>,
    pub trending_items: Signal<Vec<TmdbMediaSummary>>,
    pub trending_fetched_at_ms: Signal<Option<i64>>,
    pub settings: Signal<Settings>,
    pub undo: Signal<Option<UndoBanner>>,
    pub undo_seq: Signal<u64>,
    pub api: Signal<ApiClient>,
    pub pwa: Signal<PwaStatus>,
    pub storage_health: Signal<StorageHealth>,
    pub low_storage_dismissed: Signal<bool>,
    pub sync_status: Signal<SyncSchedulerState>,
    pub sync_debounce_seq: Signal<u64>,
}

impl AppState {
    /// Counts unwatched non-special episodes and unreleased/releasing Watching titles airing today.
    pub fn airing_today_count(&self, today: NaiveDate) -> usize {
        let titles = self.titles.read();
        let tracked = self.tracked.read();
        let episodes = self.episodes.read();
        let watched = self.watched.read();
        let mut count = 0usize;

        for (id, item) in tracked.iter() {
            if item.state != TrackingState::Watching {
                continue;
            }
            let Some(title) = titles.get(id) else {
                continue;
            };
            if title.kind == TitleKind::Tv {
                let eps = episodes.get(id).map(Vec::as_slice).unwrap_or(&[]);
                for ep in eps {
                    if !ep.is_special()
                        && is_airing_today(ep.air_date, today)
                        && !watched.iter().any(|w| {
                            w.title_id == *id && w.season == ep.season && w.number == ep.number
                        })
                    {
                        count += 1;
                    }
                }
            } else if is_airing_today(title.first_air_date, today)
                && !watched.iter().any(|w| w.title_id == *id)
            {
                count += 1;
            }
        }
        count
    }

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
        let season_feedback = use_signal(BTreeMap::new);
        let custom_lists = use_signal(Vec::new);
        let initial_trending = load_cached_trending();
        let trending_items = use_signal(|| {
            initial_trending
                .as_ref()
                .map(|c| c.items.clone())
                .unwrap_or_default()
        });
        let trending_fetched_at_ms =
            use_signal(|| initial_trending.as_ref().map(|c| c.fetched_at_ms));
        let settings = use_signal(Settings::default);
        let undo = use_signal(|| None);
        let undo_seq = use_signal(|| 0_u64);
        let api = use_signal(ApiClient::default);
        let pwa = use_signal(read_pwa_status);
        let storage_health = use_signal(StorageHealth::default);
        let low_storage_dismissed = use_signal(|| false);
        let sync_status = use_signal(|| {
            SyncSchedulerState::new(
                load_sync_credentials().is_some(),
                load_sync_state().outbox.len(),
            )
        });
        let sync_debounce_seq = use_signal(|| 0_u64);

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
            season_feedback,
            custom_lists,
            trending_items,
            trending_fetched_at_ms,
            settings,
            undo,
            undo_seq,
            api,
            pwa,
            storage_health,
            low_storage_dismissed,
            sync_status,
            sync_debounce_seq,
        };

        use_effect(move || {
            if *state.initialized.peek() {
                return;
            }
            install_connectivity_listeners(state);
            install_pwa_listener(state.pwa);
            let mut st = state;
            spawn(async move {
                st.open_and_hydrate().await;
                let health = probe_and_persist_storage().await;
                st.storage_health.set(health);
                st.trigger_background_sync(false);
                st.run_background_watching_refresh().await;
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
        if let Ok(sf_list) = store.list_season_feedback(None).await {
            let map = sf_list
                .into_iter()
                .map(|item| (item.season_key(), item))
                .collect();
            self.season_feedback.set(map);
        }
        if let Ok(lists) = store.list_custom_lists().await {
            self.custom_lists.set(lists);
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

    /// Syncs `sync_status.enabled` and queued outbox count from local storage.
    pub fn refresh_sync_enabled_status(&mut self) {
        let enabled = load_sync_credentials().is_some();
        let pending = load_sync_state().outbox.len();
        self.sync_status.write().set_enabled(enabled, pending);
    }

    /// Records the outcome of a manual sync triggered on `/sync`.
    pub fn record_manual_sync_result(&mut self, result: Result<usize, String>) {
        let now_ms = now_utc().timestamp_millis();
        match result {
            Ok(remaining) => {
                self.sync_status.write().record_success(now_ms, remaining);
            }
            Err(err) => {
                let remaining = load_sync_state().outbox.len();
                self.sync_status.write().record_failure(
                    now_ms,
                    err,
                    remaining,
                    SyncScheduleConfig::default(),
                );
            }
        }
    }

    /// Schedules a debounced background E2EE sync cycle when sync credentials exist.
    pub fn notify_local_data_changed(&mut self) {
        if load_sync_credentials().is_none() {
            return;
        }
        let cfg = SyncScheduleConfig::default();
        let now_ms = now_utc().timestamp_millis();
        let delay_opt = {
            let mut st = self.sync_status.write();
            st.enabled = true;
            st.mark_local_change(now_ms, cfg)
        };
        let Some(delay_ms) = delay_opt else {
            return;
        };
        let next_seq = self.sync_debounce_seq.peek().wrapping_add(1);
        self.sync_debounce_seq.set(next_seq);
        let mut state = *self;
        spawn_forever(async move {
            sleep_ms_browser(delay_ms as i32).await;
            if *state.sync_debounce_seq.peek() != next_seq {
                return;
            }
            if *state.is_offline.peek() {
                return;
            }
            state.trigger_background_sync(false);
        });
    }

    /// Runs a quiet background E2EE sync cycle if allowed by debounce/focus/backoff rules.
    pub fn trigger_background_sync(&mut self, force: bool) {
        let Some(creds) = load_sync_credentials() else {
            self.sync_status.write().set_enabled(false, 0);
            return;
        };
        let cfg = SyncScheduleConfig::default();
        let now_ms = now_utc().timestamp_millis();
        let is_offline = *self.is_offline.peek();
        let should_run = {
            let mut sched = self.sync_status.write();
            sched.enabled = true;
            if !sched.should_sync_on_trigger(now_ms, is_offline, force, cfg) {
                false
            } else {
                sched.begin_sync();
                true
            }
        };
        if !should_run {
            return;
        }

        let store = self.store.read().clone();
        let api = self.api_client();
        let mut sync_state = load_sync_state();
        let mut state = *self;
        spawn_forever(async move {
            match run_sync_cycle(&store, &api, &creds, &mut sync_state).await {
                Ok(res) => {
                    state
                        .sync_status
                        .write()
                        .record_success(now_utc().timestamp_millis(), sync_state.outbox.len());
                    if res.merge.applied > 0 || res.merge.tombstoned > 0 {
                        state.reload_from_store().await;
                        if let Ok(ids) = collect_synced_title_ids(&store).await {
                            let missing: Vec<_> = {
                                let titles = state.titles.read();
                                ids.into_iter()
                                    .filter(|id| !titles.contains_key(id))
                                    .collect()
                            };
                            for id in missing.into_iter().take(10) {
                                let _ = state.refresh_title_from_api(id).await;
                            }
                        }
                    }
                }
                Err(err) => {
                    let backoff_ms = state.sync_status.write().record_failure(
                        now_utc().timestamp_millis(),
                        err,
                        sync_state.outbox.len(),
                        cfg,
                    );
                    let retry_seq = state.sync_debounce_seq.peek().wrapping_add(1);
                    state.sync_debounce_seq.set(retry_seq);
                    if !*state.is_offline.peek() {
                        sleep_ms_browser(backoff_ms as i32).await;
                        if *state.sync_debounce_seq.peek() == retry_seq && !*state.is_offline.peek()
                        {
                            state.trigger_background_sync(false);
                        }
                    }
                }
            }
        });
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
            spawn_forever(async move {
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
        if let Some(existing) = self.titles.peek().get(&id) {
            if title.tint.is_none() {
                title.tint = existing.tint.clone();
            }
            if title.details.is_empty() && !existing.details.is_empty() {
                title.details = existing.details.clone();
            }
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
        spawn_forever(async move {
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
            state_clone.notify_local_data_changed();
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
        spawn_forever(async move {
            if let Err(err) = persist_status_change(&store, title_id, new_state, now).await {
                state
                    .last_error
                    .set(Some(format!("Couldn’t update status ({err}).")));
            } else {
                state.notify_local_data_changed();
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
        spawn_forever(async move {
            if let Err(err) = store.delete_tracked_title(title_id).await {
                state
                    .last_error
                    .set(Some(format!("Couldn’t remove title ({err}).")));
            } else {
                state.notify_local_data_changed();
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

    async fn finish_watch_mutation(
        &mut self,
        title_id: TitleId,
        changes: WatchChangeSet,
        label: String,
        today: NaiveDate,
        now: DateTime<Utc>,
    ) -> bool {
        if changes.is_empty() {
            return false;
        }
        let added_any = !changes.added.is_empty();
        self.apply_watch_change_to_signal(&changes);

        let store = self.store.read().clone();
        let previous_tracked =
            match sync_auto_tracking_state_in_store(&store, title_id, today, now).await {
                Ok(Some((prev, updated))) => {
                    self.tracked.write().insert(title_id, updated);
                    Some((title_id, prev))
                }
                _ => None,
            };

        self.show_undo(
            label,
            UndoAction::Watch {
                changes,
                previous_tracked,
            },
        );
        self.notify_local_data_changed();
        added_any
    }

    /// Toggles `key` and awaits IndexedDB persistence and tracking-state synchronization.
    ///
    /// Returns `true` when one or more episodes were newly marked watched.
    pub async fn toggle_episode_and_wait(&mut self, key: EpisodeKey) -> bool {
        let already_watched = self.watched.peek().iter().any(|w| w.episode_key() == key);
        let store = self.store.read().clone();
        let today = local_today();
        let now = now_utc();

        match toggle_episode_with_up_to(&store, key, already_watched, now).await {
            Ok(changes) => {
                let added_count = changes.added.len();
                let label = if already_watched {
                    "Unmarked watched.".to_string()
                } else if added_count == 1 {
                    "Marked watched.".to_string()
                } else {
                    format!("Marked {added_count} episodes watched.")
                };
                self.finish_watch_mutation(key.title_id, changes, label, today, now)
                    .await
            }
            Err(err) => {
                self.last_error
                    .set(Some(format!("Couldn’t save watch change ({err}).")));
                false
            }
        }
    }

    /// Marks all non-special episodes up to and including `key` watched (or unmarks `key` if already watched)
    /// immediately, auto-updating `Planned -> Watching -> Done` and offering 5-second Undo.
    #[allow(dead_code)]
    pub fn toggle_episode(&mut self, key: EpisodeKey) {
        let mut state = *self;
        spawn_forever(async move {
            let _ = state.toggle_episode_and_wait(key).await;
        });
    }

    /// Appends a rewatch record for `key` with 5-second Undo.
    pub fn log_rewatch_episode(&mut self, key: EpisodeKey) {
        let store = self.store.read().clone();
        let mut state = *self;
        let now = now_utc();

        spawn_forever(async move {
            match rewatch_episode(&store, key, now).await {
                Ok(changes) if !changes.is_empty() => {
                    state.apply_watch_change_to_signal(&changes);
                    state.show_undo(
                        "Logged rewatch.",
                        UndoAction::Watch {
                            changes,
                            previous_tracked: None,
                        },
                    );
                    state.notify_local_data_changed();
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

    /// Saves or clears the user's overall 1..=5 star rating for a series or movie (`TrackedTitle.rating`).
    pub fn set_title_rating(&mut self, title_id: TitleId, rating: Option<u8>) {
        let clamped = rating.map(|r| r.clamp(1, 5));
        let now = now_utc();
        let mut record = self
            .tracked
            .peek()
            .get(&title_id)
            .cloned()
            .unwrap_or(TrackedTitle {
                title_id,
                state: TrackingState::Completed,
                added_at: now,
                rating: None,
                note: None,
            });
        record.rating = clamped;
        self.tracked.write().insert(title_id, record.clone());

        let store = self.store.read().clone();
        let mut state = *self;
        spawn_forever(async move {
            if let Err(err) = store.put_tracked_title(record).await {
                state
                    .last_error
                    .set(Some(format!("Couldn’t save series rating ({err}).")));
            } else {
                state.notify_local_data_changed();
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
        spawn_forever(async move {
            let res = if remove_record {
                store.delete_episode_feedback(key).await.map(|_| ())
            } else {
                store.put_episode_feedback(feedback).await
            };
            if let Err(err) = res {
                state
                    .last_error
                    .set(Some(format!("Couldn’t save episode notes ({err}).")));
            } else {
                state.notify_local_data_changed();
            }
        });
    }

    /// Marks or unmarks a movie immediately, updating tracking state and offering 5-second Undo.
    pub fn toggle_movie(&mut self, title_id: TitleId) {
        let already_watched = self.watched.peek().iter().any(|w| w.title_id == title_id);
        let store = self.store.read().clone();
        let mut state = *self;
        let today = local_today();
        let now = now_utc();

        spawn_forever(async move {
            let res = if already_watched {
                unmark_movie(&store, title_id).await
            } else {
                mark_movie(&store, title_id, now).await
            };
            match res {
                Ok(changes) => {
                    let label = if already_watched {
                        "Unmarked watched."
                    } else {
                        "Marked watched."
                    };
                    let _ = state
                        .finish_watch_mutation(title_id, changes, label.to_string(), today, now)
                        .await;
                }
                Err(err) => {
                    state
                        .last_error
                        .set(Some(format!("Couldn’t save movie watch change ({err}).")));
                }
            }
        });
    }

    /// Marks every aired episode in `season` watched and awaits local persistence before returning.
    pub async fn mark_season_watched_and_wait(&mut self, title_id: TitleId, season: u32) -> bool {
        let store = self.store.read().clone();
        let today = local_today();
        let now = now_utc();

        match mark_season(&store, title_id, season, Some(today), now).await {
            Ok(changes) => {
                let count = changes.added.len();
                self.finish_watch_mutation(
                    title_id,
                    changes,
                    format!("Marked {count} episodes watched."),
                    today,
                    now,
                )
                .await
            }
            Err(err) => {
                self.last_error
                    .set(Some(format!("Couldn’t mark season watched ({err}).")));
                false
            }
        }
    }

    /// Marks every aired episode in `season` watched with 5-second Undo.
    #[allow(dead_code)]
    pub fn mark_season_watched(&mut self, title_id: TitleId, season: u32) {
        let mut state = *self;
        spawn_forever(async move {
            let _ = state.mark_season_watched_and_wait(title_id, season).await;
        });
    }

    /// Marks the entire show (all known aired episodes) watched and awaits local persistence.
    pub async fn mark_whole_show_and_wait(&mut self, title_id: TitleId) -> bool {
        let store = self.store.read().clone();
        let today = local_today();
        let now = now_utc();

        match mark_show(&store, title_id, Some(today), now).await {
            Ok(changes) => {
                let count = changes.added.len();
                self.finish_watch_mutation(
                    title_id,
                    changes,
                    format!("Marked {count} episodes watched."),
                    today,
                    now,
                )
                .await
            }
            Err(err) => {
                self.last_error
                    .set(Some(format!("Couldn’t mark show watched ({err}).")));
                false
            }
        }
    }

    /// Marks the entire show (all known aired episodes) watched with 5-second Undo.
    #[allow(dead_code)]
    pub fn mark_whole_show(&mut self, title_id: TitleId) {
        let mut state = *self;
        spawn_forever(async move {
            let _ = state.mark_whole_show_and_wait(title_id).await;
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

        spawn_forever(async move {
            match banner.action {
                UndoAction::Watch {
                    changes,
                    previous_tracked,
                } => {
                    if undo_watch_change(&store, &changes).await.is_ok() {
                        let reverse = WatchChangeSet {
                            added: changes.removed,
                            removed: changes.added,
                        };
                        state.apply_watch_change_to_signal(&reverse);
                        if let Some((tid, prev)) = previous_tracked
                            && revert_tracked_record(&store, tid, prev.clone())
                                .await
                                .is_ok()
                        {
                            match prev {
                                Some(rec) => {
                                    state.tracked.write().insert(tid, rec);
                                }
                                None => {
                                    state.tracked.write().remove(&tid);
                                }
                            }
                        }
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
            state.notify_local_data_changed();
        });
    }

    fn persist_settings(&mut self, next: Settings) {
        self.settings.set(next.clone());
        let store = self.store.read().clone();
        let mut state = *self;
        spawn_forever(async move {
            if let Err(err) = store.put_settings(next).await {
                state
                    .last_error
                    .set(Some(format!("Couldn’t save settings ({err}).")));
            } else {
                state.notify_local_data_changed();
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

    /// Records the timestamp of the latest successful local backup export.
    pub fn record_export_now(&mut self) {
        let mut next = self.settings.peek().clone();
        next.last_exported_at = Some(now_utc());
        next.export_reminder_dismissed_at = None;
        self.persist_settings(next);
    }

    /// Snoozes the monthly backup reminder for 30 days.
    pub fn dismiss_export_reminder(&mut self) {
        let mut next = self.settings.peek().clone();
        next.export_reminder_dismissed_at = Some(now_utc());
        self.persist_settings(next);
    }

    /// Dismisses the low-storage banner for the current session.
    pub fn dismiss_low_storage_warning(&mut self) {
        self.low_storage_dismissed.set(true);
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
        self.season_feedback.set(BTreeMap::new());
        self.custom_lists.set(Vec::new());
        self.settings.set(Settings::default());
        Ok(())
    }

    /// Saves private rating (1..=5) and private note for a tracked title.
    pub fn save_title_feedback(
        &mut self,
        title_id: TitleId,
        rating: Option<u8>,
        note: Option<String>,
    ) {
        let clamped_rating = rating.map(|r| r.clamp(1, 5));
        let cleaned_note = note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        let now = now_utc();
        let mut record = self
            .tracked
            .peek()
            .get(&title_id)
            .cloned()
            .unwrap_or(TrackedTitle {
                title_id,
                state: TrackingState::Planned,
                added_at: now,
                rating: None,
                note: None,
            });
        record.rating = clamped_rating;
        record.note = cleaned_note;
        self.tracked.write().insert(title_id, record.clone());

        let store = self.store.read().clone();
        let mut state = *self;
        spawn_forever(async move {
            if let Err(err) = store.put_tracked_title(record).await {
                state
                    .last_error
                    .set(Some(format!("Couldn’t save title rating ({err}).")));
            } else {
                state.notify_local_data_changed();
            }
        });
    }

    /// Saves or clears personal rating (1..=5), private note, and prompt dismissal for a TV season.
    pub fn save_season_feedback(
        &mut self,
        title_id: TitleId,
        season: u32,
        rating: Option<u8>,
        note: Option<String>,
        prompt_dismissed: bool,
    ) {
        let key = SeasonKey { title_id, season };
        let clamped_rating = rating.map(|r| r.clamp(1, 5));
        let cleaned_note = note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        let feedback = SeasonFeedback {
            title_id,
            season,
            rating: clamped_rating,
            note: cleaned_note,
            prompt_dismissed,
            updated_at: now_utc(),
        };

        let remove_record = feedback.is_empty();
        if remove_record {
            self.season_feedback.write().remove(&key);
        } else {
            self.season_feedback.write().insert(key, feedback.clone());
        }

        let store = self.store.read().clone();
        let mut state = *self;
        spawn_forever(async move {
            let res = if remove_record {
                store.delete_season_feedback(key).await.map(|_| ())
            } else {
                store.put_season_feedback(feedback).await
            };
            if let Err(err) = res {
                state
                    .last_error
                    .set(Some(format!("Couldn’t save season rating ({err}).")));
            } else {
                state.notify_local_data_changed();
            }
        });
    }

    /// Creates a new custom list locally.
    pub fn create_list(&mut self, name: &str, description: Option<&str>) -> Option<CustomList> {
        let existing_ids: Vec<String> = self
            .custom_lists
            .peek()
            .iter()
            .map(|l| l.id.clone())
            .collect();
        let list = create_custom_list(name, description, &existing_ids, now_utc())?;
        self.custom_lists.write().push(list.clone());
        let store = self.store.read().clone();
        let mut state = *self;
        let to_save = list.clone();
        spawn_forever(async move {
            if let Err(err) = store.put_custom_list(to_save).await {
                state
                    .last_error
                    .set(Some(format!("Couldn’t save custom list ({err}).")));
            } else {
                state.notify_local_data_changed();
            }
        });
        Some(list)
    }

    /// Renames an existing custom list.
    pub fn rename_list(&mut self, list_id: &str, new_name: &str) {
        let now = now_utc();
        let updated = {
            let mut lists = self.custom_lists.write();
            if let Some(list) = lists.iter_mut().find(|l| l.id == list_id)
                && rename_custom_list(list, new_name, now)
            {
                Some(list.clone())
            } else {
                None
            }
        };
        if let Some(list) = updated {
            let store = self.store.read().clone();
            let mut state = *self;
            spawn_forever(async move {
                if let Err(err) = store.put_custom_list(list).await {
                    state
                        .last_error
                        .set(Some(format!("Couldn’t rename list ({err}).")));
                } else {
                    state.notify_local_data_changed();
                }
            });
        }
    }

    /// Deletes a custom list by ID.
    pub fn delete_list(&mut self, list_id: &str) {
        self.custom_lists.write().retain(|l| l.id != list_id);
        let id_owned = list_id.to_string();
        let store = self.store.read().clone();
        let mut state = *self;
        spawn_forever(async move {
            if let Err(err) = store.delete_custom_list(&id_owned).await {
                state
                    .last_error
                    .set(Some(format!("Couldn’t delete list ({err}).")));
            } else {
                state.notify_local_data_changed();
            }
        });
    }

    /// Adds a title to a custom list.
    pub fn add_to_list(&mut self, list_id: &str, title_id: TitleId) {
        let now = now_utc();
        let updated = {
            let mut lists = self.custom_lists.write();
            if let Some(list) = lists.iter_mut().find(|l| l.id == list_id)
                && add_title_to_list(list, title_id, now)
            {
                Some(list.clone())
            } else {
                None
            }
        };
        if let Some(list) = updated {
            let store = self.store.read().clone();
            let mut state = *self;
            spawn_forever(async move {
                if let Err(err) = store.put_custom_list(list).await {
                    state
                        .last_error
                        .set(Some(format!("Couldn’t update list ({err}).")));
                } else {
                    state.notify_local_data_changed();
                }
            });
        }
    }

    /// Removes a title from a custom list.
    pub fn remove_from_list(&mut self, list_id: &str, title_id: TitleId) {
        let now = now_utc();
        let updated = {
            let mut lists = self.custom_lists.write();
            if let Some(list) = lists.iter_mut().find(|l| l.id == list_id)
                && remove_title_from_list(list, title_id, now)
            {
                Some(list.clone())
            } else {
                None
            }
        };
        if let Some(list) = updated {
            let store = self.store.read().clone();
            let mut state = *self;
            spawn_forever(async move {
                if let Err(err) = store.put_custom_list(list).await {
                    state
                        .last_error
                        .set(Some(format!("Couldn’t update list ({err}).")));
                } else {
                    state.notify_local_data_changed();
                }
            });
        }
    }

    /// Moves an item inside a custom list from `from_idx` to `to_idx`.
    pub fn move_list_item_at(&mut self, list_id: &str, from_idx: usize, to_idx: usize) {
        let now = now_utc();
        let updated = {
            let mut lists = self.custom_lists.write();
            if let Some(list) = lists.iter_mut().find(|l| l.id == list_id)
                && move_list_item(list, from_idx, to_idx, now)
            {
                Some(list.clone())
            } else {
                None
            }
        };
        if let Some(list) = updated {
            let store = self.store.read().clone();
            let mut state = *self;
            spawn_forever(async move {
                if let Err(err) = store.put_custom_list(list).await {
                    state
                        .last_error
                        .set(Some(format!("Couldn’t reorder list ({err}).")));
                } else {
                    state.notify_local_data_changed();
                }
            });
        }
    }

    /// Imports a shared `cue-list` v1 payload into the local library & custom lists.
    pub async fn import_shared_list(
        &mut self,
        share: cue_core::CustomListShare,
    ) -> Result<String, String> {
        let store = self.store.read().clone();
        for title in share.titles {
            let tid = title.id();
            if !self.titles.peek().contains_key(&tid) {
                store
                    .put_title(title.clone())
                    .await
                    .map_err(|e| format!("Couldn’t save shared title ({e})."))?;
                self.titles.write().insert(tid, title);
            }
        }

        let mut list = share.list;
        let existing_ids: Vec<String> = self
            .custom_lists
            .peek()
            .iter()
            .map(|l| l.id.clone())
            .collect();
        if existing_ids.contains(&list.id) {
            list.id = format!("{}-imported-{}", list.id, now_utc().timestamp().max(0));
        }

        store
            .put_custom_list(list.clone())
            .await
            .map_err(|e| format!("Couldn’t import list ({e})."))?;
        let name = list.name.clone();
        self.custom_lists.write().push(list);
        self.notify_local_data_changed();
        Ok(name)
    }

    /// Refreshes Discover weekly trending items when empty or older than 6 hours (unless forced).
    pub async fn refresh_trending_if_needed(&mut self, force: bool) -> Result<(), ApiClientError> {
        let now_ms = now_utc().timestamp_millis();
        if !force
            && !self.trending_items.peek().is_empty()
            && self
                .trending_fetched_at_ms
                .peek()
                .is_some_and(|ts| is_trending_fresh(ts, now_ms))
        {
            return Ok(());
        }

        if *self.is_offline.peek() {
            return Err(ApiClientError::Offline);
        }

        let api = self.api_client();
        match api.get_trending().await {
            Ok(resp) => {
                let items: Vec<TmdbMediaSummary> = resp
                    .results
                    .into_iter()
                    .filter(|item| matches!(item.media_type.as_deref(), Some("tv" | "movie")))
                    .collect();
                save_cached_trending(&CachedTrending {
                    fetched_at_ms: now_ms,
                    items: items.clone(),
                });
                self.trending_items.set(items);
                self.trending_fetched_at_ms.set(Some(now_ms));
                Ok(())
            }
            Err(err) => {
                if matches!(err, ApiClientError::Offline) {
                    self.is_offline.set(true);
                }
                Err(err)
            }
        }
    }

    /// Throttled startup refresh for stale `Watching` TV shows (`4.9`).
    pub async fn run_background_watching_refresh(&mut self) {
        if *self.is_offline.peek() {
            return;
        }
        let cfg = RefreshConfig::default();
        let now = now_utc();
        let mut log = load_refresh_log();
        let queue = {
            let tracked = self.tracked.peek();
            let titles = self.titles.peek();
            plan_watching_refresh(&tracked, &titles, &log, now, cfg)
        };
        if queue.is_empty() {
            return;
        }

        for (idx, tid) in queue.into_iter().enumerate() {
            if *self.is_offline.peek() {
                break;
            }
            if idx > 0 {
                #[cfg(target_arch = "wasm32")]
                sleep_ms_browser(cfg.min_spacing_ms).await;
            }
            match self.refresh_title_from_api(tid).await {
                Ok(()) => {
                    log.insert(tid, now_utc());
                    save_refresh_log(&log);
                }
                Err(
                    ApiClientError::Offline
                    | ApiClientError::RateLimited { .. }
                    | ApiClientError::CacheOnly,
                ) => break,
                Err(_) => {}
            }
        }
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
                    if title.details.watch_providers.is_empty()
                        && let Ok(wp_resp) =
                            api.get_watch_providers(TitleKind::Tv, id.tmdb_id).await
                    {
                        title.details.watch_providers = map_watch_providers_response(&wp_resp);
                    }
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

                    if let Some(ref next_ep) = details.next_episode_to_air
                        && let Ok(mapped_next) =
                            map_episode(next_ep, id.tmdb_id, next_ep.season_number)
                        && !all_episodes.iter().any(|ep| {
                            (ep.season, ep.number) == (mapped_next.season, mapped_next.number)
                        })
                    {
                        all_episodes.push(mapped_next);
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
                    if title.details.watch_providers.is_empty()
                        && let Ok(wp_resp) =
                            api.get_watch_providers(TitleKind::Movie, id.tmdb_id).await
                    {
                        title.details.watch_providers = map_watch_providers_response(&wp_resp);
                    }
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

fn install_connectivity_listeners(mut state: AppState) {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        use wasm_bindgen::closure::Closure;

        let Some(window) = web_sys::window() else {
            return;
        };
        state.is_offline.set(!window.navigator().on_line());

        let mut offline_sig = state.is_offline;
        let on_offline = Closure::wrap(Box::new(move || {
            offline_sig.set(true);
        }) as Box<dyn FnMut()>);

        let mut online_state = state;
        let on_online = Closure::wrap(Box::new(move || {
            online_state.is_offline.set(false);
            online_state.trigger_background_sync(false);
        }) as Box<dyn FnMut()>);

        let mut focus_state = state;
        let on_focus = Closure::wrap(Box::new(move || {
            if !*focus_state.is_offline.peek() {
                focus_state.trigger_background_sync(false);
            }
        }) as Box<dyn FnMut()>);

        let _ =
            window.add_event_listener_with_callback("offline", on_offline.as_ref().unchecked_ref());
        let _ =
            window.add_event_listener_with_callback("online", on_online.as_ref().unchecked_ref());
        let _ = window.add_event_listener_with_callback("focus", on_focus.as_ref().unchecked_ref());
        on_offline.forget();
        on_online.forget();
        on_focus.forget();
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = &mut state;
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
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub async fn sleep_ms_browser(ms: i32) {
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

#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
pub async fn sleep_ms_browser(_ms: i32) {}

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

    #[test]
    fn auto_status_transitions_planned_to_watching_and_done_on_final_episode() {
        use cue_core::TitleStatus;

        block_on(async {
            let store = KeyedStore::new(SimKvDb::new());
            let ended_id = TitleId::tv(100);
            let ongoing_id = TitleId::tv(200);
            let movie_id = TitleId::movie(300);
            let today = NaiveDate::from_ymd_opt(2026, 12, 15).expect("valid date");
            let now = DateTime::from_timestamp(1_765_800_000, 0).expect("valid ts");

            store
                .put_title(Title {
                    tmdb_id: 100,
                    kind: TitleKind::Tv,
                    name: "Mini Show".to_string(),
                    poster_path: None,
                    status: TitleStatus::Ended,
                    first_air_date: NaiveDate::from_ymd_opt(2024, 1, 1),
                    tint: None,
                    details: Default::default(),
                })
                .await
                .unwrap();
            let mk_ep = |title_id: TitleId, season: u32, number: u32, air_date| Episode {
                title_id,
                season,
                number,
                name: format!("E{number}"),
                air_date,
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
                    mk_ep(ended_id, 1, 1, NaiveDate::from_ymd_opt(2024, 1, 1)),
                    mk_ep(ended_id, 1, 2, NaiveDate::from_ymd_opt(2024, 1, 8)),
                ])
                .await
                .unwrap();
            store
                .put_tracked_title(TrackedTitle {
                    title_id: ended_id,
                    state: TrackingState::Planned,
                    added_at: now,
                    rating: None,
                    note: None,
                })
                .await
                .unwrap();

            // Watching E01 moves Planned -> Watching.
            let e1 = EpisodeKey {
                title_id: ended_id,
                season: 1,
                number: 1,
            };
            toggle_episode_with_up_to(&store, e1, false, now)
                .await
                .unwrap();
            let tr1 = sync_auto_tracking_state_in_store(&store, ended_id, today, now)
                .await
                .unwrap()
                .expect("Planned -> Watching");
            assert_eq!(tr1.0.map(|t| t.state), Some(TrackingState::Planned));
            assert_eq!(tr1.1.state, TrackingState::Watching);

            // Watching final episode E02 moves Watching -> Completed (Done).
            let e2 = EpisodeKey {
                title_id: ended_id,
                season: 1,
                number: 2,
            };
            toggle_episode_with_up_to(&store, e2, false, now)
                .await
                .unwrap();
            let tr2 = sync_auto_tracking_state_in_store(&store, ended_id, today, now)
                .await
                .unwrap()
                .expect("Watching -> Completed");
            assert_eq!(tr2.1.state, TrackingState::Completed);

            // Unmarking E02 moves Completed -> Watching.
            toggle_episode_with_up_to(&store, e2, true, now)
                .await
                .unwrap();
            let tr3 = sync_auto_tracking_state_in_store(&store, ended_id, today, now)
                .await
                .unwrap()
                .expect("Completed -> Watching");
            assert_eq!(tr3.1.state, TrackingState::Watching);

            // Returning series stays Watching even after all currently released episodes are watched.
            store
                .put_title(Title {
                    tmdb_id: 200,
                    kind: TitleKind::Tv,
                    name: "Ongoing Show".to_string(),
                    poster_path: None,
                    status: TitleStatus::ReturningSeries,
                    first_air_date: NaiveDate::from_ymd_opt(2025, 1, 1),
                    tint: None,
                    details: Default::default(),
                })
                .await
                .unwrap();
            store
                .put_episodes(vec![
                    mk_ep(ongoing_id, 1, 1, NaiveDate::from_ymd_opt(2025, 1, 1)),
                    mk_ep(ongoing_id, 2, 1, NaiveDate::from_ymd_opt(2027, 2, 1)),
                ])
                .await
                .unwrap();
            store
                .put_tracked_title(TrackedTitle {
                    title_id: ongoing_id,
                    state: TrackingState::Planned,
                    added_at: now,
                    rating: None,
                    note: None,
                })
                .await
                .unwrap();
            toggle_episode_with_up_to(
                &store,
                EpisodeKey {
                    title_id: ongoing_id,
                    season: 1,
                    number: 1,
                },
                false,
                now,
            )
            .await
            .unwrap();
            let ongoing_tr = sync_auto_tracking_state_in_store(&store, ongoing_id, today, now)
                .await
                .unwrap()
                .expect("Planned -> Watching");
            assert_eq!(ongoing_tr.1.state, TrackingState::Watching);

            // Movie transitions to Completed when watched.
            store
                .put_title(Title {
                    tmdb_id: 300,
                    kind: TitleKind::Movie,
                    name: "Film".to_string(),
                    poster_path: None,
                    status: TitleStatus::Released,
                    first_air_date: NaiveDate::from_ymd_opt(2024, 5, 1),
                    tint: None,
                    details: Default::default(),
                })
                .await
                .unwrap();
            mark_movie(&store, movie_id, now).await.unwrap();
            let mov_tr = sync_auto_tracking_state_in_store(&store, movie_id, today, now)
                .await
                .unwrap()
                .expect("Movie -> Completed");
            assert_eq!(mov_tr.1.state, TrackingState::Completed);
        });
    }

    #[test]
    fn final_episode_mark_persists_watch_record_and_done_status_before_returning() {
        use chrono::NaiveDate;
        use cue_core::TitleStatus;

        block_on(async {
            let store = KeyedStore::new(SimKvDb::new());
            let show_id = TitleId::tv(999);
            let today = NaiveDate::from_ymd_opt(2026, 12, 16).expect("valid date");
            let now = DateTime::from_timestamp(1_765_850_000, 0).expect("valid ts");

            store
                .put_title(Title {
                    tmdb_id: 999,
                    kind: TitleKind::Tv,
                    name: "Limited Series".to_string(),
                    poster_path: None,
                    status: TitleStatus::Ended,
                    first_air_date: NaiveDate::from_ymd_opt(2024, 1, 1),
                    tint: None,
                    details: Default::default(),
                })
                .await
                .unwrap();

            let final_ep = Episode {
                title_id: show_id,
                season: 1,
                number: 1,
                name: "Finale".to_string(),
                air_date: NaiveDate::from_ymd_opt(2024, 1, 1),
                runtime: Some(50),
                overview: None,
                still_path: None,
                episode_type: Some("finale".to_string()),
                tmdb_rating_tenths: None,
                tmdb_vote_count: None,
                crew: Vec::new(),
                guest_stars: Vec::new(),
            };
            store.put_episodes(vec![final_ep]).await.unwrap();
            store
                .put_tracked_title(TrackedTitle {
                    title_id: show_id,
                    state: TrackingState::Watching,
                    added_at: now,
                    rating: None,
                    note: None,
                })
                .await
                .unwrap();

            let key = EpisodeKey {
                title_id: show_id,
                season: 1,
                number: 1,
            };
            let changes = toggle_episode_with_up_to(&store, key, false, now)
                .await
                .expect("persist final episode");
            assert_eq!(changes.added.len(), 1);
            let synced = sync_auto_tracking_state_in_store(&store, show_id, today, now)
                .await
                .expect("sync status")
                .expect("Watching -> Completed");
            assert_eq!(synced.1.state, TrackingState::Completed);

            let stored_watched = store.list_watched_episodes(Some(show_id)).await.unwrap();
            assert_eq!(stored_watched.len(), 1);
            assert_eq!(stored_watched[0].episode_key(), key);
            assert_eq!(
                store
                    .get_tracked_title(show_id)
                    .await
                    .unwrap()
                    .map(|t| t.state),
                Some(TrackingState::Completed)
            );
        });
    }
}
