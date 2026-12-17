//! Generic CSV watch-history importer (`title,season,episode,date,...`).

use std::collections::BTreeMap;

use crate::model::{TitleKind, TrackingState};

use super::csv_util::{
    HeaderMap, normalize_imdb_id, parse_csv_rows, parse_flexible_datetime, parse_positive_u64_loose,
};
use super::{
    ExternalIds, ImportInput, ImportedTitleRecord, ImportedWatch, Importer, ImporterError,
    ParsedImportBatch, SkippedSourceRow,
};

/// Flexible generic CSV importer accepting `(title, season, episode, date)` and optional IDs.
pub struct GenericCsvImporter;

fn parse_kind_cell(
    raw: Option<&str>,
    season: Option<u32>,
    episode: Option<u32>,
) -> Option<TitleKind> {
    if let Some(val) = raw.map(|s| s.trim().to_ascii_lowercase()) {
        match val.as_str() {
            "tv" | "show" | "series" | "tv_show" | "episode" => return Some(TitleKind::Tv),
            "movie" | "film" => return Some(TitleKind::Movie),
            _ => {}
        }
    }
    if season.is_some_and(|s| s > 0) || episode.is_some_and(|e| e > 0) {
        return Some(TitleKind::Tv);
    }
    None
}

fn parse_status_cell(raw: Option<&str>) -> Option<TrackingState> {
    let val = raw?.trim().to_ascii_lowercase();
    match val.as_str() {
        "watching" => Some(TrackingState::Watching),
        "planned" | "plan_to_watch" | "watchlist" => Some(TrackingState::Planned),
        "completed" | "done" | "watched" => Some(TrackingState::Completed),
        "paused" => Some(TrackingState::Paused),
        "dropped" => Some(TrackingState::Dropped),
        _ => None,
    }
}

impl Importer for GenericCsvImporter {
    fn id(&self) -> &'static str {
        "generic_csv"
    }

    fn display_name(&self) -> &'static str {
        "Generic CSV"
    }

    fn detect(&self, input: &ImportInput<'_>) -> bool {
        let Ok(rows) = parse_csv_rows(input.content) else {
            return false;
        };
        let Some((_, header_row)) = rows.first() else {
            return false;
        };
        let headers = HeaderMap::from_row(header_row);
        if headers.has_any(&[
            "letterboxd_uri",
            "letterboxduri",
            "tv_show_id",
            "episode_season_number",
        ]) {
            return false;
        }
        let has_title = headers.has_any(&["title", "name", "show", "series", "movie"]);
        let has_track_col = headers.has_any(&[
            "season",
            "episode",
            "date",
            "watched_at",
            "watched_date",
            "tmdb_id",
            "imdb_id",
            "tvdb_id",
            "status",
        ]);
        has_title && has_track_col
    }

    fn parse(&self, input: &ImportInput<'_>) -> Result<ParsedImportBatch, ImporterError> {
        let rows =
            parse_csv_rows(input.content).map_err(|(line, message)| ImporterError::ParseError {
                line: Some(line),
                message,
            })?;
        let Some((_, header_row)) = rows.first() else {
            return Err(ImporterError::ParseError {
                line: Some(1),
                message: "Empty CSV file.".to_string(),
            });
        };
        let headers = HeaderMap::from_row(header_row);
        if !headers.has_any(&["title", "name", "show", "series", "movie"]) {
            return Err(ImporterError::UnsupportedFormat);
        }

        let mut records: BTreeMap<String, ImportedTitleRecord> = BTreeMap::new();
        let mut skipped_rows = Vec::new();

        for (line, row) in rows.iter().skip(1) {
            let Some(title_name) = headers
                .get_str(row, &["title", "name", "show", "series", "movie"])
                .map(str::to_string)
            else {
                skipped_rows.push(SkippedSourceRow {
                    line: Some(*line),
                    raw_label: row.join(", "),
                    reason: "Missing title name.".to_string(),
                });
                continue;
            };

            let year = headers
                .get_str(row, &["year", "release_year"])
                .and_then(|s| s.trim().parse::<u16>().ok());
            let tmdb_id = headers
                .get_str(row, &["tmdb_id", "tmdb"])
                .and_then(parse_positive_u64_loose);
            let imdb_id = headers
                .get_str(row, &["imdb_id", "imdb"])
                .and_then(normalize_imdb_id);
            let tvdb_id = headers
                .get_str(row, &["tvdb_id", "tvdb"])
                .and_then(parse_positive_u64_loose);

            let season_raw = headers.get_str(row, &["season", "season_number"]);
            let episode_raw = headers.get_str(row, &["episode", "episode_number"]);
            let season_opt = season_raw.and_then(|s| s.trim().parse::<u32>().ok());
            let episode_opt = episode_raw.and_then(|s| s.trim().parse::<u32>().ok());

            if (season_raw.is_some() && season_opt.is_none())
                || (episode_raw.is_some() && episode_opt.is_none())
            {
                skipped_rows.push(SkippedSourceRow {
                    line: Some(*line),
                    raw_label: title_name,
                    reason: "Invalid season or episode number.".to_string(),
                });
                continue;
            }

            let kind = parse_kind_cell(
                headers.get_str(row, &["kind", "type", "media_type"]),
                season_opt,
                episode_opt,
            );

            let status = parse_status_cell(headers.get_str(row, &["status", "state"]));
            let rating = headers
                .get_str(row, &["rating", "stars"])
                .and_then(|s| s.trim().parse::<f64>().ok())
                .map(|v| (v.round() as u8).clamp(1, 5));
            let note = headers
                .get_str(row, &["note", "notes", "review"])
                .map(str::to_string);

            let date_cell = headers.get_str(row, &["watched_at", "watched_date", "date"]);
            let watched_at = date_cell.and_then(parse_flexible_datetime);
            if date_cell.is_some() && watched_at.is_none() {
                skipped_rows.push(SkippedSourceRow {
                    line: Some(*line),
                    raw_label: title_name,
                    reason: format!(
                        "Unrecognized watch date “{}”.",
                        date_cell.unwrap_or_default()
                    ),
                });
                continue;
            }

            let source_key = if let Some(tid) = tmdb_id {
                format!("csv:{kind:?}:tmdb:{tid}").to_ascii_lowercase()
            } else if let Some(imdb) = imdb_id.as_deref() {
                format!("csv:{kind:?}:imdb:{imdb}").to_ascii_lowercase()
            } else if let Some(tvdb) = tvdb_id {
                format!("csv:{kind:?}:tvdb:{tvdb}").to_ascii_lowercase()
            } else {
                format!(
                    "csv:{kind:?}:name:{}:{}",
                    title_name.to_ascii_lowercase(),
                    year.unwrap_or(0)
                )
                .to_ascii_lowercase()
            };

            let rec = records
                .entry(source_key.clone())
                .or_insert_with(|| ImportedTitleRecord {
                    source_key,
                    kind,
                    title: title_name,
                    year,
                    external_ids: ExternalIds {
                        tmdb_id,
                        imdb_id,
                        tvdb_id,
                    },
                    status,
                    rating,
                    note,
                    watched: Vec::new(),
                    added_at: watched_at,
                });

            if let Some(ts) = watched_at {
                match (kind, season_opt, episode_opt) {
                    (Some(TitleKind::Movie), _, _) => rec.watched.push(ImportedWatch {
                        season: 0,
                        episode: 0,
                        watched_at: ts,
                    }),
                    (_, Some(s), Some(e)) => rec.watched.push(ImportedWatch {
                        season: s,
                        episode: e,
                        watched_at: ts,
                    }),
                    _ => {}
                }
            }
        }

        let mut list: Vec<ImportedTitleRecord> = records.into_values().collect();
        for rec in &mut list {
            rec.watched
                .sort_by_key(|w| (w.watched_at, w.season, w.episode));
        }

        Ok(ParsedImportBatch {
            source_id: self.id().to_string(),
            source_name: self.display_name().to_string(),
            records: list,
            skipped_rows,
        })
    }
}
