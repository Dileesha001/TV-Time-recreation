//! Trakt JSON data export importer (history, watched-shows, watched-movies, watchlist, ratings).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::model::{TitleKind, TrackingState};

use super::csv_util::{normalize_imdb_id, parse_flexible_datetime};
use super::{
    ExternalIds, ImportInput, ImportedTitleRecord, ImportedWatch, Importer, ImporterError,
    ParsedImportBatch, SkippedSourceRow,
};

/// Importer for Trakt JSON export files (`history.json`, `watched-*.json`, `watchlist.json`, etc.).
pub struct TraktImporter;

fn is_cue_snapshot(val: &Value) -> bool {
    matches!(
        val.get("format").and_then(Value::as_str),
        Some("cue-export" | "cue-list")
    )
}

fn value_looks_like_trakt(val: &Value) -> bool {
    if is_cue_snapshot(val) {
        return false;
    }
    match val {
        Value::Array(items) => items.iter().take(10).any(|item| {
            item.get("show").is_some()
                || item.get("movie").is_some()
                || item.get("episode").is_some()
                || item.get("seasons").is_some()
                || item.get("ids").is_some()
        }),
        Value::Object(map) => [
            "history",
            "shows",
            "movies",
            "watched_shows",
            "watched_movies",
            "watchlist",
            "ratings",
        ]
        .iter()
        .any(|k| map.get(*k).is_some_and(Value::is_array)),
        _ => false,
    }
}

fn extract_ids(obj: &Value) -> ExternalIds {
    let ids = obj.get("ids");
    let tmdb_id = ids
        .and_then(|v| v.get("tmdb"))
        .and_then(Value::as_u64)
        .filter(|&v| v > 0);
    let imdb_id = ids
        .and_then(|v| v.get("imdb"))
        .and_then(Value::as_str)
        .and_then(normalize_imdb_id);
    let tvdb_id = ids
        .and_then(|v| v.get("tvdb"))
        .and_then(Value::as_u64)
        .filter(|&v| v > 0);
    ExternalIds {
        tmdb_id,
        imdb_id,
        tvdb_id,
    }
}

fn make_source_key(kind: TitleKind, ids: &ExternalIds, title: &str, year: Option<u16>) -> String {
    let k = if kind == TitleKind::Tv { "tv" } else { "movie" };
    if let Some(tmdb) = ids.tmdb_id {
        return format!("trakt:{k}:tmdb:{tmdb}");
    }
    if let Some(imdb) = ids.imdb_id.as_deref() {
        return format!("trakt:{k}:imdb:{imdb}");
    }
    if let Some(tvdb) = ids.tvdb_id {
        return format!("trakt:{k}:tvdb:{tvdb}");
    }
    format!(
        "trakt:{k}:name:{}:{}",
        title.to_ascii_lowercase(),
        year.unwrap_or(0)
    )
}

fn trakt_rating_to_5(raw: Option<u64>) -> Option<u8> {
    let r = raw?;
    if !(1..=10).contains(&r) {
        return None;
    }
    Some((r as u8).div_ceil(2).clamp(1, 5))
}

fn upsert_title<'a>(
    records: &'a mut BTreeMap<String, ImportedTitleRecord>,
    kind: TitleKind,
    media_obj: &Value,
) -> Option<&'a mut ImportedTitleRecord> {
    let title = media_obj
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let year = media_obj
        .get("year")
        .and_then(Value::as_u64)
        .and_then(|y| u16::try_from(y).ok());
    let ids = extract_ids(media_obj);
    let key = make_source_key(kind, &ids, &title, year);
    Some(
        records
            .entry(key.clone())
            .or_insert_with(|| ImportedTitleRecord {
                source_key: key,
                kind: Some(kind),
                title,
                year,
                external_ids: ids,
                status: None,
                rating: None,
                note: None,
                watched: Vec::new(),
                added_at: None,
            }),
    )
}

fn ingest_entry(
    entry: &Value,
    idx: usize,
    default_status: Option<TrackingState>,
    records: &mut BTreeMap<String, ImportedTitleRecord>,
    skipped: &mut Vec<SkippedSourceRow>,
) {
    let entry_type = entry
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let watched_at: Option<DateTime<Utc>> = entry
        .get("watched_at")
        .or_else(|| entry.get("last_watched_at"))
        .or_else(|| entry.get("listed_at"))
        .or_else(|| entry.get("rated_at"))
        .and_then(Value::as_str)
        .and_then(parse_flexible_datetime);
    let rating = trakt_rating_to_5(entry.get("rating").and_then(Value::as_u64));

    if let Some(show_obj) = entry.get("show") {
        let Some(rec) = upsert_title(records, TitleKind::Tv, show_obj) else {
            skipped.push(SkippedSourceRow {
                line: None,
                raw_label: format!("Trakt entry #{idx}"),
                reason: "Show entry missing title.".to_string(),
            });
            return;
        };
        if let Some(r) = rating {
            rec.rating = Some(r);
        }
        if let Some(ts) = watched_at
            && rec.added_at.is_none()
        {
            rec.added_at = Some(ts);
        }

        // 1) Nested `seasons` array (from `watched-shows.json`).
        if let Some(seasons) = entry.get("seasons").and_then(Value::as_array) {
            for season_obj in seasons {
                let Some(season_num) = season_obj
                    .get("number")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                else {
                    continue;
                };
                if let Some(episodes) = season_obj.get("episodes").and_then(Value::as_array) {
                    for ep_obj in episodes {
                        let Some(ep_num) = ep_obj
                            .get("number")
                            .and_then(Value::as_u64)
                            .and_then(|n| u32::try_from(n).ok())
                        else {
                            continue;
                        };
                        let ep_ts = ep_obj
                            .get("last_watched_at")
                            .or_else(|| ep_obj.get("watched_at"))
                            .and_then(Value::as_str)
                            .and_then(parse_flexible_datetime)
                            .or(watched_at);
                        if let Some(ts) = ep_ts {
                            rec.watched.push(ImportedWatch {
                                season: season_num,
                                episode: ep_num,
                                watched_at: ts,
                            });
                        }
                    }
                }
            }
        } else if let Some(ep_obj) = entry.get("episode") {
            // 2) Single episode play (from `history.json`).
            let season_num = ep_obj
                .get("season")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok());
            let ep_num = ep_obj
                .get("number")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok());
            if let (Some(s), Some(e), Some(ts)) = (season_num, ep_num, watched_at) {
                rec.watched.push(ImportedWatch {
                    season: s,
                    episode: e,
                    watched_at: ts,
                });
            } else {
                skipped.push(SkippedSourceRow {
                    line: None,
                    raw_label: rec.title.clone(),
                    reason: "Trakt episode history entry missing season, episode, or timestamp."
                        .to_string(),
                });
            }
        } else if default_status.is_some() && rec.status.is_none() {
            rec.status = default_status;
        }
        return;
    }

    if let Some(movie_obj) = entry.get("movie") {
        let Some(rec) = upsert_title(records, TitleKind::Movie, movie_obj) else {
            skipped.push(SkippedSourceRow {
                line: None,
                raw_label: format!("Trakt movie #{idx}"),
                reason: "Movie entry missing title.".to_string(),
            });
            return;
        };
        if let Some(r) = rating {
            rec.rating = Some(r);
        }
        if let Some(ts) = watched_at
            && rec.added_at.is_none()
        {
            rec.added_at = Some(ts);
        }

        let is_watchlist_entry = entry.get("listed_at").is_some()
            && entry.get("watched_at").is_none()
            && entry.get("last_watched_at").is_none();
        let is_rating_only = entry.get("rated_at").is_some()
            && entry.get("watched_at").is_none()
            && entry.get("last_watched_at").is_none();

        if is_watchlist_entry || default_status == Some(TrackingState::Planned) {
            if rec.status.is_none() {
                rec.status = Some(TrackingState::Planned);
            }
        } else if !is_rating_only && let Some(ts) = watched_at {
            rec.watched.push(ImportedWatch {
                season: 0,
                episode: 0,
                watched_at: ts,
            });
            if rec.status.is_none() {
                rec.status = Some(TrackingState::Completed);
            }
        } else if default_status.is_some() && rec.status.is_none() {
            rec.status = default_status;
        }
        return;
    }

    if entry_type == "season" || entry_type == "episode" {
        skipped.push(SkippedSourceRow {
            line: None,
            raw_label: format!("Trakt {entry_type} #{idx}"),
            reason: "Standalone Trakt entry missing parent show object.".to_string(),
        });
    } else {
        skipped.push(SkippedSourceRow {
            line: None,
            raw_label: format!("Trakt item #{idx}"),
            reason: "Unrecognized Trakt JSON entry (missing show/movie payload).".to_string(),
        });
    }
}

impl Importer for TraktImporter {
    fn id(&self) -> &'static str {
        "trakt"
    }

    fn display_name(&self) -> &'static str {
        "Trakt"
    }

    fn detect(&self, input: &ImportInput<'_>) -> bool {
        let trimmed = input.content.trim_start_matches('\u{FEFF}').trim_start();
        if !trimmed.starts_with('[') && !trimmed.starts_with('{') {
            return false;
        }
        serde_json::from_str::<Value>(trimmed)
            .map(|v| value_looks_like_trakt(&v))
            .unwrap_or(false)
    }

    fn parse(&self, input: &ImportInput<'_>) -> Result<ParsedImportBatch, ImporterError> {
        let trimmed = input.content.trim_start_matches('\u{FEFF}').trim();
        let val: Value =
            serde_json::from_str(trimmed).map_err(|err| ImporterError::ParseError {
                line: None,
                message: format!("invalid Trakt JSON: {err}"),
            })?;
        if !value_looks_like_trakt(&val) {
            return Err(ImporterError::UnsupportedFormat);
        }

        let mut records = BTreeMap::new();
        let mut skipped_rows = Vec::new();
        let file_lower = input.filename.to_ascii_lowercase();
        let file_default_status = if file_lower.contains("watchlist") {
            Some(TrackingState::Planned)
        } else {
            None
        };

        match &val {
            Value::Array(items) => {
                for (idx, item) in items.iter().enumerate() {
                    ingest_entry(
                        item,
                        idx + 1,
                        file_default_status,
                        &mut records,
                        &mut skipped_rows,
                    );
                }
            }
            Value::Object(map) => {
                let buckets: [(&str, Option<TrackingState>); 7] = [
                    ("history", None),
                    ("shows", None),
                    ("watched_shows", None),
                    ("movies", None),
                    ("watched_movies", None),
                    ("watchlist", Some(TrackingState::Planned)),
                    ("ratings", None),
                ];
                for (key, status) in buckets {
                    if let Some(arr) = map.get(key).and_then(Value::as_array) {
                        for (idx, item) in arr.iter().enumerate() {
                            ingest_entry(item, idx + 1, status, &mut records, &mut skipped_rows);
                        }
                    }
                }
            }
            _ => return Err(ImporterError::UnsupportedFormat),
        }

        let mut list: Vec<ImportedTitleRecord> = records
            .into_values()
            .map(|mut rec| {
                rec.watched
                    .sort_by_key(|w| (w.watched_at, w.season, w.episode));
                if rec.status.is_none() && !rec.watched.is_empty() {
                    rec.status = match rec.kind {
                        Some(TitleKind::Movie) => Some(TrackingState::Completed),
                        _ => Some(TrackingState::Watching),
                    };
                }
                rec
            })
            .collect();
        list.sort_by(|a, b| {
            a.title
                .cmp(&b.title)
                .then_with(|| a.source_key.cmp(&b.source_key))
        });

        Ok(ParsedImportBatch {
            source_id: self.id().to_string(),
            source_name: self.display_name().to_string(),
            records: list,
            skipped_rows,
        })
    }
}
