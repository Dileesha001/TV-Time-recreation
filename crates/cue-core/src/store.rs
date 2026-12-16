//! Async persistence abstraction, in-memory implementation, and reusable contract test suite.

use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::sync::Mutex;

use chrono::{DateTime, Utc};

use crate::model::{
    CustomList, Episode, EpisodeFeedback, EpisodeKey, SeasonFeedback, SeasonKey, Settings, Title,
    TitleId, TrackedTitle, WatchedEpisode,
};

/// Errors returned by [`Store`] backends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// Storage engine or lock failure.
    Backend(String),
    /// Data encoding or decoding failure.
    Serialization(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Backend(msg) => write!(f, "storage backend error: {msg}"),
            Self::Serialization(msg) => write!(f, "storage serialization error: {msg}"),
        }
    }
}

impl std::error::Error for StoreError {}

/// Convenience result alias for [`Store`] operations.
pub type StoreResult<T> = Result<T, StoreError>;

/// Async persistence contract implemented by local and test backends (e.g. [`MemoryStore`], IndexedDB, SQLite).
///
/// Uses RPITIT without `Send` bounds so browser/WASM backends (such as IndexedDB) can implement
/// it cleanly alongside native async or test backends.
pub trait Store {
    // --- Titles ---

    /// Retrieves a cached catalog [`Title`] by [`TitleId`].
    fn get_title(&self, id: TitleId) -> impl Future<Output = StoreResult<Option<Title>>>;

    /// Inserts or replaces a cached catalog [`Title`].
    fn put_title(&self, title: Title) -> impl Future<Output = StoreResult<()>>;

    /// Lists all cached catalog [`Title`] records in deterministic order.
    fn list_titles(&self) -> impl Future<Output = StoreResult<Vec<Title>>>;

    /// Deletes a cached catalog [`Title`], returning `true` if one existed.
    fn delete_title(&self, id: TitleId) -> impl Future<Output = StoreResult<bool>>;

    // --- Episodes ---

    /// Retrieves a cached [`Episode`] by [`EpisodeKey`].
    fn get_episode(&self, key: EpisodeKey) -> impl Future<Output = StoreResult<Option<Episode>>>;

    /// Inserts or replaces a cached [`Episode`].
    fn put_episode(&self, episode: Episode) -> impl Future<Output = StoreResult<()>>;

    /// Inserts or replaces a batch of cached [`Episode`] records.
    fn put_episodes(&self, episodes: Vec<Episode>) -> impl Future<Output = StoreResult<()>>;

    /// Lists all cached [`Episode`] records for `title_id` in deterministic order.
    fn list_episodes(&self, title_id: TitleId) -> impl Future<Output = StoreResult<Vec<Episode>>>;

    /// Deletes a cached [`Episode`], returning `true` if one existed.
    fn delete_episode(&self, key: EpisodeKey) -> impl Future<Output = StoreResult<bool>>;

    /// Deletes all cached [`Episode`] records for `title_id`, returning the removed count.
    fn delete_episodes_for_title(
        &self,
        title_id: TitleId,
    ) -> impl Future<Output = StoreResult<usize>>;

    // --- Tracked titles ---

    /// Retrieves a user-owned [`TrackedTitle`] by [`TitleId`].
    fn get_tracked_title(
        &self,
        id: TitleId,
    ) -> impl Future<Output = StoreResult<Option<TrackedTitle>>>;

    /// Inserts or replaces a user-owned [`TrackedTitle`].
    fn put_tracked_title(&self, tracked: TrackedTitle) -> impl Future<Output = StoreResult<()>>;

    /// Lists all user-owned [`TrackedTitle`] records in deterministic order.
    fn list_tracked_titles(&self) -> impl Future<Output = StoreResult<Vec<TrackedTitle>>>;

    /// Deletes a user-owned [`TrackedTitle`], returning `true` if one existed.
    fn delete_tracked_title(&self, id: TitleId) -> impl Future<Output = StoreResult<bool>>;

    // --- Watched episodes ---

    /// Retrieves all [`WatchedEpisode`] records for `key`, ordered by `watched_at`.
    fn get_watched_episodes(
        &self,
        key: EpisodeKey,
    ) -> impl Future<Output = StoreResult<Vec<WatchedEpisode>>>;

    /// Records a [`WatchedEpisode`].
    ///
    /// Idempotent for identical `(EpisodeKey, watched_at)` pairs while preserving distinct
    /// rewatch timestamps.
    fn put_watched_episode(&self, watched: WatchedEpisode)
    -> impl Future<Output = StoreResult<()>>;

    /// Lists [`WatchedEpisode`] records, optionally filtered by `title_id`, in deterministic order.
    fn list_watched_episodes(
        &self,
        title_id: Option<TitleId>,
    ) -> impl Future<Output = StoreResult<Vec<WatchedEpisode>>>;

    /// Deletes a specific watch record identified by `(key, watched_at)`, returning `true` if removed.
    fn delete_watched_episode(
        &self,
        key: EpisodeKey,
        watched_at: DateTime<Utc>,
    ) -> impl Future<Output = StoreResult<bool>>;

    /// Deletes all watch records for `key`, returning the removed records in deterministic order.
    fn delete_watched_episodes_for_episode(
        &self,
        key: EpisodeKey,
    ) -> impl Future<Output = StoreResult<Vec<WatchedEpisode>>>;

    // --- Episode feedback (personal rating, mood, note) ---

    /// Retrieves user-owned [`EpisodeFeedback`] for `key`.
    fn get_episode_feedback(
        &self,
        key: EpisodeKey,
    ) -> impl Future<Output = StoreResult<Option<EpisodeFeedback>>>;

    /// Inserts or replaces user-owned [`EpisodeFeedback`].
    fn put_episode_feedback(
        &self,
        feedback: EpisodeFeedback,
    ) -> impl Future<Output = StoreResult<()>>;

    /// Lists [`EpisodeFeedback`] records, optionally filtered by `title_id`, in deterministic order.
    fn list_episode_feedback(
        &self,
        title_id: Option<TitleId>,
    ) -> impl Future<Output = StoreResult<Vec<EpisodeFeedback>>>;

    /// Deletes [`EpisodeFeedback`] for `key`, returning `true` if one existed.
    fn delete_episode_feedback(&self, key: EpisodeKey) -> impl Future<Output = StoreResult<bool>>;

    // --- Season feedback (rating, note, prompt dismissal) ---

    /// Retrieves user-owned [`SeasonFeedback`] for `key`.
    fn get_season_feedback(
        &self,
        key: SeasonKey,
    ) -> impl Future<Output = StoreResult<Option<SeasonFeedback>>>;

    /// Inserts or replaces user-owned [`SeasonFeedback`].
    fn put_season_feedback(
        &self,
        feedback: SeasonFeedback,
    ) -> impl Future<Output = StoreResult<()>>;

    /// Lists [`SeasonFeedback`] records, optionally filtered by `title_id`, in deterministic order.
    fn list_season_feedback(
        &self,
        title_id: Option<TitleId>,
    ) -> impl Future<Output = StoreResult<Vec<SeasonFeedback>>>;

    /// Deletes [`SeasonFeedback`] for `key`, returning `true` if one existed.
    fn delete_season_feedback(&self, key: SeasonKey) -> impl Future<Output = StoreResult<bool>>;

    // --- Custom lists ---

    /// Retrieves a [`CustomList`] by ID.
    fn get_custom_list(&self, id: &str) -> impl Future<Output = StoreResult<Option<CustomList>>>;

    /// Inserts or replaces a [`CustomList`].
    fn put_custom_list(&self, list: CustomList) -> impl Future<Output = StoreResult<()>>;

    /// Lists all [`CustomList`] records ordered deterministically by `(created_at, id)`.
    fn list_custom_lists(&self) -> impl Future<Output = StoreResult<Vec<CustomList>>>;

    /// Deletes a [`CustomList`] by ID, returning `true` if one existed.
    fn delete_custom_list(&self, id: &str) -> impl Future<Output = StoreResult<bool>>;

    // --- Settings ---

    /// Retrieves [`Settings`], returning [`Settings::default()`] when none have been saved.
    fn get_settings(&self) -> impl Future<Output = StoreResult<Settings>>;

    /// Persists [`Settings`].
    fn put_settings(&self, settings: Settings) -> impl Future<Output = StoreResult<()>>;

    /// Resets stored [`Settings`] back to unset (so future reads return defaults).
    fn delete_settings(&self) -> impl Future<Output = StoreResult<()>>;

    // --- Global ---

    /// Removes every record from all entity collections, including settings.
    fn clear_all(&self) -> impl Future<Output = StoreResult<()>>;
}

#[derive(Debug, Default)]
struct MemoryState {
    titles: BTreeMap<TitleId, Title>,
    episodes: BTreeMap<EpisodeKey, Episode>,
    tracked_titles: BTreeMap<TitleId, TrackedTitle>,
    watched_episodes: BTreeMap<(EpisodeKey, DateTime<Utc>), WatchedEpisode>,
    episode_feedback: BTreeMap<EpisodeKey, EpisodeFeedback>,
    season_feedback: BTreeMap<SeasonKey, SeasonFeedback>,
    custom_lists: BTreeMap<String, CustomList>,
    settings: Option<Settings>,
}

/// Thread-safe in-memory [`Store`] implementation for tests and local development.
#[derive(Debug, Default)]
pub struct MemoryStore {
    state: Mutex<MemoryState>,
}

impl MemoryStore {
    /// Creates an empty [`MemoryStore`].
    pub fn new() -> Self {
        Self::default()
    }

    fn lock_state(&self) -> StoreResult<std::sync::MutexGuard<'_, MemoryState>> {
        self.state
            .lock()
            .map_err(|_| StoreError::Backend("memory store mutex poisoned".to_string()))
    }
}

impl Store for MemoryStore {
    async fn get_title(&self, id: TitleId) -> StoreResult<Option<Title>> {
        let guard = self.lock_state()?;
        Ok(guard.titles.get(&id).cloned())
    }

    async fn put_title(&self, title: Title) -> StoreResult<()> {
        let mut guard = self.lock_state()?;
        guard.titles.insert(title.id(), title);
        Ok(())
    }

    async fn list_titles(&self) -> StoreResult<Vec<Title>> {
        let guard = self.lock_state()?;
        Ok(guard.titles.values().cloned().collect())
    }

    async fn delete_title(&self, id: TitleId) -> StoreResult<bool> {
        let mut guard = self.lock_state()?;
        Ok(guard.titles.remove(&id).is_some())
    }

    async fn get_episode(&self, key: EpisodeKey) -> StoreResult<Option<Episode>> {
        let guard = self.lock_state()?;
        Ok(guard.episodes.get(&key).cloned())
    }

    async fn put_episode(&self, episode: Episode) -> StoreResult<()> {
        let mut guard = self.lock_state()?;
        guard.episodes.insert(episode.key(), episode);
        Ok(())
    }

    async fn put_episodes(&self, episodes: Vec<Episode>) -> StoreResult<()> {
        let mut guard = self.lock_state()?;
        for episode in episodes {
            guard.episodes.insert(episode.key(), episode);
        }
        Ok(())
    }

    async fn list_episodes(&self, title_id: TitleId) -> StoreResult<Vec<Episode>> {
        let guard = self.lock_state()?;
        let start = EpisodeKey {
            title_id,
            season: 0,
            number: 0,
        };
        let end = EpisodeKey {
            title_id,
            season: u32::MAX,
            number: u32::MAX,
        };
        Ok(guard
            .episodes
            .range(start..=end)
            .map(|(_, ep)| ep.clone())
            .collect())
    }

    async fn delete_episode(&self, key: EpisodeKey) -> StoreResult<bool> {
        let mut guard = self.lock_state()?;
        Ok(guard.episodes.remove(&key).is_some())
    }

    async fn delete_episodes_for_title(&self, title_id: TitleId) -> StoreResult<usize> {
        let mut guard = self.lock_state()?;
        let before = guard.episodes.len();
        guard.episodes.retain(|k, _| k.title_id != title_id);
        Ok(before - guard.episodes.len())
    }

    async fn get_tracked_title(&self, id: TitleId) -> StoreResult<Option<TrackedTitle>> {
        let guard = self.lock_state()?;
        Ok(guard.tracked_titles.get(&id).cloned())
    }

    async fn put_tracked_title(&self, tracked: TrackedTitle) -> StoreResult<()> {
        let mut guard = self.lock_state()?;
        guard.tracked_titles.insert(tracked.title_id, tracked);
        Ok(())
    }

    async fn list_tracked_titles(&self) -> StoreResult<Vec<TrackedTitle>> {
        let guard = self.lock_state()?;
        Ok(guard.tracked_titles.values().cloned().collect())
    }

    async fn delete_tracked_title(&self, id: TitleId) -> StoreResult<bool> {
        let mut guard = self.lock_state()?;
        Ok(guard.tracked_titles.remove(&id).is_some())
    }

    async fn get_watched_episodes(&self, key: EpisodeKey) -> StoreResult<Vec<WatchedEpisode>> {
        let guard = self.lock_state()?;
        let start = (
            key,
            DateTime::from_timestamp(i64::MIN / 1_000_000, 0).unwrap_or(DateTime::<Utc>::MIN_UTC),
        );
        let end = (key, DateTime::<Utc>::MAX_UTC);
        Ok(guard
            .watched_episodes
            .range(start..=end)
            .map(|(_, w)| w.clone())
            .collect())
    }

    async fn put_watched_episode(&self, watched: WatchedEpisode) -> StoreResult<()> {
        let mut guard = self.lock_state()?;
        guard
            .watched_episodes
            .insert((watched.episode_key(), watched.watched_at), watched);
        Ok(())
    }

    async fn list_watched_episodes(
        &self,
        title_id: Option<TitleId>,
    ) -> StoreResult<Vec<WatchedEpisode>> {
        let guard = self.lock_state()?;
        Ok(match title_id {
            Some(tid) => guard
                .watched_episodes
                .iter()
                .filter(|((k, _), _)| k.title_id == tid)
                .map(|(_, w)| w.clone())
                .collect(),
            None => guard.watched_episodes.values().cloned().collect(),
        })
    }

    async fn delete_watched_episode(
        &self,
        key: EpisodeKey,
        watched_at: DateTime<Utc>,
    ) -> StoreResult<bool> {
        let mut guard = self.lock_state()?;
        Ok(guard.watched_episodes.remove(&(key, watched_at)).is_some())
    }

    async fn delete_watched_episodes_for_episode(
        &self,
        key: EpisodeKey,
    ) -> StoreResult<Vec<WatchedEpisode>> {
        let mut guard = self.lock_state()?;
        let keys_to_remove: Vec<(EpisodeKey, DateTime<Utc>)> = guard
            .watched_episodes
            .keys()
            .filter(|(k, _)| *k == key)
            .cloned()
            .collect();
        let mut removed = Vec::with_capacity(keys_to_remove.len());
        for composite in keys_to_remove {
            if let Some(record) = guard.watched_episodes.remove(&composite) {
                removed.push(record);
            }
        }
        Ok(removed)
    }

    async fn get_episode_feedback(&self, key: EpisodeKey) -> StoreResult<Option<EpisodeFeedback>> {
        let guard = self.lock_state()?;
        Ok(guard.episode_feedback.get(&key).cloned())
    }

    async fn put_episode_feedback(&self, feedback: EpisodeFeedback) -> StoreResult<()> {
        let mut guard = self.lock_state()?;
        guard
            .episode_feedback
            .insert(feedback.episode_key(), feedback);
        Ok(())
    }

    async fn list_episode_feedback(
        &self,
        title_id: Option<TitleId>,
    ) -> StoreResult<Vec<EpisodeFeedback>> {
        let guard = self.lock_state()?;
        Ok(match title_id {
            Some(tid) => guard
                .episode_feedback
                .iter()
                .filter(|(k, _)| k.title_id == tid)
                .map(|(_, f)| f.clone())
                .collect(),
            None => guard.episode_feedback.values().cloned().collect(),
        })
    }

    async fn delete_episode_feedback(&self, key: EpisodeKey) -> StoreResult<bool> {
        let mut guard = self.lock_state()?;
        Ok(guard.episode_feedback.remove(&key).is_some())
    }

    async fn get_season_feedback(&self, key: SeasonKey) -> StoreResult<Option<SeasonFeedback>> {
        let guard = self.lock_state()?;
        Ok(guard.season_feedback.get(&key).cloned())
    }

    async fn put_season_feedback(&self, feedback: SeasonFeedback) -> StoreResult<()> {
        let mut guard = self.lock_state()?;
        guard
            .season_feedback
            .insert(feedback.season_key(), feedback);
        Ok(())
    }

    async fn list_season_feedback(
        &self,
        title_id: Option<TitleId>,
    ) -> StoreResult<Vec<SeasonFeedback>> {
        let guard = self.lock_state()?;
        Ok(match title_id {
            Some(tid) => guard
                .season_feedback
                .iter()
                .filter(|(k, _)| k.title_id == tid)
                .map(|(_, f)| f.clone())
                .collect(),
            None => guard.season_feedback.values().cloned().collect(),
        })
    }

    async fn delete_season_feedback(&self, key: SeasonKey) -> StoreResult<bool> {
        let mut guard = self.lock_state()?;
        Ok(guard.season_feedback.remove(&key).is_some())
    }

    async fn get_custom_list(&self, id: &str) -> StoreResult<Option<CustomList>> {
        let guard = self.lock_state()?;
        Ok(guard.custom_lists.get(id).cloned())
    }

    async fn put_custom_list(&self, list: CustomList) -> StoreResult<()> {
        let mut guard = self.lock_state()?;
        guard.custom_lists.insert(list.id.clone(), list);
        Ok(())
    }

    async fn list_custom_lists(&self) -> StoreResult<Vec<CustomList>> {
        let guard = self.lock_state()?;
        let mut lists: Vec<_> = guard.custom_lists.values().cloned().collect();
        lists.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(lists)
    }

    async fn delete_custom_list(&self, id: &str) -> StoreResult<bool> {
        let mut guard = self.lock_state()?;
        Ok(guard.custom_lists.remove(id).is_some())
    }

    async fn get_settings(&self) -> StoreResult<Settings> {
        let guard = self.lock_state()?;
        Ok(guard.settings.clone().unwrap_or_default())
    }

    async fn put_settings(&self, settings: Settings) -> StoreResult<()> {
        let mut guard = self.lock_state()?;
        guard.settings = Some(settings);
        Ok(())
    }

    async fn delete_settings(&self) -> StoreResult<()> {
        let mut guard = self.lock_state()?;
        guard.settings = None;
        Ok(())
    }

    async fn clear_all(&self) -> StoreResult<()> {
        let mut guard = self.lock_state()?;
        guard.titles.clear();
        guard.episodes.clear();
        guard.tracked_titles.clear();
        guard.watched_episodes.clear();
        guard.episode_feedback.clear();
        guard.season_feedback.clear();
        guard.custom_lists.clear();
        guard.settings = None;
        Ok(())
    }
}

/// Reusable async contract tests that any [`Store`] implementation must satisfy.
pub mod contract {
    use std::future::Future;

    use chrono::{DateTime, NaiveDate, Utc};

    use crate::model::{
        CustomList, Episode, EpisodeFeedback, EpisodeKey, EpisodeMood, RuntimeUnits,
        SeasonFeedback, SeasonKey, Settings, ThemePreference, Title, TitleDetails, TitleId,
        TitleKind, TitleStatus, TrackedTitle, TrackingState, WatchedEpisode,
    };

    use super::Store;

    fn ts(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(secs, 0).expect("valid unix timestamp")
    }

    fn sample_tv_title(id: u64, name: &str) -> Title {
        Title {
            tmdb_id: id,
            kind: TitleKind::Tv,
            name: name.to_string(),
            poster_path: Some(format!("/{id}.jpg")),
            status: TitleStatus::ReturningSeries,
            first_air_date: NaiveDate::from_ymd_opt(2022, 2, 18),
            tint: Some("#1D3A57".to_string()),
            details: TitleDetails::default(),
        }
    }

    fn sample_movie_title(id: u64, name: &str) -> Title {
        Title {
            tmdb_id: id,
            kind: TitleKind::Movie,
            name: name.to_string(),
            poster_path: None,
            status: TitleStatus::Released,
            first_air_date: NaiveDate::from_ymd_opt(2006, 8, 25),
            tint: None,
            details: TitleDetails::default(),
        }
    }

    /// Verifies catalog title get, put, upsert, list, and delete behavior, including kind separation.
    pub async fn test_titles_crud<S: Store>(store: &S) {
        assert_eq!(
            store.get_title(TitleId::tv(95396)).await.unwrap(),
            None,
            "missing title returns None"
        );
        assert!(store.list_titles().await.unwrap().is_empty());

        let tv = sample_tv_title(95396, "Severance");
        let movie_same_id = sample_movie_title(95396, "Severance (Movie)");
        store.put_title(tv.clone()).await.unwrap();
        store.put_title(movie_same_id.clone()).await.unwrap();

        assert_eq!(store.get_title(tv.id()).await.unwrap(), Some(tv.clone()));
        assert_eq!(
            store.get_title(movie_same_id.id()).await.unwrap(),
            Some(movie_same_id.clone())
        );
        assert_eq!(store.list_titles().await.unwrap().len(), 2);

        let mut updated = tv.clone();
        updated.name = "Severance (Updated)".to_string();
        store.put_title(updated.clone()).await.unwrap();
        assert_eq!(store.get_title(tv.id()).await.unwrap(), Some(updated));
        assert_eq!(store.list_titles().await.unwrap().len(), 2);

        assert!(store.delete_title(tv.id()).await.unwrap());
        assert!(!store.delete_title(tv.id()).await.unwrap());
        assert_eq!(store.get_title(tv.id()).await.unwrap(), None);
        assert_eq!(store.list_titles().await.unwrap(), vec![movie_same_id]);
    }

    /// Verifies episode single/batch upsert, listing scoped by `TitleId`, and single/bulk deletion.
    pub async fn test_episodes_crud_and_batch<S: Store>(store: &S) {
        let show_a = TitleId::tv(10);
        let show_b = TitleId::tv(20);

        let ep1 = Episode {
            title_id: show_a,
            season: 1,
            number: 1,
            name: "Pilot".to_string(),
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
        let ep2 = Episode {
            title_id: show_a,
            season: 1,
            number: 2,
            name: "Second".to_string(),
            air_date: NaiveDate::from_ymd_opt(2024, 1, 8),
            runtime: Some(42),
            overview: None,
            still_path: None,
            episode_type: None,
            tmdb_rating_tenths: None,
            tmdb_vote_count: None,
            crew: Vec::new(),
            guest_stars: Vec::new(),
        };
        let other = Episode {
            title_id: show_b,
            season: 1,
            number: 1,
            name: "Other".to_string(),
            air_date: None,
            runtime: None,
            overview: None,
            still_path: None,
            episode_type: None,
            tmdb_rating_tenths: None,
            tmdb_vote_count: None,
            crew: Vec::new(),
            guest_stars: Vec::new(),
        };

        store.put_episode(ep1.clone()).await.unwrap();
        assert_eq!(
            store.get_episode(ep1.key()).await.unwrap(),
            Some(ep1.clone())
        );

        let mut ep1_updated = ep1.clone();
        ep1_updated.name = "Pilot (Revised)".to_string();
        store
            .put_episodes(vec![ep1_updated.clone(), ep2.clone(), other.clone()])
            .await
            .unwrap();

        let a_list = store.list_episodes(show_a).await.unwrap();
        assert_eq!(a_list, vec![ep1_updated.clone(), ep2.clone()]);
        assert_eq!(
            store.list_episodes(show_b).await.unwrap(),
            vec![other.clone()]
        );

        assert!(store.delete_episode(ep2.key()).await.unwrap());
        assert!(!store.delete_episode(ep2.key()).await.unwrap());
        assert_eq!(
            store.list_episodes(show_a).await.unwrap(),
            vec![ep1_updated]
        );

        assert_eq!(store.delete_episodes_for_title(show_a).await.unwrap(), 1);
        assert_eq!(store.delete_episodes_for_title(show_a).await.unwrap(), 0);
        assert!(store.list_episodes(show_a).await.unwrap().is_empty());
        assert_eq!(store.list_episodes(show_b).await.unwrap(), vec![other]);
    }

    /// Verifies tracked title CRUD and state transitions.
    pub async fn test_tracked_titles_crud<S: Store>(store: &S) {
        let id = TitleId::tv(95396);
        assert_eq!(store.get_tracked_title(id).await.unwrap(), None);

        let initial = TrackedTitle {
            title_id: id,
            state: TrackingState::Watching,
            added_at: ts(1_700_000_000),
            rating: None,
            note: None,
        };
        store.put_tracked_title(initial.clone()).await.unwrap();
        assert_eq!(store.get_tracked_title(id).await.unwrap(), Some(initial));

        let updated = TrackedTitle {
            title_id: id,
            state: TrackingState::Completed,
            added_at: ts(1_700_000_000),
            rating: Some(5),
            note: Some("Done".to_string()),
        };
        store.put_tracked_title(updated.clone()).await.unwrap();
        assert_eq!(store.list_tracked_titles().await.unwrap(), vec![updated]);

        assert!(store.delete_tracked_title(id).await.unwrap());
        assert!(!store.delete_tracked_title(id).await.unwrap());
        assert!(store.list_tracked_titles().await.unwrap().is_empty());
    }

    /// Verifies watched episode idempotency, rewatches, filtering, and single/bulk unmark.
    pub async fn test_watched_episodes_rewatches_idempotency_and_unmark<S: Store>(store: &S) {
        let show_a = TitleId::tv(1);
        let show_b = TitleId::movie(2);
        let key_a = EpisodeKey {
            title_id: show_a,
            season: 1,
            number: 1,
        };
        let key_b = EpisodeKey {
            title_id: show_b,
            season: 0,
            number: 0,
        };

        let watch1 = WatchedEpisode::episode(show_a, 1, 1, ts(1_700_000_100));
        let watch2 = WatchedEpisode::episode(show_a, 1, 1, ts(1_700_000_200));
        let movie_watch = WatchedEpisode::movie(show_b, ts(1_700_000_300));

        // Putting the exact same (key, timestamp) twice is idempotent.
        store.put_watched_episode(watch1.clone()).await.unwrap();
        store.put_watched_episode(watch1.clone()).await.unwrap();
        assert_eq!(
            store.get_watched_episodes(key_a).await.unwrap(),
            vec![watch1.clone()]
        );

        // A second timestamp represents a rewatch and must be preserved.
        store.put_watched_episode(watch2.clone()).await.unwrap();
        store
            .put_watched_episode(movie_watch.clone())
            .await
            .unwrap();

        assert_eq!(
            store.get_watched_episodes(key_a).await.unwrap(),
            vec![watch1.clone(), watch2.clone()]
        );
        assert_eq!(
            store.list_watched_episodes(Some(show_a)).await.unwrap(),
            vec![watch1.clone(), watch2.clone()]
        );
        assert_eq!(
            store.list_watched_episodes(Some(show_b)).await.unwrap(),
            vec![movie_watch.clone()]
        );
        assert_eq!(store.list_watched_episodes(None).await.unwrap().len(), 3);

        // Removing one watch timestamp keeps the other.
        assert!(
            store
                .delete_watched_episode(key_a, watch1.watched_at)
                .await
                .unwrap()
        );
        assert!(
            !store
                .delete_watched_episode(key_a, watch1.watched_at)
                .await
                .unwrap()
        );
        assert_eq!(
            store.get_watched_episodes(key_a).await.unwrap(),
            vec![watch2.clone()]
        );

        // Put watch1 back, then remove all watches for key_a at once.
        store.put_watched_episode(watch1.clone()).await.unwrap();
        let removed = store
            .delete_watched_episodes_for_episode(key_a)
            .await
            .unwrap();
        assert_eq!(removed, vec![watch1, watch2]);
        assert!(store.get_watched_episodes(key_a).await.unwrap().is_empty());
        assert_eq!(
            store.get_watched_episodes(key_b).await.unwrap(),
            vec![movie_watch]
        );
    }

    /// Verifies episode feedback CRUD, scoping by `TitleId`, and deletion.
    pub async fn test_episode_feedback_crud<S: Store>(store: &S) {
        let show_a = TitleId::tv(11);
        let show_b = TitleId::tv(22);
        let key_a = EpisodeKey {
            title_id: show_a,
            season: 1,
            number: 1,
        };
        assert_eq!(store.get_episode_feedback(key_a).await.unwrap(), None);

        let fb_a = EpisodeFeedback {
            title_id: show_a,
            season: 1,
            number: 1,
            rating: Some(5),
            mood: Some(EpisodeMood::LovedIt),
            note: Some("Strong opener".to_string()),
            updated_at: ts(1_700_000_000),
        };
        let fb_b = EpisodeFeedback {
            title_id: show_b,
            season: 2,
            number: 3,
            rating: Some(4),
            mood: None,
            note: None,
            updated_at: ts(1_700_000_100),
        };
        store.put_episode_feedback(fb_a.clone()).await.unwrap();
        store.put_episode_feedback(fb_b.clone()).await.unwrap();
        assert_eq!(
            store.get_episode_feedback(key_a).await.unwrap(),
            Some(fb_a.clone())
        );
        assert_eq!(
            store.list_episode_feedback(Some(show_a)).await.unwrap(),
            vec![fb_a.clone()]
        );
        assert_eq!(store.list_episode_feedback(None).await.unwrap().len(), 2);

        assert!(store.delete_episode_feedback(key_a).await.unwrap());
        assert!(!store.delete_episode_feedback(key_a).await.unwrap());
        assert_eq!(store.get_episode_feedback(key_a).await.unwrap(), None);
        assert_eq!(store.list_episode_feedback(None).await.unwrap(), vec![fb_b]);
    }

    /// Verifies settings defaults, persistence, and reset.
    pub async fn test_settings_default_update_and_reset<S: Store>(store: &S) {
        assert_eq!(store.get_settings().await.unwrap(), Settings::default());

        let custom = Settings {
            theme: ThemePreference::Light,
            region: "CA".to_string(),
            quiet_mode: true,
            units: RuntimeUnits::HoursAndMinutes,
            ..Settings::default()
        };
        store.put_settings(custom.clone()).await.unwrap();
        assert_eq!(store.get_settings().await.unwrap(), custom);

        store.delete_settings().await.unwrap();
        assert_eq!(store.get_settings().await.unwrap(), Settings::default());
    }

    /// Verifies `clear_all` wipes every entity collection including settings.
    pub async fn test_clear_all<S: Store>(store: &S) {
        let id = TitleId::tv(99);
        store.put_title(sample_tv_title(99, "Andor")).await.unwrap();
        store
            .put_episode(Episode {
                title_id: id,
                season: 1,
                number: 1,
                name: "Kassa".to_string(),
                air_date: NaiveDate::from_ymd_opt(2022, 9, 21),
                runtime: Some(42),
                overview: None,
                still_path: None,
                episode_type: None,
                tmdb_rating_tenths: None,
                tmdb_vote_count: None,
                crew: Vec::new(),
                guest_stars: Vec::new(),
            })
            .await
            .unwrap();
        store
            .put_episode_feedback(EpisodeFeedback {
                title_id: id,
                season: 1,
                number: 1,
                rating: Some(5),
                mood: Some(EpisodeMood::Tense),
                note: Some("Great".to_string()),
                updated_at: ts(1_700_000_200),
            })
            .await
            .unwrap();
        store
            .put_tracked_title(TrackedTitle {
                title_id: id,
                state: TrackingState::Watching,
                added_at: ts(1_700_000_000),
                rating: None,
                note: None,
            })
            .await
            .unwrap();
        store
            .put_watched_episode(WatchedEpisode::episode(id, 1, 1, ts(1_700_000_100)))
            .await
            .unwrap();
        store
            .put_settings(Settings {
                quiet_mode: true,
                ..Settings::default()
            })
            .await
            .unwrap();

        store.clear_all().await.unwrap();

        assert!(store.list_titles().await.unwrap().is_empty());
        assert!(store.list_episodes(id).await.unwrap().is_empty());
        assert!(store.list_tracked_titles().await.unwrap().is_empty());
        assert!(store.list_watched_episodes(None).await.unwrap().is_empty());
        assert!(store.list_episode_feedback(None).await.unwrap().is_empty());
        assert_eq!(store.get_settings().await.unwrap(), Settings::default());
    }

    /// Verifies season feedback and custom lists CRUD operations on [`Store`].
    pub async fn test_lists_and_season_feedback_crud<S: Store>(store: &S) {
        let id = TitleId::tv(95396);
        let sk = SeasonKey {
            title_id: id,
            season: 1,
        };
        assert_eq!(store.get_season_feedback(sk).await.unwrap(), None);
        let sf = SeasonFeedback {
            title_id: id,
            season: 1,
            rating: Some(5),
            note: Some("Stellar season".to_string()),
            prompt_dismissed: true,
            updated_at: ts(1_700_000_000),
        };
        store.put_season_feedback(sf.clone()).await.unwrap();
        assert_eq!(
            store.get_season_feedback(sk).await.unwrap(),
            Some(sf.clone())
        );
        assert_eq!(
            store.list_season_feedback(Some(id)).await.unwrap(),
            vec![sf]
        );
        assert!(store.delete_season_feedback(sk).await.unwrap());
        assert_eq!(store.get_season_feedback(sk).await.unwrap(), None);

        let list = CustomList {
            id: "favs".to_string(),
            name: "Favorites".to_string(),
            description: None,
            items: vec![id, TitleId::movie(5072)],
            created_at: ts(1_700_000_100),
            updated_at: ts(1_700_000_200),
        };
        store.put_custom_list(list.clone()).await.unwrap();
        assert_eq!(
            store.get_custom_list("favs").await.unwrap(),
            Some(list.clone())
        );
        assert_eq!(store.list_custom_lists().await.unwrap(), vec![list]);
        assert!(store.delete_custom_list("favs").await.unwrap());
        assert_eq!(store.get_custom_list("favs").await.unwrap(), None);
    }

    /// Runs the full [`Store`] contract suite against fresh stores produced by `make_store`.
    pub async fn run_all<S, F, Fut>(mut make_store: F)
    where
        S: Store,
        F: FnMut() -> Fut,
        Fut: Future<Output = S>,
    {
        let s1 = make_store().await;
        test_titles_crud(&s1).await;

        let s2 = make_store().await;
        test_episodes_crud_and_batch(&s2).await;

        let s3 = make_store().await;
        test_tracked_titles_crud(&s3).await;

        let s4 = make_store().await;
        test_watched_episodes_rewatches_idempotency_and_unmark(&s4).await;

        let s5 = make_store().await;
        test_episode_feedback_crud(&s5).await;

        let s6 = make_store().await;
        test_settings_default_update_and_reset(&s6).await;

        let s7 = make_store().await;
        test_clear_all(&s7).await;

        let s8 = make_store().await;
        test_lists_and_season_feedback_crud(&s8).await;
    }
}

#[cfg(test)]
mod tests {
    use futures_executor::block_on;

    use super::{MemoryStore, contract};

    #[test]
    fn memory_store_passes_titles_contract() {
        let store = MemoryStore::new();
        block_on(contract::test_titles_crud(&store));
    }

    #[test]
    fn memory_store_passes_episodes_contract() {
        let store = MemoryStore::new();
        block_on(contract::test_episodes_crud_and_batch(&store));
    }

    #[test]
    fn memory_store_passes_tracked_titles_contract() {
        let store = MemoryStore::new();
        block_on(contract::test_tracked_titles_crud(&store));
    }

    #[test]
    fn memory_store_passes_watched_episodes_contract() {
        let store = MemoryStore::new();
        block_on(contract::test_watched_episodes_rewatches_idempotency_and_unmark(&store));
    }

    #[test]
    fn memory_store_passes_settings_contract() {
        let store = MemoryStore::new();
        block_on(contract::test_settings_default_update_and_reset(&store));
    }

    #[test]
    fn memory_store_passes_clear_all_contract() {
        let store = MemoryStore::new();
        block_on(contract::test_clear_all(&store));
    }

    #[test]
    fn memory_store_passes_full_contract_suite() {
        block_on(contract::run_all(|| async { MemoryStore::new() }));
    }
}
