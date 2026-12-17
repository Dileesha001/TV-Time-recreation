//! Unified local persistence adapter (`IndexedDbStore` in browsers, `SqliteStore` on mobile,
//! `MemoryStore` fallback).

pub mod codec;
#[cfg(target_arch = "wasm32")]
pub mod idb;

use std::rc::Rc;

use chrono::{DateTime, Utc};

use cue_core::{
    CustomList, Episode, EpisodeFeedback, EpisodeKey, MemoryStore, SeasonFeedback, SeasonKey,
    Settings, Store, StoreResult, Title, TitleId, TrackedTitle, WatchedEpisode,
};
#[cfg(all(feature = "mobile", not(target_arch = "wasm32")))]
use cue_sqlite::SqliteStore;

#[cfg(target_arch = "wasm32")]
use idb::IndexedDbStore;

/// Cloneable application store backed by IndexedDB in browsers or SQLite on mobile/native.
#[derive(Clone)]
pub enum AppStore {
    #[cfg(target_arch = "wasm32")]
    IndexedDb(Rc<IndexedDbStore>),
    #[cfg(all(feature = "mobile", not(target_arch = "wasm32")))]
    Sqlite(Rc<SqliteStore>),
    Memory(Rc<MemoryStore>),
}

impl AppStore {
    /// Creates a pure in-memory store (used for native tests and fallback).
    pub fn memory() -> Self {
        Self::Memory(Rc::new(MemoryStore::new()))
    }

    /// Opens the platform default persistent store, falling back cleanly to memory on error.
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

        #[cfg(all(feature = "mobile", not(target_arch = "wasm32")))]
        {
            let db_path = std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join("cue_local.sqlite3");
            match SqliteStore::open(&db_path) {
                Ok(store) => (Self::Sqlite(Rc::new(store)), None),
                Err(err) => (
                    Self::memory(),
                    Some(format!(
                        "Local SQLite storage is unavailable ({err}). Changes are kept only in memory."
                    )),
                ),
            }
        }

        #[cfg(not(any(target_arch = "wasm32", feature = "mobile")))]
        {
            (Self::memory(), None)
        }
    }
}

macro_rules! forward_store {
    ($self:ident, $inner:ident => $call:expr) => {
        match $self {
            #[cfg(target_arch = "wasm32")]
            Self::IndexedDb($inner) => $call.await,
            #[cfg(all(feature = "mobile", not(target_arch = "wasm32")))]
            Self::Sqlite($inner) => $call.await,
            Self::Memory($inner) => $call.await,
        }
    };
}

impl Store for AppStore {
    async fn get_title(&self, id: TitleId) -> StoreResult<Option<Title>> {
        forward_store!(self, s => s.get_title(id))
    }

    async fn put_title(&self, title: Title) -> StoreResult<()> {
        forward_store!(self, s => s.put_title(title))
    }

    async fn list_titles(&self) -> StoreResult<Vec<Title>> {
        forward_store!(self, s => s.list_titles())
    }

    async fn delete_title(&self, id: TitleId) -> StoreResult<bool> {
        forward_store!(self, s => s.delete_title(id))
    }

    async fn get_episode(&self, key: EpisodeKey) -> StoreResult<Option<Episode>> {
        forward_store!(self, s => s.get_episode(key))
    }

    async fn put_episode(&self, episode: Episode) -> StoreResult<()> {
        forward_store!(self, s => s.put_episode(episode))
    }

    async fn put_episodes(&self, episodes: Vec<Episode>) -> StoreResult<()> {
        forward_store!(self, s => s.put_episodes(episodes))
    }

    async fn list_episodes(&self, title_id: TitleId) -> StoreResult<Vec<Episode>> {
        forward_store!(self, s => s.list_episodes(title_id))
    }

    async fn delete_episode(&self, key: EpisodeKey) -> StoreResult<bool> {
        forward_store!(self, s => s.delete_episode(key))
    }

    async fn delete_episodes_for_title(&self, title_id: TitleId) -> StoreResult<usize> {
        forward_store!(self, s => s.delete_episodes_for_title(title_id))
    }

    async fn get_tracked_title(&self, id: TitleId) -> StoreResult<Option<TrackedTitle>> {
        forward_store!(self, s => s.get_tracked_title(id))
    }

    async fn put_tracked_title(&self, tracked: TrackedTitle) -> StoreResult<()> {
        forward_store!(self, s => s.put_tracked_title(tracked))
    }

    async fn list_tracked_titles(&self) -> StoreResult<Vec<TrackedTitle>> {
        forward_store!(self, s => s.list_tracked_titles())
    }

    async fn delete_tracked_title(&self, id: TitleId) -> StoreResult<bool> {
        forward_store!(self, s => s.delete_tracked_title(id))
    }

    async fn get_watched_episodes(&self, key: EpisodeKey) -> StoreResult<Vec<WatchedEpisode>> {
        forward_store!(self, s => s.get_watched_episodes(key))
    }

    async fn put_watched_episode(&self, watched: WatchedEpisode) -> StoreResult<()> {
        forward_store!(self, s => s.put_watched_episode(watched))
    }

    async fn list_watched_episodes(
        &self,
        title_id: Option<TitleId>,
    ) -> StoreResult<Vec<WatchedEpisode>> {
        forward_store!(self, s => s.list_watched_episodes(title_id))
    }

    async fn delete_watched_episode(
        &self,
        key: EpisodeKey,
        watched_at: DateTime<Utc>,
    ) -> StoreResult<bool> {
        forward_store!(self, s => s.delete_watched_episode(key, watched_at))
    }

    async fn delete_watched_episodes_for_episode(
        &self,
        key: EpisodeKey,
    ) -> StoreResult<Vec<WatchedEpisode>> {
        forward_store!(self, s => s.delete_watched_episodes_for_episode(key))
    }

    async fn get_episode_feedback(&self, key: EpisodeKey) -> StoreResult<Option<EpisodeFeedback>> {
        forward_store!(self, s => s.get_episode_feedback(key))
    }

    async fn put_episode_feedback(&self, feedback: EpisodeFeedback) -> StoreResult<()> {
        forward_store!(self, s => s.put_episode_feedback(feedback))
    }

    async fn list_episode_feedback(
        &self,
        title_id: Option<TitleId>,
    ) -> StoreResult<Vec<EpisodeFeedback>> {
        forward_store!(self, s => s.list_episode_feedback(title_id))
    }

    async fn delete_episode_feedback(&self, key: EpisodeKey) -> StoreResult<bool> {
        forward_store!(self, s => s.delete_episode_feedback(key))
    }

    async fn get_season_feedback(&self, key: SeasonKey) -> StoreResult<Option<SeasonFeedback>> {
        forward_store!(self, s => s.get_season_feedback(key))
    }

    async fn put_season_feedback(&self, feedback: SeasonFeedback) -> StoreResult<()> {
        forward_store!(self, s => s.put_season_feedback(feedback))
    }

    async fn list_season_feedback(
        &self,
        title_id: Option<TitleId>,
    ) -> StoreResult<Vec<SeasonFeedback>> {
        forward_store!(self, s => s.list_season_feedback(title_id))
    }

    async fn delete_season_feedback(&self, key: SeasonKey) -> StoreResult<bool> {
        forward_store!(self, s => s.delete_season_feedback(key))
    }

    async fn get_custom_list(&self, id: &str) -> StoreResult<Option<CustomList>> {
        forward_store!(self, s => s.get_custom_list(id))
    }

    async fn put_custom_list(&self, list: CustomList) -> StoreResult<()> {
        forward_store!(self, s => s.put_custom_list(list))
    }

    async fn list_custom_lists(&self) -> StoreResult<Vec<CustomList>> {
        forward_store!(self, s => s.list_custom_lists())
    }

    async fn delete_custom_list(&self, id: &str) -> StoreResult<bool> {
        forward_store!(self, s => s.delete_custom_list(id))
    }

    async fn get_settings(&self) -> StoreResult<Settings> {
        forward_store!(self, s => s.get_settings())
    }

    async fn put_settings(&self, settings: Settings) -> StoreResult<()> {
        forward_store!(self, s => s.put_settings(settings))
    }

    async fn delete_settings(&self) -> StoreResult<()> {
        forward_store!(self, s => s.delete_settings())
    }

    async fn clear_all(&self) -> StoreResult<()> {
        forward_store!(self, s => s.clear_all())
    }
}
