//! Unified local persistence adapter (`IndexedDbStore` in browsers, `MemoryStore` fallback).

pub mod codec;
#[cfg(target_arch = "wasm32")]
pub mod idb;

use std::rc::Rc;

use chrono::{DateTime, Utc};

use cue_core::{
    CustomList, Episode, EpisodeFeedback, EpisodeKey, MemoryStore, SeasonFeedback, SeasonKey,
    Settings, Store, StoreResult, Title, TitleId, TrackedTitle, WatchedEpisode,
};

#[cfg(target_arch = "wasm32")]
use idb::IndexedDbStore;

/// Cloneable application store backed by IndexedDB in the browser with an in-memory fallback.
#[derive(Clone)]
pub enum AppStore {
    #[cfg(target_arch = "wasm32")]
    IndexedDb(Rc<IndexedDbStore>),
    Memory(Rc<MemoryStore>),
}

impl AppStore {
    /// Creates a pure in-memory store (used for native tests and IndexedDB fallback).
    pub fn memory() -> Self {
        Self::Memory(Rc::new(MemoryStore::new()))
    }

    /// Opens IndexedDB in browser environments, falling back cleanly to memory if unavailable.
    pub async fn open_default() -> (Self, Option<String>) {
        #[cfg(target_arch = "wasm32")]
        {
            match idb::open_indexed_db_store().await {
                Ok(store) => (Self::IndexedDb(Rc::new(store)), None),
                Err(err) => (
                    Self::memory(),
                    Some(format!(
                        "Local browser storage is unavailable ({err}). Changes are kept only for this tab."
                    )),
                ),
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            (Self::memory(), None)
        }
    }
}

impl Store for AppStore {
    async fn get_title(&self, id: TitleId) -> StoreResult<Option<Title>> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.get_title(id).await,
            Self::Memory(s) => s.get_title(id).await,
        }
    }

    async fn put_title(&self, title: Title) -> StoreResult<()> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.put_title(title).await,
            Self::Memory(s) => s.put_title(title).await,
        }
    }

    async fn list_titles(&self) -> StoreResult<Vec<Title>> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.list_titles().await,
            Self::Memory(s) => s.list_titles().await,
        }
    }

    async fn delete_title(&self, id: TitleId) -> StoreResult<bool> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.delete_title(id).await,
            Self::Memory(s) => s.delete_title(id).await,
        }
    }

    async fn get_episode(&self, key: EpisodeKey) -> StoreResult<Option<Episode>> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.get_episode(key).await,
            Self::Memory(s) => s.get_episode(key).await,
        }
    }

    async fn put_episode(&self, episode: Episode) -> StoreResult<()> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.put_episode(episode).await,
            Self::Memory(s) => s.put_episode(episode).await,
        }
    }

    async fn put_episodes(&self, episodes: Vec<Episode>) -> StoreResult<()> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.put_episodes(episodes).await,
            Self::Memory(s) => s.put_episodes(episodes).await,
        }
    }

    async fn list_episodes(&self, title_id: TitleId) -> StoreResult<Vec<Episode>> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.list_episodes(title_id).await,
            Self::Memory(s) => s.list_episodes(title_id).await,
        }
    }

    async fn delete_episode(&self, key: EpisodeKey) -> StoreResult<bool> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.delete_episode(key).await,
            Self::Memory(s) => s.delete_episode(key).await,
        }
    }

    async fn delete_episodes_for_title(&self, title_id: TitleId) -> StoreResult<usize> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.delete_episodes_for_title(title_id).await,
            Self::Memory(s) => s.delete_episodes_for_title(title_id).await,
        }
    }

    async fn get_tracked_title(&self, id: TitleId) -> StoreResult<Option<TrackedTitle>> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.get_tracked_title(id).await,
            Self::Memory(s) => s.get_tracked_title(id).await,
        }
    }

    async fn put_tracked_title(&self, tracked: TrackedTitle) -> StoreResult<()> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.put_tracked_title(tracked).await,
            Self::Memory(s) => s.put_tracked_title(tracked).await,
        }
    }

    async fn list_tracked_titles(&self) -> StoreResult<Vec<TrackedTitle>> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.list_tracked_titles().await,
            Self::Memory(s) => s.list_tracked_titles().await,
        }
    }

    async fn delete_tracked_title(&self, id: TitleId) -> StoreResult<bool> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.delete_tracked_title(id).await,
            Self::Memory(s) => s.delete_tracked_title(id).await,
        }
    }

    async fn get_watched_episodes(&self, key: EpisodeKey) -> StoreResult<Vec<WatchedEpisode>> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.get_watched_episodes(key).await,
            Self::Memory(s) => s.get_watched_episodes(key).await,
        }
    }

    async fn put_watched_episode(&self, watched: WatchedEpisode) -> StoreResult<()> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.put_watched_episode(watched).await,
            Self::Memory(s) => s.put_watched_episode(watched).await,
        }
    }

    async fn list_watched_episodes(
        &self,
        title_id: Option<TitleId>,
    ) -> StoreResult<Vec<WatchedEpisode>> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.list_watched_episodes(title_id).await,
            Self::Memory(s) => s.list_watched_episodes(title_id).await,
        }
    }

    async fn delete_watched_episode(
        &self,
        key: EpisodeKey,
        watched_at: DateTime<Utc>,
    ) -> StoreResult<bool> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.delete_watched_episode(key, watched_at).await,
            Self::Memory(s) => s.delete_watched_episode(key, watched_at).await,
        }
    }

    async fn delete_watched_episodes_for_episode(
        &self,
        key: EpisodeKey,
    ) -> StoreResult<Vec<WatchedEpisode>> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.delete_watched_episodes_for_episode(key).await,
            Self::Memory(s) => s.delete_watched_episodes_for_episode(key).await,
        }
    }

    async fn get_episode_feedback(&self, key: EpisodeKey) -> StoreResult<Option<EpisodeFeedback>> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.get_episode_feedback(key).await,
            Self::Memory(s) => s.get_episode_feedback(key).await,
        }
    }

    async fn put_episode_feedback(&self, feedback: EpisodeFeedback) -> StoreResult<()> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.put_episode_feedback(feedback).await,
            Self::Memory(s) => s.put_episode_feedback(feedback).await,
        }
    }

    async fn list_episode_feedback(
        &self,
        title_id: Option<TitleId>,
    ) -> StoreResult<Vec<EpisodeFeedback>> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.list_episode_feedback(title_id).await,
            Self::Memory(s) => s.list_episode_feedback(title_id).await,
        }
    }

    async fn delete_episode_feedback(&self, key: EpisodeKey) -> StoreResult<bool> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.delete_episode_feedback(key).await,
            Self::Memory(s) => s.delete_episode_feedback(key).await,
        }
    }

    async fn get_season_feedback(&self, key: SeasonKey) -> StoreResult<Option<SeasonFeedback>> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.get_season_feedback(key).await,
            Self::Memory(s) => s.get_season_feedback(key).await,
        }
    }

    async fn put_season_feedback(&self, feedback: SeasonFeedback) -> StoreResult<()> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.put_season_feedback(feedback).await,
            Self::Memory(s) => s.put_season_feedback(feedback).await,
        }
    }

    async fn list_season_feedback(
        &self,
        title_id: Option<TitleId>,
    ) -> StoreResult<Vec<SeasonFeedback>> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.list_season_feedback(title_id).await,
            Self::Memory(s) => s.list_season_feedback(title_id).await,
        }
    }

    async fn delete_season_feedback(&self, key: SeasonKey) -> StoreResult<bool> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.delete_season_feedback(key).await,
            Self::Memory(s) => s.delete_season_feedback(key).await,
        }
    }

    async fn get_custom_list(&self, id: &str) -> StoreResult<Option<CustomList>> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.get_custom_list(id).await,
            Self::Memory(s) => s.get_custom_list(id).await,
        }
    }

    async fn put_custom_list(&self, list: CustomList) -> StoreResult<()> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.put_custom_list(list).await,
            Self::Memory(s) => s.put_custom_list(list).await,
        }
    }

    async fn list_custom_lists(&self) -> StoreResult<Vec<CustomList>> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.list_custom_lists().await,
            Self::Memory(s) => s.list_custom_lists().await,
        }
    }

    async fn delete_custom_list(&self, id: &str) -> StoreResult<bool> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.delete_custom_list(id).await,
            Self::Memory(s) => s.delete_custom_list(id).await,
        }
    }

    async fn get_settings(&self) -> StoreResult<Settings> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.get_settings().await,
            Self::Memory(s) => s.get_settings().await,
        }
    }

    async fn put_settings(&self, settings: Settings) -> StoreResult<()> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.put_settings(settings).await,
            Self::Memory(s) => s.put_settings(settings).await,
        }
    }

    async fn delete_settings(&self) -> StoreResult<()> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.delete_settings().await,
            Self::Memory(s) => s.delete_settings().await,
        }
    }

    async fn clear_all(&self) -> StoreResult<()> {
        match self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb(s) => s.clear_all().await,
            Self::Memory(s) => s.clear_all().await,
        }
    }
}
