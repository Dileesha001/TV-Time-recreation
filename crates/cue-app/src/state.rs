//! Reactive application state, local-first actions, background hydration, and 5-second Undo.

use std::collections::BTreeMap;

use dioxus::prelude::*;

use cue_core::{
    Episode, EpisodeKey, Settings, Store, ThemePreference, Title, TitleId, TitleKind, TrackedTitle,
    TrackingState, WatchChangeSet, WatchedEpisode, mark_episode, mark_movie, mark_season,
    mark_show, mark_up_to, undo_watch_change, unmark_episode, unmark_movie,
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
}

/// Active Undo banner displayed at the bottom of the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoBanner {
    pub label: String,
    pub action: UndoAction,
}

/// Shared reactive state provided at the root of the Dioxus tree.
#[derive(Clone, Copy)]
pub struct AppState {
    pub store: Signal<AppStore>,
    pub initialized: Signal<bool>,
    pub storage_notice: Signal<Option<String>>,
    pub titles: Signal<BTreeMap<TitleId, Title>>,
    pub tracked: Signal<BTreeMap<TitleId, TrackedTitle>>,
    pub episodes: Signal<BTreeMap<TitleId, Vec<Episode>>>,
    pub watched: Signal<Vec<WatchedEpisode>>,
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
        let titles = use_signal(BTreeMap::new);
        let tracked = use_signal(BTreeMap::new);
        let episodes = use_signal(BTreeMap::new);
        let watched = use_signal(Vec::new);
        let settings = use_signal(Settings::default);
        let undo = use_signal(|| None);
        let undo_seq = use_signal(|| 0_u64);
        let api = use_signal(ApiClient::default);

        let state = Self {
            store,
            initialized,
            storage_notice,
            titles,
            tracked,
            episodes,
            watched,
            settings,
            undo,
            undo_seq,
            api,
        };

        use_effect(move || {
            if *state.initialized.peek() {
                return;
            }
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
        if let Ok(title_list) = store.list_titles().await {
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
        if let Ok(loaded_settings) = store.get_settings().await {
            self.settings.set(loaded_settings);
        }
    }

    pub fn api_client(&self) -> ApiClient {
        self.api.read().clone()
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

        let tracked_record = TrackedTitle {
            title_id: id,
            state: new_state,
            added_at: self
                .tracked
                .peek()
                .get(&id)
                .map(|t| t.added_at)
                .unwrap_or_else(now_utc),
            rating: self.tracked.peek().get(&id).and_then(|t| t.rating),
            note: self.tracked.peek().get(&id).and_then(|t| t.note.clone()),
        };

        self.titles.write().insert(id, title.clone());
        self.tracked.write().insert(id, tracked_record.clone());

        let store = self.store.read().clone();
        let mut state_clone = *self;
        spawn(async move {
            let _ = store.put_title(title.clone()).await;
            let _ = store.put_tracked_title(tracked_record).await;
            let _ = state_clone.refresh_title_from_api(id).await;
        });
    }

    /// Updates tracking status for an already-known title.
    pub fn set_tracking_state(&mut self, title_id: TitleId, new_state: TrackingState) {
        let mut tracked_record = match self.tracked.peek().get(&title_id) {
            Some(existing) => existing.clone(),
            None => TrackedTitle {
                title_id,
                state: new_state,
                added_at: now_utc(),
                rating: None,
                note: None,
            },
        };
        tracked_record.state = new_state;
        self.tracked
            .write()
            .insert(title_id, tracked_record.clone());

        let store = self.store.read().clone();
        spawn(async move {
            let _ = store.put_tracked_title(tracked_record).await;
        });
    }

    /// Removes a title from the user's library immediately with 5-second Undo.
    pub fn remove_from_library(&mut self, title_id: TitleId) {
        let Some(prev_tracked) = self.tracked.write().remove(&title_id) else {
            return;
        };
        let store = self.store.read().clone();
        spawn(async move {
            let _ = store.delete_tracked_title(title_id).await;
        });
        self.show_undo(
            "Removed from library.",
            UndoAction::RestoreTracked {
                tracked: prev_tracked,
                watched: Vec::new(),
            },
        );
    }

    /// Marks or unmarks a single episode immediately, writing locally first and offering Undo.
    pub fn toggle_episode(&mut self, key: EpisodeKey) {
        let already_watched = self.watched.peek().iter().any(|w| w.episode_key() == key);
        let store = self.store.read().clone();
        let mut state = *self;
        let now = now_utc();

        spawn(async move {
            let res = if already_watched {
                unmark_episode(&store, key).await
            } else {
                mark_episode(&store, key, now).await
            };
            if let Ok(changes) = res
                && !changes.is_empty()
            {
                state.apply_watch_change_to_signal(&changes);
                let label = if already_watched {
                    "Unmarked watched."
                } else {
                    "Marked watched."
                };
                state.show_undo(label, UndoAction::Watch(changes));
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
            if let Ok(changes) = res
                && !changes.is_empty()
            {
                state.apply_watch_change_to_signal(&changes);
                let label = if already_watched {
                    "Unmarked watched."
                } else {
                    "Marked watched."
                };
                state.show_undo(label, UndoAction::Watch(changes));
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

    /// Marks every non-special episode up to and including `target` watched with 5-second Undo.
    pub fn mark_up_to_episode(&mut self, target: EpisodeKey) {
        let store = self.store.read().clone();
        let mut state = *self;
        let now = now_utc();

        spawn(async move {
            if let Ok(changes) = mark_up_to(&store, target, now).await
                && !changes.is_empty()
            {
                let count = changes.added.len();
                state.apply_watch_change_to_signal(&changes);
                let label = if count == 1 {
                    "Marked watched.".to_string()
                } else {
                    format!("Marked {count} episodes watched.")
                };
                state.show_undo(label, UndoAction::Watch(changes));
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
                    let _ = store.put_tracked_title(tracked.clone()).await;
                    state.tracked.write().insert(tracked.title_id, tracked);
                    for w in watched {
                        let _ = store.put_watched_episode(w.clone()).await;
                        state.watched.write().push(w);
                    }
                }
            }
        });
    }

    /// Persists and applies a theme preference (`system`, `dark`, `light`).
    pub fn set_theme(&mut self, theme: ThemePreference) {
        let mut next = self.settings.peek().clone();
        next.theme = theme;
        self.settings.set(next.clone());
        let store = self.store.read().clone();
        spawn(async move {
            let _ = store.put_settings(next).await;
        });
    }

    /// Refreshes title details + seasons from `cue-api` and computes poster tint if missing.
    pub async fn refresh_title_from_api(&mut self, id: TitleId) -> Result<(), ApiClientError> {
        let api = self.api_client();
        let store = self.store.read().clone();
        let existing_tint = self.titles.peek().get(&id).and_then(|t| t.tint.clone());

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
