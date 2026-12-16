//! IndexedDB key encoding, schema versioning, and a pure-Rust `Store` adapter over KV stores.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

#[cfg(test)]
use std::collections::BTreeMap;
use std::future::Future;
#[cfg(test)]
use std::sync::Mutex;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde::de::DeserializeOwned;

use cue_core::{
    CustomList, Episode, EpisodeFeedback, EpisodeKey, SeasonFeedback, SeasonKey, Settings, Store,
    StoreError, StoreResult, Title, TitleId, TitleKind, TrackedTitle, WatchedEpisode,
};

pub const DB_NAME: &str = "cue-db";
pub const SCHEMA_VERSION: u32 = 3;

pub const STORE_TITLES: &str = "titles";
pub const STORE_EPISODES: &str = "episodes";
pub const STORE_TRACKED: &str = "tracked_titles";
pub const STORE_WATCHED: &str = "watched_episodes";
pub const STORE_EPISODE_FEEDBACK: &str = "episode_feedback";
pub const STORE_SEASON_FEEDBACK: &str = "season_feedback";
pub const STORE_CUSTOM_LISTS: &str = "custom_lists";
pub const STORE_SETTINGS: &str = "settings";
pub const STORE_META: &str = "meta";

pub const ALL_STORES: [&str; 9] = [
    STORE_TITLES,
    STORE_EPISODES,
    STORE_TRACKED,
    STORE_WATCHED,
    STORE_EPISODE_FEEDBACK,
    STORE_SEASON_FEEDBACK,
    STORE_CUSTOM_LISTS,
    STORE_SETTINGS,
    STORE_META,
];

pub const SETTINGS_KEY: &str = "current";
pub const META_SCHEMA_KEY: &str = "schema_version";

fn kind_prefix(kind: TitleKind) -> &'static str {
    match kind {
        TitleKind::Tv => "tv",
        TitleKind::Movie => "movie",
    }
}

/// Encodes a [`TitleId`] as `"tv:{id}"` or `"movie:{id}"`.
pub fn title_key(id: TitleId) -> String {
    format!("{}:{}", kind_prefix(id.kind), id.tmdb_id)
}

/// Encodes an [`EpisodeKey`] with zero-padded season and episode numbers for lexicographic sort.
pub fn episode_key(key: EpisodeKey) -> String {
    format!(
        "{}:{:05}:{:05}",
        title_key(key.title_id),
        key.season,
        key.number
    )
}

/// Encodes a [`SeasonKey`] with zero-padded season number for lexicographic sort.
pub fn season_key(key: SeasonKey) -> String {
    format!("{}:{:05}", title_key(key.title_id), key.season)
}

/// Returns inclusive `[start, end]` bounds matching all episodes for `title_id`.
pub fn episode_title_range(title_id: TitleId) -> (String, String) {
    let prefix = format!("{}:", title_key(title_id));
    let end = format!("{prefix}\u{ffff}");
    (prefix, end)
}

/// Encodes a `(EpisodeKey, watched_at)` key preserving chronological order across rewatches.
pub fn watched_key(key: EpisodeKey, watched_at: DateTime<Utc>) -> String {
    let millis = watched_at.timestamp_millis();
    // Shift signed epoch milliseconds into unsigned 20-digit decimal for monotonic lexicographic order.
    let sortable = (millis as u64).wrapping_sub(i64::MIN as u64);
    format!("{}:{sortable:020}", episode_key(key))
}

/// Returns inclusive `[start, end]` bounds matching all watch events for one [`EpisodeKey`].
pub fn watched_episode_range(key: EpisodeKey) -> (String, String) {
    let prefix = format!("{}:", episode_key(key));
    let end = format!("{prefix}\u{ffff}");
    (prefix, end)
}

/// Returns inclusive `[start, end]` bounds matching all watch events for one [`TitleId`].
pub fn watched_title_range(title_id: TitleId) -> (String, String) {
    episode_title_range(title_id)
}

pub fn encode_json<T: Serialize>(value: &T) -> StoreResult<String> {
    serde_json::to_string(value).map_err(|err| StoreError::Serialization(err.to_string()))
}

pub fn decode_json<T: DeserializeOwned>(raw: &str) -> StoreResult<T> {
    serde_json::from_str(raw).map_err(|err| StoreError::Serialization(err.to_string()))
}

/// Low-level string key-value store abstraction matching IndexedDB object stores + key ranges.
pub trait KvStoreEngine {
    fn get_raw(&self, store: &str, key: &str) -> impl Future<Output = StoreResult<Option<String>>>;

    fn put_raw(&self, store: &str, key: &str, val: String)
    -> impl Future<Output = StoreResult<()>>;

    fn put_batch_raw(
        &self,
        store: &str,
        entries: Vec<(String, String)>,
    ) -> impl Future<Output = StoreResult<()>>;

    fn delete_raw(&self, store: &str, key: &str) -> impl Future<Output = StoreResult<bool>>;

    fn list_raw(
        &self,
        store: &str,
        range: Option<(&str, &str)>,
    ) -> impl Future<Output = StoreResult<Vec<(String, String)>>>;

    fn delete_range(
        &self,
        store: &str,
        start: &str,
        end: &str,
    ) -> impl Future<Output = StoreResult<Vec<(String, String)>>>;

    fn clear_all_stores(&self) -> impl Future<Output = StoreResult<()>>;
}

/// Generic [`cue_core::Store`] implemented over any [`KvStoreEngine`].
#[derive(Debug)]
pub struct KeyedStore<E> {
    engine: E,
}

impl<E> KeyedStore<E> {
    pub const fn new(engine: E) -> Self {
        Self { engine }
    }
}

impl<E: KvStoreEngine> Store for KeyedStore<E> {
    async fn get_title(&self, id: TitleId) -> StoreResult<Option<Title>> {
        match self.engine.get_raw(STORE_TITLES, &title_key(id)).await? {
            Some(raw) => decode_json(&raw).map(Some),
            None => Ok(None),
        }
    }

    async fn put_title(&self, title: Title) -> StoreResult<()> {
        let key = title_key(title.id());
        let raw = encode_json(&title)?;
        self.engine.put_raw(STORE_TITLES, &key, raw).await
    }

    async fn list_titles(&self) -> StoreResult<Vec<Title>> {
        let rows = self.engine.list_raw(STORE_TITLES, None).await?;
        let mut titles = Vec::with_capacity(rows.len());
        for (_, raw) in rows {
            titles.push(decode_json(&raw)?);
        }
        titles.sort_by_key(Title::id);
        Ok(titles)
    }

    async fn delete_title(&self, id: TitleId) -> StoreResult<bool> {
        self.engine.delete_raw(STORE_TITLES, &title_key(id)).await
    }

    async fn get_episode(&self, key: EpisodeKey) -> StoreResult<Option<Episode>> {
        match self
            .engine
            .get_raw(STORE_EPISODES, &episode_key(key))
            .await?
        {
            Some(raw) => decode_json(&raw).map(Some),
            None => Ok(None),
        }
    }

    async fn put_episode(&self, episode: Episode) -> StoreResult<()> {
        let key = episode_key(episode.key());
        let raw = encode_json(&episode)?;
        self.engine.put_raw(STORE_EPISODES, &key, raw).await
    }

    async fn put_episodes(&self, episodes: Vec<Episode>) -> StoreResult<()> {
        let mut entries = Vec::with_capacity(episodes.len());
        for ep in episodes {
            entries.push((episode_key(ep.key()), encode_json(&ep)?));
        }
        self.engine.put_batch_raw(STORE_EPISODES, entries).await
    }

    async fn list_episodes(&self, title_id: TitleId) -> StoreResult<Vec<Episode>> {
        let (start, end) = episode_title_range(title_id);
        let rows = self
            .engine
            .list_raw(STORE_EPISODES, Some((&start, &end)))
            .await?;
        let mut episodes = Vec::with_capacity(rows.len());
        for (_, raw) in rows {
            episodes.push(decode_json(&raw)?);
        }
        episodes.sort_by_key(Episode::key);
        Ok(episodes)
    }

    async fn delete_episode(&self, key: EpisodeKey) -> StoreResult<bool> {
        self.engine
            .delete_raw(STORE_EPISODES, &episode_key(key))
            .await
    }

    async fn delete_episodes_for_title(&self, title_id: TitleId) -> StoreResult<usize> {
        let (start, end) = episode_title_range(title_id);
        let removed = self
            .engine
            .delete_range(STORE_EPISODES, &start, &end)
            .await?;
        Ok(removed.len())
    }

    async fn get_tracked_title(&self, id: TitleId) -> StoreResult<Option<TrackedTitle>> {
        match self.engine.get_raw(STORE_TRACKED, &title_key(id)).await? {
            Some(raw) => decode_json(&raw).map(Some),
            None => Ok(None),
        }
    }

    async fn put_tracked_title(&self, tracked: TrackedTitle) -> StoreResult<()> {
        let key = title_key(tracked.title_id);
        let raw = encode_json(&tracked)?;
        self.engine.put_raw(STORE_TRACKED, &key, raw).await
    }

    async fn list_tracked_titles(&self) -> StoreResult<Vec<TrackedTitle>> {
        let rows = self.engine.list_raw(STORE_TRACKED, None).await?;
        let mut tracked: Vec<TrackedTitle> = Vec::with_capacity(rows.len());
        for (_, raw) in rows {
            tracked.push(decode_json(&raw)?);
        }
        tracked.sort_by_key(|item| item.title_id);
        Ok(tracked)
    }

    async fn delete_tracked_title(&self, id: TitleId) -> StoreResult<bool> {
        self.engine.delete_raw(STORE_TRACKED, &title_key(id)).await
    }

    async fn get_watched_episodes(&self, key: EpisodeKey) -> StoreResult<Vec<WatchedEpisode>> {
        let (start, end) = watched_episode_range(key);
        let rows = self
            .engine
            .list_raw(STORE_WATCHED, Some((&start, &end)))
            .await?;
        let mut watched: Vec<WatchedEpisode> = Vec::with_capacity(rows.len());
        for (_, raw) in rows {
            watched.push(decode_json(&raw)?);
        }
        watched.sort_by_key(|w| (w.episode_key(), w.watched_at));
        Ok(watched)
    }

    async fn put_watched_episode(&self, watched: WatchedEpisode) -> StoreResult<()> {
        let key = watched_key(watched.episode_key(), watched.watched_at);
        let raw = encode_json(&watched)?;
        self.engine.put_raw(STORE_WATCHED, &key, raw).await
    }

    async fn list_watched_episodes(
        &self,
        title_id: Option<TitleId>,
    ) -> StoreResult<Vec<WatchedEpisode>> {
        let rows = match title_id {
            Some(tid) => {
                let (start, end) = watched_title_range(tid);
                self.engine
                    .list_raw(STORE_WATCHED, Some((&start, &end)))
                    .await?
            }
            None => self.engine.list_raw(STORE_WATCHED, None).await?,
        };
        let mut watched: Vec<WatchedEpisode> = Vec::with_capacity(rows.len());
        for (_, raw) in rows {
            watched.push(decode_json(&raw)?);
        }
        watched.sort_by_key(|w| (w.episode_key(), w.watched_at));
        Ok(watched)
    }

    async fn delete_watched_episode(
        &self,
        key: EpisodeKey,
        watched_at: DateTime<Utc>,
    ) -> StoreResult<bool> {
        let raw_key = watched_key(key, watched_at);
        self.engine.delete_raw(STORE_WATCHED, &raw_key).await
    }

    async fn delete_watched_episodes_for_episode(
        &self,
        key: EpisodeKey,
    ) -> StoreResult<Vec<WatchedEpisode>> {
        let (start, end) = watched_episode_range(key);
        let removed_rows = self
            .engine
            .delete_range(STORE_WATCHED, &start, &end)
            .await?;
        let mut removed: Vec<WatchedEpisode> = Vec::with_capacity(removed_rows.len());
        for (_, raw) in removed_rows {
            removed.push(decode_json(&raw)?);
        }
        removed.sort_by_key(|w| (w.episode_key(), w.watched_at));
        Ok(removed)
    }

    async fn get_episode_feedback(&self, key: EpisodeKey) -> StoreResult<Option<EpisodeFeedback>> {
        match self
            .engine
            .get_raw(STORE_EPISODE_FEEDBACK, &episode_key(key))
            .await?
        {
            Some(raw) => decode_json(&raw).map(Some),
            None => Ok(None),
        }
    }

    async fn put_episode_feedback(&self, feedback: EpisodeFeedback) -> StoreResult<()> {
        let key = episode_key(feedback.episode_key());
        let raw = encode_json(&feedback)?;
        self.engine.put_raw(STORE_EPISODE_FEEDBACK, &key, raw).await
    }

    async fn list_episode_feedback(
        &self,
        title_id: Option<TitleId>,
    ) -> StoreResult<Vec<EpisodeFeedback>> {
        let rows = match title_id {
            Some(tid) => {
                let (start, end) = episode_title_range(tid);
                self.engine
                    .list_raw(STORE_EPISODE_FEEDBACK, Some((&start, &end)))
                    .await?
            }
            None => self.engine.list_raw(STORE_EPISODE_FEEDBACK, None).await?,
        };
        let mut items = Vec::with_capacity(rows.len());
        for (_, raw) in rows {
            items.push(decode_json(&raw)?);
        }
        items.sort_by_key(EpisodeFeedback::episode_key);
        Ok(items)
    }

    async fn delete_episode_feedback(&self, key: EpisodeKey) -> StoreResult<bool> {
        self.engine
            .delete_raw(STORE_EPISODE_FEEDBACK, &episode_key(key))
            .await
    }

    async fn get_season_feedback(&self, key: SeasonKey) -> StoreResult<Option<SeasonFeedback>> {
        match self
            .engine
            .get_raw(STORE_SEASON_FEEDBACK, &season_key(key))
            .await?
        {
            Some(raw) => decode_json(&raw).map(Some),
            None => Ok(None),
        }
    }

    async fn put_season_feedback(&self, feedback: SeasonFeedback) -> StoreResult<()> {
        let key = season_key(feedback.season_key());
        let raw = encode_json(&feedback)?;
        self.engine.put_raw(STORE_SEASON_FEEDBACK, &key, raw).await
    }

    async fn list_season_feedback(
        &self,
        title_id: Option<TitleId>,
    ) -> StoreResult<Vec<SeasonFeedback>> {
        let rows = match title_id {
            Some(tid) => {
                let (start, end) = episode_title_range(tid);
                self.engine
                    .list_raw(STORE_SEASON_FEEDBACK, Some((&start, &end)))
                    .await?
            }
            None => self.engine.list_raw(STORE_SEASON_FEEDBACK, None).await?,
        };
        let mut items = Vec::with_capacity(rows.len());
        for (_, raw) in rows {
            items.push(decode_json(&raw)?);
        }
        items.sort_by_key(SeasonFeedback::season_key);
        Ok(items)
    }

    async fn delete_season_feedback(&self, key: SeasonKey) -> StoreResult<bool> {
        self.engine
            .delete_raw(STORE_SEASON_FEEDBACK, &season_key(key))
            .await
    }

    async fn get_custom_list(&self, id: &str) -> StoreResult<Option<CustomList>> {
        match self.engine.get_raw(STORE_CUSTOM_LISTS, id).await? {
            Some(raw) => decode_json(&raw).map(Some),
            None => Ok(None),
        }
    }

    async fn put_custom_list(&self, list: CustomList) -> StoreResult<()> {
        let raw = encode_json(&list)?;
        self.engine.put_raw(STORE_CUSTOM_LISTS, &list.id, raw).await
    }

    async fn list_custom_lists(&self) -> StoreResult<Vec<CustomList>> {
        let rows = self.engine.list_raw(STORE_CUSTOM_LISTS, None).await?;
        let mut lists: Vec<CustomList> = Vec::with_capacity(rows.len());
        for (_, raw) in rows {
            lists.push(decode_json(&raw)?);
        }
        lists.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(lists)
    }

    async fn delete_custom_list(&self, id: &str) -> StoreResult<bool> {
        self.engine.delete_raw(STORE_CUSTOM_LISTS, id).await
    }

    async fn get_settings(&self) -> StoreResult<Settings> {
        match self.engine.get_raw(STORE_SETTINGS, SETTINGS_KEY).await? {
            Some(raw) => decode_json(&raw),
            None => Ok(Settings::default()),
        }
    }

    async fn put_settings(&self, settings: Settings) -> StoreResult<()> {
        let raw = encode_json(&settings)?;
        self.engine.put_raw(STORE_SETTINGS, SETTINGS_KEY, raw).await
    }

    async fn delete_settings(&self) -> StoreResult<()> {
        let _ = self.engine.delete_raw(STORE_SETTINGS, SETTINGS_KEY).await?;
        Ok(())
    }

    async fn clear_all(&self) -> StoreResult<()> {
        self.engine.clear_all_stores().await
    }
}

/// Pure-Rust simulation of an IndexedDB database with string-keyed object stores.
#[cfg(test)]
#[derive(Debug, Default)]
pub struct SimKvDb {
    stores: Mutex<BTreeMap<String, BTreeMap<String, String>>>,
}

#[cfg(test)]
impl SimKvDb {
    pub fn new() -> Self {
        let mut stores = BTreeMap::new();
        for name in ALL_STORES {
            stores.insert(name.to_string(), BTreeMap::new());
        }
        Self {
            stores: Mutex::new(stores),
        }
    }
}

#[cfg(test)]
impl KvStoreEngine for SimKvDb {
    async fn get_raw(&self, store: &str, key: &str) -> StoreResult<Option<String>> {
        let guard = self
            .stores
            .lock()
            .map_err(|_| StoreError::Backend("sim db mutex poisoned".into()))?;
        Ok(guard.get(store).and_then(|s| s.get(key).cloned()))
    }

    async fn put_raw(&self, store: &str, key: &str, val: String) -> StoreResult<()> {
        let mut guard = self
            .stores
            .lock()
            .map_err(|_| StoreError::Backend("sim db mutex poisoned".into()))?;
        guard
            .entry(store.to_string())
            .or_default()
            .insert(key.to_string(), val);
        Ok(())
    }

    async fn put_batch_raw(&self, store: &str, entries: Vec<(String, String)>) -> StoreResult<()> {
        let mut guard = self
            .stores
            .lock()
            .map_err(|_| StoreError::Backend("sim db mutex poisoned".into()))?;
        let map = guard.entry(store.to_string()).or_default();
        for (k, v) in entries {
            map.insert(k, v);
        }
        Ok(())
    }

    async fn delete_raw(&self, store: &str, key: &str) -> StoreResult<bool> {
        let mut guard = self
            .stores
            .lock()
            .map_err(|_| StoreError::Backend("sim db mutex poisoned".into()))?;
        Ok(guard.get_mut(store).and_then(|s| s.remove(key)).is_some())
    }

    async fn list_raw(
        &self,
        store: &str,
        range: Option<(&str, &str)>,
    ) -> StoreResult<Vec<(String, String)>> {
        let guard = self
            .stores
            .lock()
            .map_err(|_| StoreError::Backend("sim db mutex poisoned".into()))?;
        let Some(map) = guard.get(store) else {
            return Ok(Vec::new());
        };
        Ok(match range {
            Some((start, end)) => map
                .range(start.to_string()..=end.to_string())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            None => map.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        })
    }

    async fn delete_range(
        &self,
        store: &str,
        start: &str,
        end: &str,
    ) -> StoreResult<Vec<(String, String)>> {
        let mut guard = self
            .stores
            .lock()
            .map_err(|_| StoreError::Backend("sim db mutex poisoned".into()))?;
        let Some(map) = guard.get_mut(store) else {
            return Ok(Vec::new());
        };
        let keys: Vec<String> = map
            .range(start.to_string()..=end.to_string())
            .map(|(k, _)| k.clone())
            .collect();
        let mut removed = Vec::with_capacity(keys.len());
        for k in keys {
            if let Some(v) = map.remove(&k) {
                removed.push((k, v));
            }
        }
        Ok(removed)
    }

    async fn clear_all_stores(&self) -> StoreResult<()> {
        let mut guard = self
            .stores
            .lock()
            .map_err(|_| StoreError::Backend("sim db mutex poisoned".into()))?;
        for map in guard.values_mut() {
            map.clear();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use futures_executor::block_on;

    use super::*;

    #[test]
    fn keyed_store_passes_full_cue_core_contract_suite() {
        block_on(cue_core::store::contract::run_all(|| async {
            KeyedStore::new(SimKvDb::new())
        }));
    }

    #[test]
    fn keys_prevent_tv_movie_and_season_prefix_collisions() {
        assert_ne!(title_key(TitleId::tv(10)), title_key(TitleId::movie(10)));
        let (s1, e1) = episode_title_range(TitleId::tv(1));
        let ep_10 = episode_key(EpisodeKey {
            title_id: TitleId::tv(10),
            season: 1,
            number: 1,
        });
        assert!(!(s1..=e1).contains(&ep_10));
    }

    #[test]
    fn watched_keys_sort_chronologically_across_epoch_and_rewatches() {
        let ep = EpisodeKey {
            title_id: TitleId::tv(95396),
            season: 1,
            number: 2,
        };
        let t1 = DateTime::from_timestamp(-5_000, 0).expect("valid ts");
        let t2 = DateTime::from_timestamp(1_700_000_000, 0).expect("valid ts");
        assert!(watched_key(ep, t1) < watched_key(ep, t2));
    }
}
