//! SQLite [`cue_core::Store`] adapter for Cue native / Android builds (Task 5.10).

use std::path::Path;
use std::sync::Mutex;

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};

use cue_core::{
    CustomList, Episode, EpisodeFeedback, EpisodeKey, SeasonFeedback, SeasonKey, Settings, Store,
    StoreError, StoreResult, Title, TitleId, TitleKind, TrackedTitle, WatchedEpisode,
};

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS titles (
    kind_num   INTEGER NOT NULL,
    tmdb_id    INTEGER NOT NULL,
    json_data  TEXT NOT NULL,
    PRIMARY KEY (kind_num, tmdb_id)
);

CREATE TABLE IF NOT EXISTS episodes (
    kind_num   INTEGER NOT NULL,
    tmdb_id    INTEGER NOT NULL,
    season     INTEGER NOT NULL,
    number     INTEGER NOT NULL,
    json_data  TEXT NOT NULL,
    PRIMARY KEY (kind_num, tmdb_id, season, number)
);

CREATE TABLE IF NOT EXISTS tracked_titles (
    kind_num   INTEGER NOT NULL,
    tmdb_id    INTEGER NOT NULL,
    json_data  TEXT NOT NULL,
    PRIMARY KEY (kind_num, tmdb_id)
);

CREATE TABLE IF NOT EXISTS watched_episodes (
    kind_num        INTEGER NOT NULL,
    tmdb_id         INTEGER NOT NULL,
    season          INTEGER NOT NULL,
    number          INTEGER NOT NULL,
    watched_at_secs INTEGER NOT NULL,
    json_data       TEXT NOT NULL,
    PRIMARY KEY (kind_num, tmdb_id, season, number, watched_at_secs)
);

CREATE TABLE IF NOT EXISTS episode_feedback (
    kind_num   INTEGER NOT NULL,
    tmdb_id    INTEGER NOT NULL,
    season     INTEGER NOT NULL,
    number     INTEGER NOT NULL,
    json_data  TEXT NOT NULL,
    PRIMARY KEY (kind_num, tmdb_id, season, number)
);

CREATE TABLE IF NOT EXISTS season_feedback (
    kind_num   INTEGER NOT NULL,
    tmdb_id    INTEGER NOT NULL,
    season     INTEGER NOT NULL,
    json_data  TEXT NOT NULL,
    PRIMARY KEY (kind_num, tmdb_id, season)
);

CREATE TABLE IF NOT EXISTS custom_lists (
    id            TEXT PRIMARY KEY,
    created_at_ms INTEGER NOT NULL,
    json_data     TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS settings (
    id        INTEGER PRIMARY KEY CHECK (id = 1),
    json_data TEXT NOT NULL
);
"#;

fn kind_num(kind: TitleKind) -> i64 {
    match kind {
        TitleKind::Tv => 0,
        TitleKind::Movie => 1,
    }
}

fn map_sql_err(err: rusqlite::Error) -> StoreError {
    StoreError::Backend(err.to_string())
}

fn encode_json<T: serde::Serialize>(val: &T) -> StoreResult<String> {
    serde_json::to_string(val).map_err(|err| StoreError::Serialization(err.to_string()))
}

fn decode_json<T: serde::de::DeserializeOwned>(raw: &str) -> StoreResult<T> {
    serde_json::from_str(raw).map_err(|err| StoreError::Serialization(err.to_string()))
}

/// Thread-safe SQLite-backed implementation of [`cue_core::Store`].
pub struct SqliteStore {
    conn: Mutex<Connection>,
}

impl SqliteStore {
    /// Opens or creates a persistent SQLite database at `path` and ensures schema tables exist.
    pub fn open(path: impl AsRef<Path>) -> StoreResult<Self> {
        let conn = Connection::open(path).map_err(map_sql_err)?;
        let _ = conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;");
        conn.execute_batch(SCHEMA_SQL).map_err(map_sql_err)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Opens an isolated in-memory SQLite database (useful for tests).
    pub fn open_in_memory() -> StoreResult<Self> {
        let conn = Connection::open_in_memory().map_err(map_sql_err)?;
        conn.execute_batch(SCHEMA_SQL).map_err(map_sql_err)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn lock_conn(&self) -> StoreResult<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| StoreError::Backend("sqlite mutex poisoned".to_string()))
    }
}

impl Store for SqliteStore {
    async fn get_title(&self, id: TitleId) -> StoreResult<Option<Title>> {
        let conn = self.lock_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT json_data FROM titles WHERE kind_num = ?1 AND tmdb_id = ?2",
                params![kind_num(id.kind), id.tmdb_id as i64],
                |row| row.get(0),
            )
            .optional()
            .map_err(map_sql_err)?;
        raw.as_deref().map(decode_json).transpose()
    }

    async fn put_title(&self, title: Title) -> StoreResult<()> {
        let id = title.id();
        let json = encode_json(&title)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO titles (kind_num, tmdb_id, json_data) VALUES (?1, ?2, ?3)",
            params![kind_num(id.kind), id.tmdb_id as i64, json],
        )
        .map_err(map_sql_err)?;
        Ok(())
    }

    async fn list_titles(&self) -> StoreResult<Vec<Title>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT json_data FROM titles ORDER BY kind_num ASC, tmdb_id ASC")
            .map_err(map_sql_err)?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(map_sql_err)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(decode_json(&row.map_err(map_sql_err)?)?);
        }
        Ok(out)
    }

    async fn delete_title(&self, id: TitleId) -> StoreResult<bool> {
        let conn = self.lock_conn()?;
        let n = conn
            .execute(
                "DELETE FROM titles WHERE kind_num = ?1 AND tmdb_id = ?2",
                params![kind_num(id.kind), id.tmdb_id as i64],
            )
            .map_err(map_sql_err)?;
        Ok(n > 0)
    }

    async fn get_episode(&self, key: EpisodeKey) -> StoreResult<Option<Episode>> {
        let conn = self.lock_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT json_data FROM episodes WHERE kind_num = ?1 AND tmdb_id = ?2 AND season = ?3 AND number = ?4",
                params![
                    kind_num(key.title_id.kind),
                    key.title_id.tmdb_id as i64,
                    i64::from(key.season),
                    i64::from(key.number)
                ],
                |row| row.get(0),
            )
            .optional()
            .map_err(map_sql_err)?;
        raw.as_deref().map(decode_json).transpose()
    }

    async fn put_episode(&self, episode: Episode) -> StoreResult<()> {
        let json = encode_json(&episode)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO episodes (kind_num, tmdb_id, season, number, json_data) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                kind_num(episode.title_id.kind),
                episode.title_id.tmdb_id as i64,
                i64::from(episode.season),
                i64::from(episode.number),
                json
            ],
        )
        .map_err(map_sql_err)?;
        Ok(())
    }

    async fn put_episodes(&self, episodes: Vec<Episode>) -> StoreResult<()> {
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction().map_err(map_sql_err)?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO episodes (kind_num, tmdb_id, season, number, json_data) VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(map_sql_err)?;
            for ep in episodes {
                let json = encode_json(&ep)?;
                stmt.execute(params![
                    kind_num(ep.title_id.kind),
                    ep.title_id.tmdb_id as i64,
                    i64::from(ep.season),
                    i64::from(ep.number),
                    json
                ])
                .map_err(map_sql_err)?;
            }
        }
        tx.commit().map_err(map_sql_err)?;
        Ok(())
    }

    async fn list_episodes(&self, title_id: TitleId) -> StoreResult<Vec<Episode>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT json_data FROM episodes WHERE kind_num = ?1 AND tmdb_id = ?2 ORDER BY season ASC, number ASC",
            )
            .map_err(map_sql_err)?;
        let rows = stmt
            .query_map(
                params![kind_num(title_id.kind), title_id.tmdb_id as i64],
                |r| r.get::<_, String>(0),
            )
            .map_err(map_sql_err)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(decode_json(&row.map_err(map_sql_err)?)?);
        }
        Ok(out)
    }

    async fn delete_episode(&self, key: EpisodeKey) -> StoreResult<bool> {
        let conn = self.lock_conn()?;
        let n = conn
            .execute(
                "DELETE FROM episodes WHERE kind_num = ?1 AND tmdb_id = ?2 AND season = ?3 AND number = ?4",
                params![
                    kind_num(key.title_id.kind),
                    key.title_id.tmdb_id as i64,
                    i64::from(key.season),
                    i64::from(key.number)
                ],
            )
            .map_err(map_sql_err)?;
        Ok(n > 0)
    }

    async fn delete_episodes_for_title(&self, title_id: TitleId) -> StoreResult<usize> {
        let conn = self.lock_conn()?;
        conn.execute(
            "DELETE FROM episodes WHERE kind_num = ?1 AND tmdb_id = ?2",
            params![kind_num(title_id.kind), title_id.tmdb_id as i64],
        )
        .map_err(map_sql_err)
    }

    async fn get_tracked_title(&self, id: TitleId) -> StoreResult<Option<TrackedTitle>> {
        let conn = self.lock_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT json_data FROM tracked_titles WHERE kind_num = ?1 AND tmdb_id = ?2",
                params![kind_num(id.kind), id.tmdb_id as i64],
                |row| row.get(0),
            )
            .optional()
            .map_err(map_sql_err)?;
        raw.as_deref().map(decode_json).transpose()
    }

    async fn put_tracked_title(&self, tracked: TrackedTitle) -> StoreResult<()> {
        let json = encode_json(&tracked)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO tracked_titles (kind_num, tmdb_id, json_data) VALUES (?1, ?2, ?3)",
            params![kind_num(tracked.title_id.kind), tracked.title_id.tmdb_id as i64, json],
        )
        .map_err(map_sql_err)?;
        Ok(())
    }

    async fn list_tracked_titles(&self) -> StoreResult<Vec<TrackedTitle>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT json_data FROM tracked_titles ORDER BY kind_num ASC, tmdb_id ASC")
            .map_err(map_sql_err)?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(map_sql_err)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(decode_json(&row.map_err(map_sql_err)?)?);
        }
        Ok(out)
    }

    async fn delete_tracked_title(&self, id: TitleId) -> StoreResult<bool> {
        let conn = self.lock_conn()?;
        let n = conn
            .execute(
                "DELETE FROM tracked_titles WHERE kind_num = ?1 AND tmdb_id = ?2",
                params![kind_num(id.kind), id.tmdb_id as i64],
            )
            .map_err(map_sql_err)?;
        Ok(n > 0)
    }

    async fn get_watched_episodes(&self, key: EpisodeKey) -> StoreResult<Vec<WatchedEpisode>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT json_data FROM watched_episodes WHERE kind_num = ?1 AND tmdb_id = ?2 AND season = ?3 AND number = ?4 ORDER BY watched_at_secs ASC",
            )
            .map_err(map_sql_err)?;
        let rows = stmt
            .query_map(
                params![
                    kind_num(key.title_id.kind),
                    key.title_id.tmdb_id as i64,
                    i64::from(key.season),
                    i64::from(key.number)
                ],
                |r| r.get::<_, String>(0),
            )
            .map_err(map_sql_err)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(decode_json(&row.map_err(map_sql_err)?)?);
        }
        Ok(out)
    }

    async fn put_watched_episode(&self, watched: WatchedEpisode) -> StoreResult<()> {
        let json = encode_json(&watched)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO watched_episodes (kind_num, tmdb_id, season, number, watched_at_secs, json_data) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                kind_num(watched.title_id.kind),
                watched.title_id.tmdb_id as i64,
                i64::from(watched.season),
                i64::from(watched.number),
                watched.watched_at.timestamp(),
                json
            ],
        )
        .map_err(map_sql_err)?;
        Ok(())
    }

    async fn list_watched_episodes(
        &self,
        title_id: Option<TitleId>,
    ) -> StoreResult<Vec<WatchedEpisode>> {
        let conn = self.lock_conn()?;
        let mut out = Vec::new();
        if let Some(tid) = title_id {
            let mut stmt = conn
                .prepare(
                    "SELECT json_data FROM watched_episodes WHERE kind_num = ?1 AND tmdb_id = ?2 ORDER BY season ASC, number ASC, watched_at_secs ASC",
                )
                .map_err(map_sql_err)?;
            let rows = stmt
                .query_map(params![kind_num(tid.kind), tid.tmdb_id as i64], |r| {
                    r.get::<_, String>(0)
                })
                .map_err(map_sql_err)?;
            for row in rows {
                out.push(decode_json(&row.map_err(map_sql_err)?)?);
            }
        } else {
            let mut stmt = conn
                .prepare(
                    "SELECT json_data FROM watched_episodes ORDER BY kind_num ASC, tmdb_id ASC, season ASC, number ASC, watched_at_secs ASC",
                )
                .map_err(map_sql_err)?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(map_sql_err)?;
            for row in rows {
                out.push(decode_json(&row.map_err(map_sql_err)?)?);
            }
        }
        Ok(out)
    }

    async fn delete_watched_episode(
        &self,
        key: EpisodeKey,
        watched_at: DateTime<Utc>,
    ) -> StoreResult<bool> {
        let conn = self.lock_conn()?;
        let n = conn
            .execute(
                "DELETE FROM watched_episodes WHERE kind_num = ?1 AND tmdb_id = ?2 AND season = ?3 AND number = ?4 AND watched_at_secs = ?5",
                params![
                    kind_num(key.title_id.kind),
                    key.title_id.tmdb_id as i64,
                    i64::from(key.season),
                    i64::from(key.number),
                    watched_at.timestamp()
                ],
            )
            .map_err(map_sql_err)?;
        Ok(n > 0)
    }

    async fn delete_watched_episodes_for_episode(
        &self,
        key: EpisodeKey,
    ) -> StoreResult<Vec<WatchedEpisode>> {
        let existing = self.get_watched_episodes(key).await?;
        let conn = self.lock_conn()?;
        conn.execute(
            "DELETE FROM watched_episodes WHERE kind_num = ?1 AND tmdb_id = ?2 AND season = ?3 AND number = ?4",
            params![
                kind_num(key.title_id.kind),
                key.title_id.tmdb_id as i64,
                i64::from(key.season),
                i64::from(key.number)
            ],
        )
        .map_err(map_sql_err)?;
        Ok(existing)
    }

    async fn get_episode_feedback(&self, key: EpisodeKey) -> StoreResult<Option<EpisodeFeedback>> {
        let conn = self.lock_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT json_data FROM episode_feedback WHERE kind_num = ?1 AND tmdb_id = ?2 AND season = ?3 AND number = ?4",
                params![
                    kind_num(key.title_id.kind),
                    key.title_id.tmdb_id as i64,
                    i64::from(key.season),
                    i64::from(key.number)
                ],
                |row| row.get(0),
            )
            .optional()
            .map_err(map_sql_err)?;
        raw.as_deref().map(decode_json).transpose()
    }

    async fn put_episode_feedback(&self, feedback: EpisodeFeedback) -> StoreResult<()> {
        let json = encode_json(&feedback)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO episode_feedback (kind_num, tmdb_id, season, number, json_data) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                kind_num(feedback.title_id.kind),
                feedback.title_id.tmdb_id as i64,
                i64::from(feedback.season),
                i64::from(feedback.number),
                json
            ],
        )
        .map_err(map_sql_err)?;
        Ok(())
    }

    async fn list_episode_feedback(
        &self,
        title_id: Option<TitleId>,
    ) -> StoreResult<Vec<EpisodeFeedback>> {
        let conn = self.lock_conn()?;
        let mut out = Vec::new();
        if let Some(tid) = title_id {
            let mut stmt = conn
                .prepare(
                    "SELECT json_data FROM episode_feedback WHERE kind_num = ?1 AND tmdb_id = ?2 ORDER BY season ASC, number ASC",
                )
                .map_err(map_sql_err)?;
            let rows = stmt
                .query_map(params![kind_num(tid.kind), tid.tmdb_id as i64], |r| {
                    r.get::<_, String>(0)
                })
                .map_err(map_sql_err)?;
            for row in rows {
                out.push(decode_json(&row.map_err(map_sql_err)?)?);
            }
        } else {
            let mut stmt = conn
                .prepare(
                    "SELECT json_data FROM episode_feedback ORDER BY kind_num ASC, tmdb_id ASC, season ASC, number ASC",
                )
                .map_err(map_sql_err)?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(map_sql_err)?;
            for row in rows {
                out.push(decode_json(&row.map_err(map_sql_err)?)?);
            }
        }
        Ok(out)
    }

    async fn delete_episode_feedback(&self, key: EpisodeKey) -> StoreResult<bool> {
        let conn = self.lock_conn()?;
        let n = conn
            .execute(
                "DELETE FROM episode_feedback WHERE kind_num = ?1 AND tmdb_id = ?2 AND season = ?3 AND number = ?4",
                params![
                    kind_num(key.title_id.kind),
                    key.title_id.tmdb_id as i64,
                    i64::from(key.season),
                    i64::from(key.number)
                ],
            )
            .map_err(map_sql_err)?;
        Ok(n > 0)
    }

    async fn get_season_feedback(&self, key: SeasonKey) -> StoreResult<Option<SeasonFeedback>> {
        let conn = self.lock_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT json_data FROM season_feedback WHERE kind_num = ?1 AND tmdb_id = ?2 AND season = ?3",
                params![
                    kind_num(key.title_id.kind),
                    key.title_id.tmdb_id as i64,
                    i64::from(key.season)
                ],
                |row| row.get(0),
            )
            .optional()
            .map_err(map_sql_err)?;
        raw.as_deref().map(decode_json).transpose()
    }

    async fn put_season_feedback(&self, feedback: SeasonFeedback) -> StoreResult<()> {
        let json = encode_json(&feedback)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO season_feedback (kind_num, tmdb_id, season, json_data) VALUES (?1, ?2, ?3, ?4)",
            params![
                kind_num(feedback.title_id.kind),
                feedback.title_id.tmdb_id as i64,
                i64::from(feedback.season),
                json
            ],
        )
        .map_err(map_sql_err)?;
        Ok(())
    }

    async fn list_season_feedback(
        &self,
        title_id: Option<TitleId>,
    ) -> StoreResult<Vec<SeasonFeedback>> {
        let conn = self.lock_conn()?;
        let mut out = Vec::new();
        if let Some(tid) = title_id {
            let mut stmt = conn
                .prepare(
                    "SELECT json_data FROM season_feedback WHERE kind_num = ?1 AND tmdb_id = ?2 ORDER BY season ASC",
                )
                .map_err(map_sql_err)?;
            let rows = stmt
                .query_map(params![kind_num(tid.kind), tid.tmdb_id as i64], |r| {
                    r.get::<_, String>(0)
                })
                .map_err(map_sql_err)?;
            for row in rows {
                out.push(decode_json(&row.map_err(map_sql_err)?)?);
            }
        } else {
            let mut stmt = conn
                .prepare(
                    "SELECT json_data FROM season_feedback ORDER BY kind_num ASC, tmdb_id ASC, season ASC",
                )
                .map_err(map_sql_err)?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(map_sql_err)?;
            for row in rows {
                out.push(decode_json(&row.map_err(map_sql_err)?)?);
            }
        }
        Ok(out)
    }

    async fn delete_season_feedback(&self, key: SeasonKey) -> StoreResult<bool> {
        let conn = self.lock_conn()?;
        let n = conn
            .execute(
                "DELETE FROM season_feedback WHERE kind_num = ?1 AND tmdb_id = ?2 AND season = ?3",
                params![
                    kind_num(key.title_id.kind),
                    key.title_id.tmdb_id as i64,
                    i64::from(key.season)
                ],
            )
            .map_err(map_sql_err)?;
        Ok(n > 0)
    }

    async fn get_custom_list(&self, id: &str) -> StoreResult<Option<CustomList>> {
        let conn = self.lock_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT json_data FROM custom_lists WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(map_sql_err)?;
        raw.as_deref().map(decode_json).transpose()
    }

    async fn put_custom_list(&self, list: CustomList) -> StoreResult<()> {
        let json = encode_json(&list)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO custom_lists (id, created_at_ms, json_data) VALUES (?1, ?2, ?3)",
            params![list.id, list.created_at.timestamp_millis(), json],
        )
        .map_err(map_sql_err)?;
        Ok(())
    }

    async fn list_custom_lists(&self) -> StoreResult<Vec<CustomList>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT json_data FROM custom_lists ORDER BY created_at_ms ASC, id ASC")
            .map_err(map_sql_err)?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(map_sql_err)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(decode_json(&row.map_err(map_sql_err)?)?);
        }
        Ok(out)
    }

    async fn delete_custom_list(&self, id: &str) -> StoreResult<bool> {
        let conn = self.lock_conn()?;
        let n = conn
            .execute("DELETE FROM custom_lists WHERE id = ?1", params![id])
            .map_err(map_sql_err)?;
        Ok(n > 0)
    }

    async fn get_settings(&self) -> StoreResult<Settings> {
        let conn = self.lock_conn()?;
        let raw: Option<String> = conn
            .query_row("SELECT json_data FROM settings WHERE id = 1", [], |row| {
                row.get(0)
            })
            .optional()
            .map_err(map_sql_err)?;
        match raw {
            Some(text) => decode_json(&text),
            None => Ok(Settings::default()),
        }
    }

    async fn put_settings(&self, settings: Settings) -> StoreResult<()> {
        let json = encode_json(&settings)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO settings (id, json_data) VALUES (1, ?1)",
            params![json],
        )
        .map_err(map_sql_err)?;
        Ok(())
    }

    async fn delete_settings(&self) -> StoreResult<()> {
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM settings WHERE id = 1", [])
            .map_err(map_sql_err)?;
        Ok(())
    }

    async fn clear_all(&self) -> StoreResult<()> {
        let conn = self.lock_conn()?;
        conn.execute_batch(
            "DELETE FROM titles;
             DELETE FROM episodes;
             DELETE FROM tracked_titles;
             DELETE FROM watched_episodes;
             DELETE FROM episode_feedback;
             DELETE FROM season_feedback;
             DELETE FROM custom_lists;
             DELETE FROM settings;",
        )
        .map_err(map_sql_err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use futures_executor::block_on;

    use cue_core::TitleStatus;
    use cue_core::store::contract;

    use super::*;

    #[test]
    fn sqlite_store_passes_full_cue_core_contract_suite() {
        block_on(contract::run_all(|| async {
            SqliteStore::open_in_memory().expect("open in-memory sqlite")
        }));
    }

    #[test]
    fn sqlite_file_persists_offline_across_reopen() {
        block_on(async {
            let db_path =
                std::env::temp_dir().join(format!("cue_sqlite_test_{}.db", std::process::id()));
            let _ = std::fs::remove_file(&db_path);

            {
                let store = SqliteStore::open(&db_path).expect("open temp sqlite");
                store
                    .put_title(Title {
                        tmdb_id: 95396,
                        kind: TitleKind::Tv,
                        name: "Severance".to_string(),
                        poster_path: None,
                        status: TitleStatus::ReturningSeries,
                        first_air_date: NaiveDate::from_ymd_opt(2022, 2, 18),
                        tint: None,
                        details: Default::default(),
                    })
                    .await
                    .unwrap();
                store
                    .put_tracked_title(TrackedTitle {
                        title_id: TitleId::tv(95396),
                        state: cue_core::TrackingState::Watching,
                        added_at: DateTime::from_timestamp(1_750_000_000, 0).unwrap(),
                        rating: Some(5),
                        note: Some("Offline test".to_string()),
                    })
                    .await
                    .unwrap();
            }

            {
                let reopened = SqliteStore::open(&db_path).expect("reopen temp sqlite");
                let loaded = reopened
                    .get_tracked_title(TitleId::tv(95396))
                    .await
                    .unwrap()
                    .expect("tracked persists");
                assert_eq!(loaded.rating, Some(5));
                assert_eq!(loaded.note.as_deref(), Some("Offline test"));
            }

            let _ = std::fs::remove_file(&db_path);
        });
    }
}
