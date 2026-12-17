//! Persistent browser session state for pausing and resuming multi-step imports across tab closes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use cue_core::{ConflictPolicy, ParsedImportBatch, ResolvedTitleMatch, Title};

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
const KEY_IMPORT_SESSION: &str = "cue_import_session_v1";

/// Current stage of an active or paused external import session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportPhase {
    Resolving,
    Paused,
    Review,
    Applying,
    Completed,
}

/// Serializable state saved to browser `localStorage` after each resolution batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportSessionState {
    pub filename: String,
    pub batch: ParsedImportBatch,
    #[serde(default)]
    pub resolutions: BTreeMap<String, ResolvedTitleMatch>,
    #[serde(default)]
    pub candidates: BTreeMap<String, Vec<Title>>,
    #[serde(default)]
    pub failure_reasons: BTreeMap<String, String>,
    pub next_index: usize,
    pub phase: ImportPhase,
    #[serde(default)]
    pub conflict_policy: ConflictPolicy,
    #[serde(default)]
    pub status_note: Option<String>,
}

impl ImportSessionState {
    /// Creates a fresh import session ready to start resolving at record `0`.
    pub fn new(filename: String, batch: ParsedImportBatch) -> Self {
        Self {
            filename,
            batch,
            resolutions: BTreeMap::new(),
            candidates: BTreeMap::new(),
            failure_reasons: BTreeMap::new(),
            next_index: 0,
            phase: ImportPhase::Resolving,
            conflict_policy: ConflictPolicy::KeepExisting,
            status_note: None,
        }
    }

    /// Total number of title records in this import file.
    pub fn total_records(&self) -> usize {
        self.batch.records.len()
    }

    /// Number of records processed by the resolver loop so far (clamped to total).
    pub fn processed_count(&self) -> usize {
        self.next_index.min(self.batch.records.len())
    }
}

/// Serializes an [`ImportSessionState`] to JSON for persistence.
pub fn serialize_import_session(session: &ImportSessionState) -> Result<String, serde_json::Error> {
    serde_json::to_string(session)
}

/// Deserializes a stored [`ImportSessionState`], converting interrupted `Resolving`/`Applying`
/// sessions into `Paused` so the user resumes cleanly after reopening a closed tab.
pub fn deserialize_import_session(raw: &str) -> Option<ImportSessionState> {
    let mut session: ImportSessionState = serde_json::from_str(raw).ok()?;
    if matches!(
        session.phase,
        ImportPhase::Resolving | ImportPhase::Applying
    ) {
        session.phase = ImportPhase::Paused;
        let done = session.processed_count();
        let total = session.total_records();
        session.status_note = Some(format!(
            "Previous import paused at {done} of {total} titles. Resume whenever you’re ready."
        ));
    }
    Some(session)
}

#[cfg(target_arch = "wasm32")]
fn session_ls_get() -> Option<String> {
    web_sys::window()?
        .local_storage()
        .ok()??
        .get_item(KEY_IMPORT_SESSION)
        .ok()?
}

#[cfg(not(target_arch = "wasm32"))]
fn session_ls_get() -> Option<String> {
    None
}

#[cfg(target_arch = "wasm32")]
fn session_ls_set(json: &str) {
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.set_item(KEY_IMPORT_SESSION, json);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn session_ls_set(_json: &str) {}

#[cfg(target_arch = "wasm32")]
fn session_ls_remove() {
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.remove_item(KEY_IMPORT_SESSION);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn session_ls_remove() {}

/// Loads any saved import session from browser `localStorage`.
pub fn load_import_session() -> Option<ImportSessionState> {
    let raw = session_ls_get()?;
    deserialize_import_session(&raw)
}

/// Saves an active or paused import session to browser `localStorage`.
pub fn save_import_session(session: &ImportSessionState) {
    if let Ok(json) = serialize_import_session(session) {
        session_ls_set(&json);
    }
}

/// Removes the stored import session from browser `localStorage`.
pub fn clear_import_session() {
    session_ls_remove();
}

/// Returns `true` when an active/paused import session is waiting in `localStorage`.
pub fn has_resumable_import_session() -> bool {
    load_import_session().is_some_and(|s| s.phase != ImportPhase::Completed)
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use cue_core::{
        ExternalIds, ImportedTitleRecord, MatchSource, TitleDetails, TitleKind, TitleStatus,
        TrackingState,
    };

    use super::*;

    fn mk_rec(idx: usize) -> ImportedTitleRecord {
        ImportedTitleRecord {
            source_key: format!("tvtime:tv:tvdb:{idx}"),
            kind: Some(TitleKind::Tv),
            title: format!("Show {idx}"),
            year: Some(2024),
            external_ids: ExternalIds {
                tmdb_id: None,
                imdb_id: None,
                tvdb_id: Some(idx as u64),
            },
            status: Some(TrackingState::Watching),
            rating: None,
            note: None,
            watched: Vec::new(),
            added_at: None,
        }
    }

    #[test]
    fn closing_tab_mid_import_persists_cursor_and_resumes_cleanly() {
        let batch = ParsedImportBatch {
            source_id: "tvtime".to_string(),
            source_name: "TV Time".to_string(),
            records: (1..=5).map(mk_rec).collect(),
            skipped_rows: Vec::new(),
        };

        let mut session = ImportSessionState::new("seen_episode.csv".to_string(), batch);
        session.next_index = 2;
        session.resolutions.insert(
            "tvtime:tv:tvdb:1".to_string(),
            ResolvedTitleMatch {
                title: Title {
                    tmdb_id: 1001,
                    kind: TitleKind::Tv,
                    name: "Show 1".to_string(),
                    poster_path: None,
                    status: TitleStatus::ReturningSeries,
                    first_air_date: NaiveDate::from_ymd_opt(2024, 1, 1),
                    tint: None,
                    details: TitleDetails::default(),
                },
                matched_via: MatchSource::TvdbId,
            },
        );
        session.conflict_policy = ConflictPolicy::OverwriteExisting;

        let saved_json = serialize_import_session(&session).expect("serialize session");
        let restored = deserialize_import_session(&saved_json).expect("restore session");

        assert_eq!(restored.phase, ImportPhase::Paused);
        assert_eq!(restored.next_index, 2);
        assert_eq!(restored.processed_count(), 2);
        assert_eq!(restored.total_records(), 5);
        assert_eq!(restored.resolutions.len(), 1);
        assert_eq!(restored.conflict_policy, ConflictPolicy::OverwriteExisting);
        assert!(
            restored
                .status_note
                .as_deref()
                .is_some_and(|n| n.contains("2 of 5"))
        );
    }
}
