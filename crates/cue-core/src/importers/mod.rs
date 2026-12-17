//! External watch-history importers (`TV Time`, `Trakt`, `Letterboxd`, `Generic CSV`)
//! with detection, non-destructive dry-run reports, and explicit conflict handling.

pub mod csv_util;
pub mod generic_csv;
pub mod letterboxd;
pub mod resolver;
pub mod trakt;
pub mod tvtime;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::model::{Title, TitleId, TitleKind, TrackedTitle, TrackingState, WatchedEpisode};
use crate::store::{Store, StoreResult};

pub use generic_csv::GenericCsvImporter;
pub use letterboxd::LetterboxdImporter;
pub use resolver::{
    ExternalIdSource, ExternalLookupKey, MAX_RESOLVE_BATCH_SIZE, RESOLVE_BATCH_SPACING_MS,
    ResolvePlan, TitleMatchOutcome, evaluate_title_year_candidates, match_against_local_store,
    normalize_title_for_match, plan_resolution,
};
pub use trakt::TraktImporter;
pub use tvtime::TvTimeImporter;

/// External IDs extracted from an imported file before resolving to Cue's TMDB [`TitleId`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ExternalIds {
    #[serde(default)]
    pub tmdb_id: Option<u64>,
    #[serde(default)]
    pub imdb_id: Option<String>,
    #[serde(default)]
    pub tvdb_id: Option<u64>,
}

impl ExternalIds {
    /// Returns `true` when no external database identifiers are present.
    pub fn is_empty(&self) -> bool {
        self.tmdb_id.is_none() && self.imdb_id.is_none() && self.tvdb_id.is_none()
    }
}

/// Single watched episode or movie entry parsed from an external source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedWatch {
    pub season: u32,
    pub episode: u32,
    pub watched_at: DateTime<Utc>,
}

/// Normalized per-title record returned by an [`Importer`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedTitleRecord {
    pub source_key: String,
    #[serde(default)]
    pub kind: Option<TitleKind>,
    pub title: String,
    #[serde(default)]
    pub year: Option<u16>,
    #[serde(default)]
    pub external_ids: ExternalIds,
    #[serde(default)]
    pub status: Option<TrackingState>,
    #[serde(default)]
    pub rating: Option<u8>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub watched: Vec<ImportedWatch>,
    #[serde(default)]
    pub added_at: Option<DateTime<Utc>>,
}

/// Malformed or unsupported source row skipped while parsing an import file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedSourceRow {
    #[serde(default)]
    pub line: Option<usize>,
    pub raw_label: String,
    pub reason: String,
}

/// Output produced by [`Importer::parse`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedImportBatch {
    pub source_id: String,
    pub source_name: String,
    pub records: Vec<ImportedTitleRecord>,
    pub skipped_rows: Vec<SkippedSourceRow>,
}

/// Borrowed file input passed to [`Importer::detect`] and [`Importer::parse`].
#[derive(Debug, Clone, Copy)]
pub struct ImportInput<'a> {
    pub filename: &'a str,
    pub content: &'a str,
}

/// Errors produced when detecting or parsing an import file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImporterError {
    UnsupportedFormat,
    ParseError {
        line: Option<usize>,
        message: String,
    },
}

impl fmt::Display for ImporterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedFormat => write!(
                f,
                "Could not recognize the file format. Try a TV Time, Trakt, Letterboxd, or CSV export."
            ),
            Self::ParseError {
                line: Some(line),
                message,
            } => write!(f, "Could not read line {line}: {message}"),
            Self::ParseError {
                line: None,
                message,
            } => write!(f, "Could not read file: {message}"),
        }
    }
}

impl std::error::Error for ImporterError {}

/// Common interface implemented by every third-party watch-history importer.
pub trait Importer {
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn detect(&self, input: &ImportInput<'_>) -> bool;
    fn parse(&self, input: &ImportInput<'_>) -> Result<ParsedImportBatch, ImporterError>;
}

/// Explicit user choice controlling how conflicting status/rating/note fields are handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    /// Default: never overwrite existing local fields.
    #[default]
    KeepExisting,
    /// Overwrite existing status, rating, or note when the user explicitly opts in.
    OverwriteExisting,
}

/// How an imported record was mapped to a Cue [`Title`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchSource {
    TmdbId,
    ImdbId,
    TvdbId,
    TitleYear,
    ExistingStore,
    ManualPick,
}

/// Resolved Cue catalog [`Title`] paired with provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedTitleMatch {
    pub title: Title,
    pub matched_via: MatchSource,
}

/// Dry-run / apply entry for a successfully matched title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchedImportItem {
    pub source_key: String,
    pub source_title: String,
    pub resolved: ResolvedTitleMatch,
    pub new_watches: usize,
    pub skipped_watches: usize,
    pub status_to_apply: Option<TrackingState>,
    pub has_conflict: bool,
}

/// Title from the import file that could not be matched automatically yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnmatchedImportItem {
    pub source_key: String,
    pub source_title: String,
    pub year: Option<u16>,
    pub kind: Option<TitleKind>,
    pub external_ids: ExternalIds,
    pub watch_count: usize,
    pub reason: String,
    #[serde(default)]
    pub candidates: Vec<Title>,
}

/// Field-level difference against existing user-owned [`TrackedTitle`] state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportConflict {
    pub source_key: String,
    pub title_id: TitleId,
    pub title_name: String,
    pub field: String,
    pub existing_value: String,
    pub incoming_value: String,
}

/// Complete dry-run or applied report summarizing every row state without mutating silently.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ExternalImportReport {
    pub source_id: String,
    pub source_name: String,
    pub matched: Vec<MatchedImportItem>,
    pub unmatched: Vec<UnmatchedImportItem>,
    pub skipped: Vec<SkippedSourceRow>,
    pub conflicts: Vec<ImportConflict>,
    pub watches_to_add: usize,
    pub watches_skipped_existing: usize,
}

impl ExternalImportReport {
    /// Total number of unmatched titles plus skipped source rows.
    pub fn failure_count(&self) -> usize {
        self.unmatched.len() + self.skipped.len()
    }

    /// Formats a plain-text report listing unmatched titles, conflicts, and skipped rows.
    pub fn to_failure_report_text(&self) -> String {
        let mut lines = vec![
            format!("Cue Import Report — {}", self.source_name),
            format!(
                "Matched: {} | Unmatched: {} | Skipped rows: {} | Conflicts: {}",
                self.matched.len(),
                self.unmatched.len(),
                self.skipped.len(),
                self.conflicts.len()
            ),
            String::new(),
        ];

        if !self.unmatched.is_empty() {
            lines.push("=== Unmatched Titles ===".to_string());
            for item in &self.unmatched {
                let year_part = item.year.map(|y| format!(" ({y})")).unwrap_or_default();
                let mut ids = Vec::new();
                if let Some(tmdb) = item.external_ids.tmdb_id {
                    ids.push(format!("tmdb:{tmdb}"));
                }
                if let Some(ref imdb) = item.external_ids.imdb_id {
                    ids.push(format!("imdb:{imdb}"));
                }
                if let Some(tvdb) = item.external_ids.tvdb_id {
                    ids.push(format!("tvdb:{tvdb}"));
                }
                let id_part = if ids.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", ids.join(", "))
                };
                lines.push(format!(
                    "- {}{}{} ({} watches): {}",
                    item.source_title, year_part, id_part, item.watch_count, item.reason
                ));
            }
            lines.push(String::new());
        }

        if !self.skipped.is_empty() {
            lines.push("=== Skipped Rows ===".to_string());
            for row in &self.skipped {
                let line_part = row.line.map(|l| format!("Line {l}: ")).unwrap_or_default();
                lines.push(format!("- {line_part}{} — {}", row.raw_label, row.reason));
            }
            lines.push(String::new());
        }

        if !self.conflicts.is_empty() {
            lines.push("=== Field Conflicts ===".to_string());
            for c in &self.conflicts {
                lines.push(format!(
                    "- {} ({}) — {}: existing={} vs incoming={}",
                    c.title_name, c.source_key, c.field, c.existing_value, c.incoming_value
                ));
            }
        }

        lines.join("\n")
    }

    /// Formats a JSON failure report for debugging or external scripting.
    pub fn to_failure_report_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}

/// Returns built-in importers ordered from most specific format signature to generic fallback.
pub fn builtin_importers() -> Vec<Box<dyn Importer>> {
    vec![
        Box::new(TvTimeImporter),
        Box::new(TraktImporter),
        Box::new(LetterboxdImporter),
        Box::new(GenericCsvImporter),
    ]
}

/// Detects the matching importer for `input` and parses it into a [`ParsedImportBatch`].
pub fn parse_with_auto_detect(input: &ImportInput<'_>) -> Result<ParsedImportBatch, ImporterError> {
    for importer in builtin_importers() {
        if importer.detect(input) {
            return importer.parse(input);
        }
    }
    Err(ImporterError::UnsupportedFormat)
}

fn default_status_for_record(rec: &ImportedTitleRecord, kind: TitleKind) -> TrackingState {
    if let Some(status) = rec.status {
        return status;
    }
    if !rec.watched.is_empty() {
        return match kind {
            TitleKind::Movie => TrackingState::Completed,
            TitleKind::Tv => TrackingState::Watching,
        };
    }
    TrackingState::Planned
}

fn format_state(s: TrackingState) -> &'static str {
    match s {
        TrackingState::Watching => "Watching",
        TrackingState::Planned => "Planned",
        TrackingState::Completed => "Done",
        TrackingState::Paused => "Paused",
        TrackingState::Dropped => "Dropped",
    }
}

/// Simulates applying `batch` against `store` using `resolutions` without mutating `store`.
pub async fn dry_run_import<S: Store>(
    store: &S,
    batch: &ParsedImportBatch,
    resolutions: &BTreeMap<String, ResolvedTitleMatch>,
    review_candidates: &BTreeMap<String, Vec<Title>>,
    failure_reasons: &BTreeMap<String, String>,
    policy: ConflictPolicy,
) -> StoreResult<ExternalImportReport> {
    let existing_titles: BTreeMap<TitleId, Title> = store
        .list_titles()
        .await?
        .into_iter()
        .map(|t| (t.id(), t))
        .collect();
    let existing_tracked: BTreeMap<TitleId, TrackedTitle> = store
        .list_tracked_titles()
        .await?
        .into_iter()
        .map(|t| (t.title_id, t))
        .collect();
    let existing_watched_keys: BTreeSet<(TitleId, u32, u32, i64)> = store
        .list_watched_episodes(None)
        .await?
        .into_iter()
        .map(|w| (w.title_id, w.season, w.number, w.watched_at.timestamp()))
        .collect();

    let mut report = ExternalImportReport {
        source_id: batch.source_id.clone(),
        source_name: batch.source_name.clone(),
        skipped: batch.skipped_rows.clone(),
        ..Default::default()
    };

    for rec in &batch.records {
        let resolved_opt = resolutions
            .get(&rec.source_key)
            .cloned()
            .or_else(|| match_against_local_store(rec, &existing_titles));

        let Some(resolved) = resolved_opt else {
            let candidates = review_candidates
                .get(&rec.source_key)
                .cloned()
                .unwrap_or_default();
            let reason = failure_reasons
                .get(&rec.source_key)
                .cloned()
                .unwrap_or_else(|| {
                    if !candidates.is_empty() {
                        "Multiple possible matches found; pick the right title to import."
                            .to_string()
                    } else {
                        "Not yet matched to a TMDB catalog entry.".to_string()
                    }
                });
            report.unmatched.push(UnmatchedImportItem {
                source_key: rec.source_key.clone(),
                source_title: rec.title.clone(),
                year: rec.year,
                kind: rec.kind,
                external_ids: rec.external_ids.clone(),
                watch_count: rec.watched.len(),
                reason,
                candidates,
            });
            continue;
        };

        let title_id = resolved.title.id();
        let mut new_watches = 0usize;
        let mut skipped_watches = 0usize;
        let mut batch_seen = BTreeSet::new();

        for w in &rec.watched {
            let key = (
                title_id,
                if title_id.kind == TitleKind::Movie {
                    0
                } else {
                    w.season
                },
                if title_id.kind == TitleKind::Movie {
                    0
                } else {
                    w.episode
                },
                w.watched_at.timestamp(),
            );
            if existing_watched_keys.contains(&key) || !batch_seen.insert(key) {
                skipped_watches += 1;
            } else {
                new_watches += 1;
            }
        }

        let desired_status = default_status_for_record(rec, title_id.kind);
        let mut has_conflict = false;
        let status_to_apply = if let Some(prev) = existing_tracked.get(&title_id) {
            if let Some(incoming_state) = rec.status
                && incoming_state != prev.state
            {
                has_conflict = true;
                report.conflicts.push(ImportConflict {
                    source_key: rec.source_key.clone(),
                    title_id,
                    title_name: resolved.title.name.clone(),
                    field: "status".to_string(),
                    existing_value: format_state(prev.state).to_string(),
                    incoming_value: format_state(incoming_state).to_string(),
                });
            }
            if let (Some(existing_r), Some(incoming_r)) = (prev.rating, rec.rating)
                && existing_r != incoming_r
            {
                has_conflict = true;
                report.conflicts.push(ImportConflict {
                    source_key: rec.source_key.clone(),
                    title_id,
                    title_name: resolved.title.name.clone(),
                    field: "rating".to_string(),
                    existing_value: format!("{existing_r}/5"),
                    incoming_value: format!("{incoming_r}/5"),
                });
            }
            if let (Some(existing_n), Some(incoming_n)) =
                (prev.note.as_deref(), rec.note.as_deref())
                && existing_n.trim() != incoming_n.trim()
            {
                has_conflict = true;
                report.conflicts.push(ImportConflict {
                    source_key: rec.source_key.clone(),
                    title_id,
                    title_name: resolved.title.name.clone(),
                    field: "note".to_string(),
                    existing_value: existing_n.to_string(),
                    incoming_value: incoming_n.to_string(),
                });
            }
            if policy == ConflictPolicy::OverwriteExisting {
                rec.status
            } else {
                None
            }
        } else {
            Some(desired_status)
        };

        report.watches_to_add += new_watches;
        report.watches_skipped_existing += skipped_watches;
        report.matched.push(MatchedImportItem {
            source_key: rec.source_key.clone(),
            source_title: rec.title.clone(),
            resolved,
            new_watches,
            skipped_watches,
            status_to_apply,
            has_conflict,
        });
    }

    Ok(report)
}

/// Applies matched titles and watch history into `store` respecting `policy`.
///
/// Existing local `TrackedTitle` fields (`state`, `rating`, `note`) are never overwritten when
/// `policy == ConflictPolicy::KeepExisting`.
pub async fn apply_external_import<S: Store>(
    store: &S,
    batch: &ParsedImportBatch,
    resolutions: &BTreeMap<String, ResolvedTitleMatch>,
    policy: ConflictPolicy,
    now: DateTime<Utc>,
) -> StoreResult<ExternalImportReport> {
    let empty_candidates = BTreeMap::new();
    let empty_reasons = BTreeMap::new();
    let report = dry_run_import(
        store,
        batch,
        resolutions,
        &empty_candidates,
        &empty_reasons,
        policy,
    )
    .await?;

    let existing_titles: BTreeMap<TitleId, Title> = store
        .list_titles()
        .await?
        .into_iter()
        .map(|t| (t.id(), t))
        .collect();
    let existing_tracked: BTreeMap<TitleId, TrackedTitle> = store
        .list_tracked_titles()
        .await?
        .into_iter()
        .map(|t| (t.title_id, t))
        .collect();

    let by_key: BTreeMap<&str, &ImportedTitleRecord> = batch
        .records
        .iter()
        .map(|r| (r.source_key.as_str(), r))
        .collect();

    for item in &report.matched {
        let Some(rec) = by_key.get(item.source_key.as_str()).copied() else {
            continue;
        };
        let title_id = item.resolved.title.id();

        if !existing_titles.contains_key(&title_id) {
            store.put_title(item.resolved.title.clone()).await?;
        }

        if let Some(mut existing) = existing_tracked.get(&title_id).cloned() {
            if policy == ConflictPolicy::OverwriteExisting {
                if let Some(incoming_state) = rec.status {
                    existing.state = incoming_state;
                }
                if let Some(incoming_r) = rec.rating {
                    existing.rating = Some(incoming_r);
                }
                if let Some(ref incoming_n) = rec.note {
                    existing.note = Some(incoming_n.clone());
                }
            } else {
                // Only fill missing local rating/note without overwriting existing values.
                if existing.rating.is_none() {
                    existing.rating = rec.rating;
                }
                if existing.note.is_none() {
                    existing.note = rec.note.clone();
                }
            }
            store.put_tracked_title(existing).await?;
        } else {
            let tracked = TrackedTitle {
                title_id,
                state: default_status_for_record(rec, title_id.kind),
                added_at: rec.added_at.unwrap_or(now),
                rating: rec.rating,
                note: rec.note.clone(),
            };
            store.put_tracked_title(tracked).await?;
        }

        for w in &rec.watched {
            let entry = if title_id.kind == TitleKind::Movie {
                WatchedEpisode::movie(title_id, w.watched_at)
            } else {
                WatchedEpisode::episode(title_id, w.season, w.episode, w.watched_at)
            };
            store.put_watched_episode(entry).await?;
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use futures_executor::block_on;

    use crate::model::{TitleDetails, TitleStatus};
    use crate::store::MemoryStore;

    use super::*;

    struct FakeImporter;

    impl Importer for FakeImporter {
        fn id(&self) -> &'static str {
            "fake"
        }

        fn display_name(&self) -> &'static str {
            "Fake Source"
        }

        fn detect(&self, input: &ImportInput<'_>) -> bool {
            input.content.starts_with("FAKE:")
        }

        fn parse(&self, input: &ImportInput<'_>) -> Result<ParsedImportBatch, ImporterError> {
            if !self.detect(input) {
                return Err(ImporterError::UnsupportedFormat);
            }
            let ts1 = DateTime::from_timestamp(1_700_000_100, 0).expect("ts");
            Ok(ParsedImportBatch {
                source_id: self.id().to_string(),
                source_name: self.display_name().to_string(),
                records: vec![
                    ImportedTitleRecord {
                        source_key: "fake:1".to_string(),
                        kind: Some(TitleKind::Tv),
                        title: "Existing Conflicting Show".to_string(),
                        year: Some(2022),
                        external_ids: ExternalIds {
                            tmdb_id: Some(95396),
                            imdb_id: None,
                            tvdb_id: None,
                        },
                        status: Some(TrackingState::Completed),
                        rating: Some(2),
                        note: Some("Incoming note".to_string()),
                        watched: vec![ImportedWatch {
                            season: 1,
                            episode: 2,
                            watched_at: ts1,
                        }],
                        added_at: Some(ts1),
                    },
                    ImportedTitleRecord {
                        source_key: "fake:2".to_string(),
                        kind: Some(TitleKind::Movie),
                        title: "Missing Film".to_string(),
                        year: Some(1999),
                        external_ids: ExternalIds::default(),
                        status: Some(TrackingState::Completed),
                        rating: None,
                        note: None,
                        watched: vec![],
                        added_at: None,
                    },
                ],
                skipped_rows: vec![SkippedSourceRow {
                    line: Some(4),
                    raw_label: "corrupt-row".to_string(),
                    reason: "Missing date".to_string(),
                }],
            })
        }
    }

    #[test]
    fn fake_importer_exercises_matched_unmatched_skipped_conflicts_and_safe_default() {
        block_on(async {
            let store = MemoryStore::new();
            let now = DateTime::from_timestamp(1_700_000_000, 0).expect("ts");
            let show = Title {
                tmdb_id: 95396,
                kind: TitleKind::Tv,
                name: "Existing Conflicting Show".to_string(),
                poster_path: None,
                status: TitleStatus::ReturningSeries,
                first_air_date: NaiveDate::from_ymd_opt(2022, 2, 18),
                tint: None,
                details: TitleDetails::default(),
            };
            store.put_title(show.clone()).await.unwrap();
            store
                .put_tracked_title(TrackedTitle {
                    title_id: show.id(),
                    state: TrackingState::Watching,
                    added_at: now,
                    rating: Some(5),
                    note: Some("Existing local note".to_string()),
                })
                .await
                .unwrap();

            let importer = FakeImporter;
            let input = ImportInput {
                filename: "fake.txt",
                content: "FAKE:payload",
            };
            assert!(importer.detect(&input));
            let batch = importer.parse(&input).expect("parse");

            let dry = dry_run_import(
                &store,
                &batch,
                &BTreeMap::new(),
                &BTreeMap::new(),
                &BTreeMap::new(),
                ConflictPolicy::KeepExisting,
            )
            .await
            .expect("dry run");

            assert_eq!(dry.matched.len(), 1);
            assert_eq!(dry.unmatched.len(), 1);
            assert_eq!(dry.skipped.len(), 1);
            assert_eq!(dry.conflicts.len(), 3); // status, rating, note
            assert_eq!(dry.watches_to_add, 1);

            // Dry run must NOT mutate store.
            assert!(store.list_watched_episodes(None).await.unwrap().is_empty());

            // Apply with KeepExisting: adds new watch, preserves status/rating/note.
            apply_external_import(
                &store,
                &batch,
                &BTreeMap::new(),
                ConflictPolicy::KeepExisting,
                now,
            )
            .await
            .expect("apply keep");
            let tracked = store.get_tracked_title(show.id()).await.unwrap().unwrap();
            assert_eq!(tracked.state, TrackingState::Watching);
            assert_eq!(tracked.rating, Some(5));
            assert_eq!(tracked.note.as_deref(), Some("Existing local note"));
            assert_eq!(store.list_watched_episodes(None).await.unwrap().len(), 1);

            // Apply with explicit OverwriteExisting: overwrites conflicting fields.
            apply_external_import(
                &store,
                &batch,
                &BTreeMap::new(),
                ConflictPolicy::OverwriteExisting,
                now,
            )
            .await
            .expect("apply overwrite");
            let tracked_after = store.get_tracked_title(show.id()).await.unwrap().unwrap();
            assert_eq!(tracked_after.state, TrackingState::Completed);
            assert_eq!(tracked_after.rating, Some(2));
            assert_eq!(tracked_after.note.as_deref(), Some("Incoming note"));
        });
    }
}
