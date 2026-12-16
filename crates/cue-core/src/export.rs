//! Versioned JSON (`cue-export` v1) and RFC-4180 CSV export/import.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::model::{
    CustomList, Episode, EpisodeFeedback, EpisodeKey, SeasonFeedback, SeasonKey, Settings, Title,
    TitleId, TitleKind, TrackedTitle, WatchedEpisode,
};
use crate::store::{Store, StoreError, StoreResult};

/// Identifier written into every JSON export envelope.
pub const CUE_EXPORT_FORMAT: &str = "cue-export";

/// Current schema version for [`CueExport`].
pub const CUE_EXPORT_VERSION: u32 = 1;

const CSV_HEADER: [&str; 6] = [
    "title",
    "kind",
    "tmdb_id",
    "season",
    "episode",
    "watched_at",
];

/// Errors produced while exporting, parsing, or importing Cue snapshots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// Underlying [`Store`] failure.
    Store(StoreError),
    /// Malformed JSON payload.
    InvalidJson(String),
    /// JSON `format` field does not match [`CUE_EXPORT_FORMAT`].
    InvalidFormat(String),
    /// JSON `version` field is not supported by this version of Cue.
    UnsupportedVersion(u32),
    /// Malformed CSV input at 1-based `line`.
    InvalidCsv { line: usize, message: String },
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(err) => write!(f, "{err}"),
            Self::InvalidJson(msg) => write!(f, "invalid export JSON: {msg}"),
            Self::InvalidFormat(found) => {
                write!(
                    f,
                    "invalid export format '{found}' (expected '{CUE_EXPORT_FORMAT}')"
                )
            }
            Self::UnsupportedVersion(ver) => {
                write!(f, "unsupported export version {ver}")
            }
            Self::InvalidCsv { line, message } => {
                write!(f, "invalid CSV at line {line}: {message}")
            }
        }
    }
}

impl std::error::Error for ExportError {}

impl From<StoreError> for ExportError {
    fn from(err: StoreError) -> Self {
        Self::Store(err)
    }
}

/// Complete versioned JSON snapshot of a user's Cue data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CueExport {
    pub format: String,
    pub version: u32,
    pub exported_at: DateTime<Utc>,
    #[serde(default)]
    pub titles: Vec<Title>,
    #[serde(default)]
    pub episodes: Vec<Episode>,
    #[serde(default)]
    pub tracked_titles: Vec<TrackedTitle>,
    #[serde(default)]
    pub watched_episodes: Vec<WatchedEpisode>,
    #[serde(default)]
    pub episode_feedback: Vec<EpisodeFeedback>,
    #[serde(default)]
    pub season_feedback: Vec<SeasonFeedback>,
    #[serde(default)]
    pub custom_lists: Vec<CustomList>,
    #[serde(default)]
    pub settings: Settings,
}

/// Strategy used when importing a [`CueExport`] into an existing [`Store`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportMode {
    /// Keep existing records and add only items not already present.
    MergeKeepExisting,
    /// Wipe existing data and restore the snapshot verbatim.
    Overwrite,
}

/// Summary of changes applied (or previewed) during an import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ImportReport {
    pub titles_added: usize,
    pub titles_skipped: usize,
    pub episodes_added: usize,
    pub episodes_skipped: usize,
    pub tracked_added: usize,
    pub tracked_skipped: usize,
    pub watched_added: usize,
    pub watched_skipped: usize,
    #[serde(default)]
    pub feedback_added: usize,
    #[serde(default)]
    pub feedback_skipped: usize,
    #[serde(default)]
    pub season_feedback_added: usize,
    #[serde(default)]
    pub season_feedback_skipped: usize,
    #[serde(default)]
    pub lists_added: usize,
    #[serde(default)]
    pub lists_skipped: usize,
    pub settings_updated: bool,
}

/// Single watch-history row represented in Cue's CSV export/import format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvWatchRow {
    pub title: String,
    pub kind: TitleKind,
    pub tmdb_id: u64,
    pub season: u32,
    pub episode: u32,
    pub watched_at: DateTime<Utc>,
}

/// Collects all data from `store` into a versioned [`CueExport`] snapshot.
pub async fn export_from_store<S: Store>(
    store: &S,
    exported_at: DateTime<Utc>,
) -> StoreResult<CueExport> {
    let titles = store.list_titles().await?;
    let tracked_titles = store.list_tracked_titles().await?;
    let watched_episodes = store.list_watched_episodes(None).await?;
    let episode_feedback = store.list_episode_feedback(None).await?;
    let season_feedback = store.list_season_feedback(None).await?;
    let custom_lists = store.list_custom_lists().await?;
    let settings = store.get_settings().await?;

    let mut title_ids: BTreeSet<TitleId> = titles.iter().map(Title::id).collect();
    title_ids.extend(tracked_titles.iter().map(|t| t.title_id));
    title_ids.extend(watched_episodes.iter().map(|w| w.title_id));
    title_ids.extend(episode_feedback.iter().map(|f| f.title_id));
    title_ids.extend(season_feedback.iter().map(|f| f.title_id));

    let mut episodes = Vec::new();
    for title_id in title_ids {
        episodes.extend(store.list_episodes(title_id).await?);
    }

    Ok(CueExport {
        format: CUE_EXPORT_FORMAT.to_string(),
        version: CUE_EXPORT_VERSION,
        exported_at,
        titles,
        episodes,
        tracked_titles,
        watched_episodes,
        episode_feedback,
        season_feedback,
        custom_lists,
        settings,
    })
}

/// Serializes a [`CueExport`] into pretty-printed JSON.
pub fn export_to_json(export: &CueExport) -> Result<String, ExportError> {
    serde_json::to_string_pretty(export).map_err(|err| ExportError::InvalidJson(err.to_string()))
}

/// Exports the full contents of `store` to pretty-printed `cue-export` v1 JSON.
pub async fn export_store_to_json<S: Store>(
    store: &S,
    exported_at: DateTime<Utc>,
) -> Result<String, ExportError> {
    let snapshot = export_from_store(store, exported_at).await?;
    export_to_json(&snapshot)
}

/// Parses and validates a `cue-export` v1 JSON string.
pub fn parse_export_json(input: &str) -> Result<CueExport, ExportError> {
    let export: CueExport =
        serde_json::from_str(input).map_err(|err| ExportError::InvalidJson(err.to_string()))?;
    if export.format != CUE_EXPORT_FORMAT {
        return Err(ExportError::InvalidFormat(export.format));
    }
    if export.version != CUE_EXPORT_VERSION {
        return Err(ExportError::UnsupportedVersion(export.version));
    }
    Ok(export)
}

async fn apply_import<S: Store>(
    store: &S,
    export: &CueExport,
    mode: ImportMode,
    dry_run: bool,
) -> StoreResult<ImportReport> {
    let mut report = ImportReport::default();

    if mode == ImportMode::Overwrite {
        if !dry_run {
            store.clear_all().await?;
        }
        let mut seen_titles = BTreeSet::new();
        for title in &export.titles {
            if seen_titles.insert(title.id()) {
                if !dry_run {
                    store.put_title(title.clone()).await?;
                }
                report.titles_added += 1;
            } else {
                report.titles_skipped += 1;
            }
        }

        let mut seen_episodes = BTreeSet::new();
        let mut batch = Vec::new();
        for ep in &export.episodes {
            if seen_episodes.insert(ep.key()) {
                batch.push(ep.clone());
                report.episodes_added += 1;
            } else {
                report.episodes_skipped += 1;
            }
        }
        if !dry_run && !batch.is_empty() {
            store.put_episodes(batch).await?;
        }

        let mut seen_tracked = BTreeSet::new();
        for tracked in &export.tracked_titles {
            if seen_tracked.insert(tracked.title_id) {
                if !dry_run {
                    store.put_tracked_title(tracked.clone()).await?;
                }
                report.tracked_added += 1;
            } else {
                report.tracked_skipped += 1;
            }
        }

        let mut seen_watched = BTreeSet::new();
        for watched in &export.watched_episodes {
            if seen_watched.insert((watched.episode_key(), watched.watched_at)) {
                if !dry_run {
                    store.put_watched_episode(watched.clone()).await?;
                }
                report.watched_added += 1;
            } else {
                report.watched_skipped += 1;
            }
        }

        let mut seen_feedback = BTreeSet::new();
        for fb in &export.episode_feedback {
            if seen_feedback.insert(fb.episode_key()) {
                if !dry_run {
                    store.put_episode_feedback(fb.clone()).await?;
                }
                report.feedback_added += 1;
            } else {
                report.feedback_skipped += 1;
            }
        }

        let mut seen_season_fb = BTreeSet::new();
        for sf in &export.season_feedback {
            if seen_season_fb.insert(sf.season_key()) {
                if !dry_run {
                    store.put_season_feedback(sf.clone()).await?;
                }
                report.season_feedback_added += 1;
            } else {
                report.season_feedback_skipped += 1;
            }
        }

        let mut seen_lists = BTreeSet::new();
        for list in &export.custom_lists {
            if seen_lists.insert(list.id.clone()) {
                if !dry_run {
                    store.put_custom_list(list.clone()).await?;
                }
                report.lists_added += 1;
            } else {
                report.lists_skipped += 1;
            }
        }

        if !dry_run {
            store.put_settings(export.settings.clone()).await?;
        }
        report.settings_updated = true;
        return Ok(report);
    }

    let mut existing_titles: BTreeSet<TitleId> = store
        .list_titles()
        .await?
        .into_iter()
        .map(|t| t.id())
        .collect();
    for title in &export.titles {
        if existing_titles.insert(title.id()) {
            if !dry_run {
                store.put_title(title.clone()).await?;
            }
            report.titles_added += 1;
        } else {
            report.titles_skipped += 1;
        }
    }

    let mut existing_episodes: BTreeSet<EpisodeKey> = BTreeSet::new();
    let mut all_title_ids: BTreeSet<TitleId> = existing_titles;
    all_title_ids.extend(export.episodes.iter().map(|e| e.title_id));
    for title_id in all_title_ids {
        for ep in store.list_episodes(title_id).await? {
            existing_episodes.insert(ep.key());
        }
    }
    let mut new_episodes = Vec::new();
    for ep in &export.episodes {
        if existing_episodes.insert(ep.key()) {
            new_episodes.push(ep.clone());
            report.episodes_added += 1;
        } else {
            report.episodes_skipped += 1;
        }
    }
    if !dry_run && !new_episodes.is_empty() {
        store.put_episodes(new_episodes).await?;
    }

    let mut existing_tracked: BTreeSet<TitleId> = store
        .list_tracked_titles()
        .await?
        .into_iter()
        .map(|t| t.title_id)
        .collect();
    for tracked in &export.tracked_titles {
        if existing_tracked.insert(tracked.title_id) {
            if !dry_run {
                store.put_tracked_title(tracked.clone()).await?;
            }
            report.tracked_added += 1;
        } else {
            report.tracked_skipped += 1;
        }
    }

    let mut existing_watched: BTreeSet<(EpisodeKey, DateTime<Utc>)> = store
        .list_watched_episodes(None)
        .await?
        .into_iter()
        .map(|w| (w.episode_key(), w.watched_at))
        .collect();
    for watched in &export.watched_episodes {
        if existing_watched.insert((watched.episode_key(), watched.watched_at)) {
            if !dry_run {
                store.put_watched_episode(watched.clone()).await?;
            }
            report.watched_added += 1;
        } else {
            report.watched_skipped += 1;
        }
    }

    let mut existing_feedback: BTreeSet<EpisodeKey> = store
        .list_episode_feedback(None)
        .await?
        .into_iter()
        .map(|f| f.episode_key())
        .collect();
    for fb in &export.episode_feedback {
        if existing_feedback.insert(fb.episode_key()) {
            if !dry_run {
                store.put_episode_feedback(fb.clone()).await?;
            }
            report.feedback_added += 1;
        } else {
            report.feedback_skipped += 1;
        }
    }

    let mut existing_season_fb: BTreeSet<SeasonKey> = store
        .list_season_feedback(None)
        .await?
        .into_iter()
        .map(|f| f.season_key())
        .collect();
    for sf in &export.season_feedback {
        if existing_season_fb.insert(sf.season_key()) {
            if !dry_run {
                store.put_season_feedback(sf.clone()).await?;
            }
            report.season_feedback_added += 1;
        } else {
            report.season_feedback_skipped += 1;
        }
    }

    let mut existing_lists: BTreeSet<String> = store
        .list_custom_lists()
        .await?
        .into_iter()
        .map(|l| l.id)
        .collect();
    for list in &export.custom_lists {
        if existing_lists.insert(list.id.clone()) {
            if !dry_run {
                store.put_custom_list(list.clone()).await?;
            }
            report.lists_added += 1;
        } else {
            report.lists_skipped += 1;
        }
    }

    let current_settings = store.get_settings().await?;
    if current_settings == Settings::default() && export.settings != current_settings {
        if !dry_run {
            store.put_settings(export.settings.clone()).await?;
        }
        report.settings_updated = true;
    }

    Ok(report)
}

/// Computes an [`ImportReport`] showing what [`import_into_store`] would add or skip without mutating `store`.
pub async fn preview_import<S: Store>(
    store: &S,
    export: &CueExport,
    mode: ImportMode,
) -> StoreResult<ImportReport> {
    apply_import(store, export, mode, true).await
}

/// Applies `export` to `store` using `mode` and returns an [`ImportReport`].
pub async fn import_into_store<S: Store>(
    store: &S,
    export: &CueExport,
    mode: ImportMode,
) -> StoreResult<ImportReport> {
    apply_import(store, export, mode, false).await
}

/// Parses a JSON snapshot and imports it into `store`.
pub async fn import_json_into_store<S: Store>(
    store: &S,
    json: &str,
    mode: ImportMode,
) -> Result<ImportReport, ExportError> {
    let export = parse_export_json(json)?;
    Ok(import_into_store(store, &export, mode).await?)
}

fn escape_csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        let mut out = String::with_capacity(value.len() + 2);
        out.push('"');
        for ch in value.chars() {
            if ch == '"' {
                out.push('"');
            }
            out.push(ch);
        }
        out.push('"');
        out
    } else {
        value.to_string()
    }
}

/// Formats watch history as RFC-4180 CSV with columns `title,kind,tmdb_id,season,episode,watched_at`.
pub fn export_to_csv(titles: &[Title], watched: &[WatchedEpisode]) -> String {
    let title_names: BTreeMap<TitleId, &str> =
        titles.iter().map(|t| (t.id(), t.name.as_str())).collect();

    let mut rows: Vec<&WatchedEpisode> = watched.iter().collect();
    rows.sort_by_key(|w| (w.watched_at, w.title_id, w.season, w.number));

    let mut out = String::from("title,kind,tmdb_id,season,episode,watched_at\n");
    for w in rows {
        let name = title_names.get(&w.title_id).copied().unwrap_or("");
        let kind = match w.title_id.kind {
            TitleKind::Tv => "tv",
            TitleKind::Movie => "movie",
        };
        out.push_str(&escape_csv_field(name));
        out.push(',');
        out.push_str(kind);
        out.push(',');
        out.push_str(&w.title_id.tmdb_id.to_string());
        out.push(',');
        out.push_str(&w.season.to_string());
        out.push(',');
        out.push_str(&w.number.to_string());
        out.push(',');
        out.push_str(&w.watched_at.to_rfc3339());
        out.push('\n');
    }
    out
}

/// Exports the watch history stored in `store` as RFC-4180 CSV.
pub async fn export_store_to_csv<S: Store>(store: &S) -> StoreResult<String> {
    let titles = store.list_titles().await?;
    let watched = store.list_watched_episodes(None).await?;
    Ok(export_to_csv(&titles, &watched))
}

fn parse_csv_records(input: &str) -> Result<Vec<(usize, Vec<String>)>, ExportError> {
    let stripped = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let mut records = Vec::new();
    let mut current_row: Vec<String> = Vec::new();
    let mut current_field = String::new();
    let mut in_quotes = false;
    let mut field_started = false;
    let mut just_closed_quote = false;
    let mut line_num = 1_usize;
    let mut row_start_line = 1_usize;

    let mut chars = stripped.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current_field.push('"');
                } else {
                    in_quotes = false;
                    just_closed_quote = true;
                }
            } else {
                if ch == '\n' {
                    line_num += 1;
                }
                current_field.push(ch);
            }
            continue;
        }

        if just_closed_quote {
            match ch {
                ',' => {
                    current_row.push(std::mem::take(&mut current_field));
                    field_started = false;
                    just_closed_quote = false;
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    current_row.push(std::mem::take(&mut current_field));
                    records.push((row_start_line, std::mem::take(&mut current_row)));
                    line_num += 1;
                    row_start_line = line_num;
                    field_started = false;
                    just_closed_quote = false;
                }
                '\n' => {
                    current_row.push(std::mem::take(&mut current_field));
                    records.push((row_start_line, std::mem::take(&mut current_row)));
                    line_num += 1;
                    row_start_line = line_num;
                    field_started = false;
                    just_closed_quote = false;
                }
                _ => {
                    return Err(ExportError::InvalidCsv {
                        line: line_num,
                        message: "unexpected character after closing quote".to_string(),
                    });
                }
            }
            continue;
        }

        match ch {
            '"' if !field_started => {
                in_quotes = true;
                field_started = true;
            }
            '"' => {
                return Err(ExportError::InvalidCsv {
                    line: line_num,
                    message: "unescaped quote inside unquoted field".to_string(),
                });
            }
            ',' => {
                current_row.push(std::mem::take(&mut current_field));
                field_started = false;
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                if field_started || !current_row.is_empty() {
                    current_row.push(std::mem::take(&mut current_field));
                    records.push((row_start_line, std::mem::take(&mut current_row)));
                }
                line_num += 1;
                row_start_line = line_num;
                field_started = false;
            }
            '\n' => {
                if field_started || !current_row.is_empty() {
                    current_row.push(std::mem::take(&mut current_field));
                    records.push((row_start_line, std::mem::take(&mut current_row)));
                }
                line_num += 1;
                row_start_line = line_num;
                field_started = false;
            }
            other => {
                field_started = true;
                current_field.push(other);
            }
        }
    }

    if in_quotes {
        return Err(ExportError::InvalidCsv {
            line: row_start_line,
            message: "unclosed quoted field".to_string(),
        });
    }

    if field_started || !current_row.is_empty() {
        current_row.push(current_field);
        records.push((row_start_line, current_row));
    }

    Ok(records)
}

/// Parses RFC-4180 CSV with header `title,kind,tmdb_id,season,episode,watched_at`.
pub fn parse_csv(input: &str) -> Result<Vec<CsvWatchRow>, ExportError> {
    let records = parse_csv_records(input)?;
    let Some((header_line, header)) = records.first() else {
        return Err(ExportError::InvalidCsv {
            line: 1,
            message: "CSV input is empty".to_string(),
        });
    };

    if header.len() != CSV_HEADER.len()
        || header
            .iter()
            .zip(CSV_HEADER.iter())
            .any(|(actual, expected)| actual.trim() != *expected)
    {
        return Err(ExportError::InvalidCsv {
            line: *header_line,
            message: format!("invalid header (expected '{}')", CSV_HEADER.join(",")),
        });
    }

    let mut rows = Vec::with_capacity(records.len().saturating_sub(1));
    for (line, cols) in records.into_iter().skip(1) {
        if cols.len() != CSV_HEADER.len() {
            return Err(ExportError::InvalidCsv {
                line,
                message: format!(
                    "expected {} columns, found {}",
                    CSV_HEADER.len(),
                    cols.len()
                ),
            });
        }

        let title = cols[0].clone();
        let kind = match cols[1].trim() {
            "tv" => TitleKind::Tv,
            "movie" => TitleKind::Movie,
            other => {
                return Err(ExportError::InvalidCsv {
                    line,
                    message: format!("invalid kind '{other}' (expected 'tv' or 'movie')"),
                });
            }
        };
        let tmdb_id: u64 = cols[2]
            .trim()
            .parse()
            .map_err(|_| ExportError::InvalidCsv {
                line,
                message: format!("invalid tmdb_id '{}'", cols[2].trim()),
            })?;
        let season: u32 = if kind == TitleKind::Movie && cols[3].trim().is_empty() {
            0
        } else {
            cols[3]
                .trim()
                .parse()
                .map_err(|_| ExportError::InvalidCsv {
                    line,
                    message: format!("invalid season '{}'", cols[3].trim()),
                })?
        };
        let episode: u32 = if kind == TitleKind::Movie && cols[4].trim().is_empty() {
            0
        } else {
            cols[4]
                .trim()
                .parse()
                .map_err(|_| ExportError::InvalidCsv {
                    line,
                    message: format!("invalid episode '{}'", cols[4].trim()),
                })?
        };
        let watched_at = DateTime::parse_from_rfc3339(cols[5].trim())
            .map(|dt| dt.with_timezone(&Utc))
            .map_err(|_| ExportError::InvalidCsv {
                line,
                message: format!("invalid RFC-3339 timestamp '{}'", cols[5].trim()),
            })?;

        rows.push(CsvWatchRow {
            title,
            kind,
            tmdb_id,
            season,
            episode,
            watched_at,
        });
    }

    Ok(rows)
}

/// Parses CSV watch history and inserts any watch records not already present in `store`,
/// returning the count of newly inserted records.
pub async fn import_csv_into_store<S: Store>(store: &S, csv: &str) -> Result<usize, ExportError> {
    let rows = parse_csv(csv)?;
    let mut existing: BTreeSet<(EpisodeKey, DateTime<Utc>)> = store
        .list_watched_episodes(None)
        .await?
        .into_iter()
        .map(|w| (w.episode_key(), w.watched_at))
        .collect();

    let mut added = 0_usize;
    for row in rows {
        let title_id = TitleId::new(row.kind, row.tmdb_id);
        let watched = match row.kind {
            TitleKind::Tv => {
                WatchedEpisode::episode(title_id, row.season, row.episode, row.watched_at)
            }
            TitleKind::Movie => WatchedEpisode::movie(title_id, row.watched_at),
        };
        if existing.insert((watched.episode_key(), watched.watched_at)) {
            store.put_watched_episode(watched).await?;
            added += 1;
        }
    }

    Ok(added)
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, NaiveDate, Utc};
    use futures_executor::block_on;

    use crate::model::{
        CustomList, Episode, EpisodeFeedback, EpisodeMood, RuntimeUnits, SeasonFeedback, Settings,
        ThemePreference, Title, TitleDetails, TitleId, TitleKind, TitleStatus, TrackedTitle,
        TrackingState, WatchedEpisode,
    };
    use crate::store::{MemoryStore, Store};

    use super::{
        CUE_EXPORT_FORMAT, CUE_EXPORT_VERSION, CsvWatchRow, ExportError, ImportMode, ImportReport,
        export_from_store, export_store_to_csv, export_store_to_json, import_csv_into_store,
        import_into_store, import_json_into_store, parse_csv, parse_export_json, preview_import,
    };

    fn ts(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(secs, 0).expect("valid timestamp")
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).expect("valid date")
    }

    async fn populate_sample_store(store: &MemoryStore) {
        let show = Title {
            tmdb_id: 95396,
            kind: TitleKind::Tv,
            name: r#"Show, "Special" — Part 1"#.to_string(),
            poster_path: Some("/p1.jpg".to_string()),
            status: TitleStatus::ReturningSeries,
            first_air_date: Some(d(2022, 2, 18)),
            tint: Some("#1D3A57".to_string()),
            details: TitleDetails::default(),
        };
        let movie = Title {
            tmdb_id: 5072,
            kind: TitleKind::Movie,
            name: "Severance".to_string(),
            poster_path: None,
            status: TitleStatus::Released,
            first_air_date: Some(d(2006, 8, 25)),
            tint: None,
            details: TitleDetails::default(),
        };
        store.put_title(show.clone()).await.unwrap();
        store.put_title(movie.clone()).await.unwrap();
        store
            .put_episodes(vec![
                Episode {
                    title_id: show.id(),
                    season: 1,
                    number: 1,
                    name: "Pilot".to_string(),
                    air_date: Some(d(2022, 2, 18)),
                    runtime: Some(57),
                    overview: Some("Pilot synopsis.".to_string()),
                    still_path: Some("/pilot.jpg".to_string()),
                    episode_type: Some("standard".to_string()),
                    tmdb_rating_tenths: Some(85),
                    tmdb_vote_count: Some(200),
                    crew: Vec::new(),
                    guest_stars: Vec::new(),
                },
                Episode {
                    title_id: show.id(),
                    season: 1,
                    number: 2,
                    name: "Half Loop".to_string(),
                    air_date: Some(d(2022, 2, 18)),
                    runtime: Some(47),
                    overview: None,
                    still_path: None,
                    episode_type: None,
                    tmdb_rating_tenths: None,
                    tmdb_vote_count: None,
                    crew: Vec::new(),
                    guest_stars: Vec::new(),
                },
            ])
            .await
            .unwrap();
        store
            .put_tracked_title(TrackedTitle {
                title_id: show.id(),
                state: TrackingState::Watching,
                added_at: ts(1_700_000_000),
                rating: Some(5),
                note: Some("Great".to_string()),
            })
            .await
            .unwrap();
        store
            .put_tracked_title(TrackedTitle {
                title_id: movie.id(),
                state: TrackingState::Completed,
                added_at: ts(1_700_000_010),
                rating: None,
                note: None,
            })
            .await
            .unwrap();
        store
            .put_watched_episode(WatchedEpisode::episode(show.id(), 1, 1, ts(1_700_000_100)))
            .await
            .unwrap();
        store
            .put_watched_episode(WatchedEpisode::episode(show.id(), 1, 1, ts(1_710_000_100)))
            .await
            .unwrap();
        store
            .put_watched_episode(WatchedEpisode::movie(movie.id(), ts(1_700_000_500)))
            .await
            .unwrap();
        store
            .put_episode_feedback(EpisodeFeedback {
                title_id: show.id(),
                season: 1,
                number: 1,
                rating: Some(5),
                mood: Some(EpisodeMood::LovedIt),
                note: Some("Great opener".to_string()),
                updated_at: ts(1_700_000_600),
            })
            .await
            .unwrap();
        store
            .put_season_feedback(SeasonFeedback {
                title_id: show.id(),
                season: 1,
                rating: Some(5),
                note: Some("Great season".to_string()),
                prompt_dismissed: true,
                updated_at: ts(1_700_000_650),
            })
            .await
            .unwrap();
        store
            .put_custom_list(CustomList {
                id: "sci-fi-1".to_string(),
                name: "Sci-Fi Picks".to_string(),
                description: Some("My favorites".to_string()),
                items: vec![show.id(), movie.id()],
                created_at: ts(1_700_000_700),
                updated_at: ts(1_700_000_750),
            })
            .await
            .unwrap();
        store
            .put_settings(Settings {
                theme: ThemePreference::Dark,
                region: "GB".to_string(),
                quiet_mode: true,
                units: RuntimeUnits::HoursAndMinutes,
                ..Settings::default()
            })
            .await
            .unwrap();
    }

    #[test]
    fn json_export_wipe_import_round_trip_produces_identical_store() {
        let store = MemoryStore::new();
        let exported_at = ts(1_750_000_000);

        block_on(async {
            populate_sample_store(&store).await;
            let before = export_from_store(&store, exported_at).await.unwrap();
            assert_eq!(before.format, CUE_EXPORT_FORMAT);
            assert_eq!(before.version, CUE_EXPORT_VERSION);

            let json = export_store_to_json(&store, exported_at).await.unwrap();

            store.clear_all().await.unwrap();
            assert!(store.list_titles().await.unwrap().is_empty());

            let report = import_json_into_store(&store, &json, ImportMode::MergeKeepExisting)
                .await
                .unwrap();
            assert_eq!(
                report,
                ImportReport {
                    titles_added: 2,
                    titles_skipped: 0,
                    episodes_added: 2,
                    episodes_skipped: 0,
                    tracked_added: 2,
                    tracked_skipped: 0,
                    watched_added: 3,
                    watched_skipped: 0,
                    feedback_added: 1,
                    feedback_skipped: 0,
                    season_feedback_added: 1,
                    season_feedback_skipped: 0,
                    lists_added: 1,
                    lists_skipped: 0,
                    settings_updated: true,
                }
            );

            let after = export_from_store(&store, exported_at).await.unwrap();
            assert_eq!(after, before);
        });
    }

    #[test]
    fn preview_merge_and_overwrite_behave_accurately() {
        let src = MemoryStore::new();
        let dst = MemoryStore::new();
        let exported_at = ts(1_750_000_000);

        block_on(async {
            populate_sample_store(&src).await;
            let snapshot = export_from_store(&src, exported_at).await.unwrap();

            // Seed dst with one overlapping title/tracked/watch and custom settings.
            dst.put_title(Title {
                tmdb_id: 95396,
                kind: TitleKind::Tv,
                name: "Existing Name".to_string(),
                poster_path: None,
                status: TitleStatus::Unknown,
                first_air_date: None,
                tint: None,
                details: TitleDetails::default(),
            })
            .await
            .unwrap();
            dst.put_tracked_title(TrackedTitle {
                title_id: TitleId::tv(95396),
                state: TrackingState::Paused,
                added_at: ts(1_600_000_000),
                rating: None,
                note: None,
            })
            .await
            .unwrap();
            dst.put_watched_episode(WatchedEpisode::episode(
                TitleId::tv(95396),
                1,
                1,
                ts(1_700_000_100),
            ))
            .await
            .unwrap();
            dst.put_settings(Settings {
                theme: ThemePreference::Light,
                region: "CA".to_string(),
                quiet_mode: false,
                units: RuntimeUnits::Minutes,
                ..Settings::default()
            })
            .await
            .unwrap();

            let preview = preview_import(&dst, &snapshot, ImportMode::MergeKeepExisting)
                .await
                .unwrap();
            assert_eq!(
                preview,
                ImportReport {
                    titles_added: 1,
                    titles_skipped: 1,
                    episodes_added: 2,
                    episodes_skipped: 0,
                    tracked_added: 1,
                    tracked_skipped: 1,
                    watched_added: 2,
                    watched_skipped: 1,
                    feedback_added: 1,
                    feedback_skipped: 0,
                    season_feedback_added: 1,
                    season_feedback_skipped: 0,
                    lists_added: 1,
                    lists_skipped: 0,
                    settings_updated: false,
                }
            );
            // Dry-run preview did not mutate dst.
            assert_eq!(dst.list_titles().await.unwrap().len(), 1);

            let merged = import_into_store(&dst, &snapshot, ImportMode::MergeKeepExisting)
                .await
                .unwrap();
            assert_eq!(merged, preview);
            assert_eq!(
                dst.get_title(TitleId::tv(95396))
                    .await
                    .unwrap()
                    .unwrap()
                    .name,
                "Existing Name"
            );
            assert_eq!(dst.get_settings().await.unwrap().region, "CA");

            // Re-importing the same snapshot skips everything.
            let repeat = import_into_store(&dst, &snapshot, ImportMode::MergeKeepExisting)
                .await
                .unwrap();
            assert_eq!(repeat.titles_added, 0);
            assert_eq!(repeat.episodes_added, 0);
            assert_eq!(repeat.tracked_added, 0);
            assert_eq!(repeat.watched_added, 0);
            assert!(!repeat.settings_updated);

            let legacy_json = serde_json::json!({
                "format": CUE_EXPORT_FORMAT,
                "version": CUE_EXPORT_VERSION,
                "exported_at": "2026-01-01T00:00:00Z",
                "titles": [],
                "episodes": [],
                "tracked_titles": [],
                "watched_episodes": []
            })
            .to_string();
            let parsed_legacy = parse_export_json(&legacy_json).expect("legacy export parses");
            assert!(parsed_legacy.episode_feedback.is_empty());

            // Overwrite replaces existing records and settings verbatim.
            let overwritten = import_into_store(&dst, &snapshot, ImportMode::Overwrite)
                .await
                .unwrap();
            assert_eq!(overwritten.titles_added, 2);
            assert!(overwritten.settings_updated);
            assert_eq!(
                export_from_store(&dst, exported_at).await.unwrap(),
                snapshot
            );
        });
    }

    #[test]
    fn parse_export_json_rejects_bad_json_format_and_version() {
        assert!(matches!(
            parse_export_json("{not valid"),
            Err(ExportError::InvalidJson(_))
        ));
        assert_eq!(
            parse_export_json(
                r#"{"format":"other","version":1,"exported_at":"2026-01-01T00:00:00Z"}"#
            ),
            Err(ExportError::InvalidFormat("other".to_string()))
        );
        assert_eq!(
            parse_export_json(
                r#"{"format":"cue-export","version":99,"exported_at":"2026-01-01T00:00:00Z"}"#
            ),
            Err(ExportError::UnsupportedVersion(99))
        );
    }

    #[test]
    fn csv_export_and_import_round_trip_handles_quoting_rewatches_and_movies() {
        let store = MemoryStore::new();
        block_on(async {
            populate_sample_store(&store).await;
            let csv = export_store_to_csv(&store).await.unwrap();
            assert!(csv.starts_with("title,kind,tmdb_id,season,episode,watched_at\n"));
            assert!(csv.contains(r#""Show, ""Special"" — Part 1""#));

            let parsed = parse_csv(&csv).unwrap();
            assert_eq!(parsed.len(), 3);

            let target = MemoryStore::new();
            let added = import_csv_into_store(&target, &csv).await.unwrap();
            assert_eq!(added, 3);
            assert_eq!(
                target.list_watched_episodes(None).await.unwrap(),
                store.list_watched_episodes(None).await.unwrap()
            );

            // Idempotent re-import.
            assert_eq!(import_csv_into_store(&target, &csv).await.unwrap(), 0);
        });
    }

    #[test]
    fn csv_parser_handles_bom_crlf_empty_movie_fields_and_rejects_invalid_rows() {
        let csv_with_bom = "\u{FEFF}title,kind,tmdb_id,season,episode,watched_at\r\n\"Film, The\",movie,5072,,,2026-12-03T10:00:00Z\r\n";
        let rows = parse_csv(csv_with_bom).unwrap();
        assert_eq!(
            rows,
            vec![CsvWatchRow {
                title: "Film, The".to_string(),
                kind: TitleKind::Movie,
                tmdb_id: 5072,
                season: 0,
                episode: 0,
                watched_at: DateTime::parse_from_rfc3339("2026-12-03T10:00:00Z")
                    .unwrap()
                    .with_timezone(&Utc),
            }]
        );

        assert!(matches!(
            parse_csv(""),
            Err(ExportError::InvalidCsv { line: 1, .. })
        ));
        assert!(matches!(
            parse_csv("wrong,header\n"),
            Err(ExportError::InvalidCsv { line: 1, .. })
        ));
        assert!(matches!(
            parse_csv("title,kind,tmdb_id,season,episode,watched_at\nShow,tv,1,1\n"),
            Err(ExportError::InvalidCsv { line: 2, .. })
        ));
        assert!(matches!(
            parse_csv(
                "title,kind,tmdb_id,season,episode,watched_at\nShow,anime,1,1,1,2026-12-03T10:00:00Z\n"
            ),
            Err(ExportError::InvalidCsv { line: 2, .. })
        ));
        assert!(matches!(
            parse_csv("title,kind,tmdb_id,season,episode,watched_at\nShow,tv,1,1,1,not-a-date\n"),
            Err(ExportError::InvalidCsv { line: 2, .. })
        ));
        assert!(matches!(
            parse_csv(
                "title,kind,tmdb_id,season,episode,watched_at\n\"Unclosed,tv,1,1,1,2026-12-03T10:00:00Z\n"
            ),
            Err(ExportError::InvalidCsv { line: 2, .. })
        ));
    }
}
