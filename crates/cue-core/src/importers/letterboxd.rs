//! Letterboxd CSV importer (`watched.csv`, `diary.csv`, `ratings.csv`, `watchlist.csv`).

use std::collections::BTreeMap;

use crate::model::{TitleKind, TrackingState};

use super::csv_util::{
    HeaderMap, normalize_imdb_id, parse_csv_rows, parse_flexible_datetime, parse_positive_u64_loose,
};
use super::{
    ExternalIds, ImportInput, ImportedTitleRecord, ImportedWatch, Importer, ImporterError,
    ParsedImportBatch, SkippedSourceRow,
};

/// Importer for Letterboxd movie export CSVs (`watched.csv`, `diary.csv`, `ratings.csv`, `watchlist.csv`).
pub struct LetterboxdImporter;

impl Importer for LetterboxdImporter {
    fn id(&self) -> &'static str {
        "letterboxd"
    }

    fn display_name(&self) -> &'static str {
        "Letterboxd"
    }

    fn detect(&self, input: &ImportInput<'_>) -> bool {
        let Ok(rows) = parse_csv_rows(input.content) else {
            return false;
        };
        let Some((_, header_row)) = rows.first() else {
            return false;
        };
        let headers = HeaderMap::from_row(header_row);
        headers.has_any(&["letterboxd_uri", "letterboxduri"]) && headers.has_any(&["name", "title"])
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
                message: "Empty Letterboxd CSV file.".to_string(),
            });
        };
        let headers = HeaderMap::from_row(header_row);
        if !headers.has_any(&["letterboxd_uri", "letterboxduri"]) {
            return Err(ImporterError::UnsupportedFormat);
        }

        let lower_name = input.filename.to_ascii_lowercase();
        let is_watchlist = lower_name.contains("watchlist");
        let is_ratings_only = lower_name.contains("ratings") && !headers.has_any(&["watched_date"]);

        let mut records: BTreeMap<String, ImportedTitleRecord> = BTreeMap::new();
        let mut skipped_rows = Vec::new();

        for (line, row) in rows.iter().skip(1) {
            let Some(name) = headers.get_str(row, &["name", "title"]).map(str::to_string) else {
                skipped_rows.push(SkippedSourceRow {
                    line: Some(*line),
                    raw_label: row.join(", "),
                    reason: "Missing film name in Letterboxd row.".to_string(),
                });
                continue;
            };

            let year = headers
                .get_str(row, &["year"])
                .and_then(|s| s.trim().parse::<u16>().ok());
            let uri = headers
                .get_str(row, &["letterboxd_uri", "letterboxduri"])
                .map(str::to_string);
            let imdb_id = headers
                .get_str(row, &["imdbid", "imdb_id"])
                .and_then(normalize_imdb_id);
            let tmdb_id = headers
                .get_str(row, &["tmdbid", "tmdb_id"])
                .and_then(parse_positive_u64_loose);

            let date_str = headers.get_str(row, &["watched_date", "watcheddate", "date"]);
            let parsed_date = date_str.and_then(parse_flexible_datetime);

            if !is_watchlist && !is_ratings_only && parsed_date.is_none() {
                skipped_rows.push(SkippedSourceRow {
                    line: Some(*line),
                    raw_label: name,
                    reason: "Letterboxd movie row is missing a valid watch date.".to_string(),
                });
                continue;
            }

            let rating = headers
                .get_str(row, &["rating", "rating10"])
                .and_then(|raw| raw.trim().parse::<f64>().ok())
                .map(|r| {
                    if r > 5.0 {
                        ((r / 2.0).round() as u8).clamp(1, 5)
                    } else {
                        (r.round() as u8).clamp(1, 5)
                    }
                });

            let review = headers
                .get_str(row, &["review", "notes", "note"])
                .map(str::to_string);

            let source_key = if let Some(tid) = tmdb_id {
                format!("letterboxd:movie:tmdb:{tid}")
            } else if let Some(imdb) = imdb_id.as_deref() {
                format!("letterboxd:movie:imdb:{imdb}")
            } else if let Some(ref u) = uri {
                format!("letterboxd:movie:uri:{}", u.to_ascii_lowercase())
            } else {
                format!(
                    "letterboxd:movie:name:{}:{}",
                    name.to_ascii_lowercase(),
                    year.unwrap_or(0)
                )
            };

            let rec = records
                .entry(source_key.clone())
                .or_insert_with(|| ImportedTitleRecord {
                    source_key,
                    kind: Some(TitleKind::Movie),
                    title: name.clone(),
                    year,
                    external_ids: ExternalIds {
                        tmdb_id,
                        imdb_id,
                        tvdb_id: None,
                    },
                    status: if is_watchlist {
                        Some(TrackingState::Planned)
                    } else {
                        Some(TrackingState::Completed)
                    },
                    rating,
                    note: review.clone(),
                    watched: Vec::new(),
                    added_at: parsed_date,
                });

            if rating.is_some() {
                rec.rating = rating;
            }
            if review.is_some() && rec.note.is_none() {
                rec.note = review;
            }

            if !is_watchlist
                && !is_ratings_only
                && let Some(ts) = parsed_date
            {
                rec.watched.push(ImportedWatch {
                    season: 0,
                    episode: 0,
                    watched_at: ts,
                });
            }
        }

        let mut list: Vec<ImportedTitleRecord> = records.into_values().collect();
        for rec in &mut list {
            rec.watched.sort_by_key(|w| w.watched_at);
        }

        Ok(ParsedImportBatch {
            source_id: self.id().to_string(),
            source_name: self.display_name().to_string(),
            records: list,
            skipped_rows,
        })
    }
}
