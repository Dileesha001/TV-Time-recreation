//! TV Time GDPR export importer (`tracking-prod-records[-v2].csv` and `seen_episode*.csv`).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};

use crate::model::{TitleKind, TrackingState};

use super::csv_util::{
    HeaderMap, normalize_imdb_id, parse_csv_rows, parse_flexible_datetime, parse_positive_u64_loose,
};
use super::{
    ExternalIds, ImportInput, ImportedTitleRecord, ImportedWatch, Importer, ImporterError,
    ParsedImportBatch, SkippedSourceRow,
};

/// Importer for TV Time GDPR data exports (both DynamoDB table dumps and flat CSV exports).
pub struct TvTimeImporter;

fn looks_like_tracking_dump(headers: &HeaderMap, rows: &[(usize, Vec<String>)]) -> bool {
    if headers.has_any(&["entity_type", "record_type", "s_id"])
        && headers.has_any(&["uuid", "pk", "key", "id", "series_name", "tv_show_name"])
    {
        return true;
    }
    rows.iter().skip(1).take(12).any(|(_, row)| {
        row.iter().any(|cell| {
            let trimmed = cell.trim();
            trimmed.starts_with("user-series-")
                || trimmed.starts_with("watch-episode-")
                || trimmed.starts_with("user-movie-")
                || trimmed.starts_with("watch-movie-")
                || trimmed == "tracking-stats"
        })
    })
}

fn looks_like_flat_tvtime(headers: &HeaderMap) -> bool {
    let has_show_col = headers.has_any(&["tv_show_id", "tv_show_name"]);
    let has_ep_col = headers.has_any(&["episode_season_number", "episode_id"]);
    let has_state_col = headers.has_any(&["is_for_later", "is_archived", "is_followed"]);
    has_show_col && (has_ep_col || has_state_col)
}

fn parse_bool_flag(raw: Option<&str>) -> Option<bool> {
    let val = raw?.trim().trim_matches('"').to_ascii_lowercase();
    match val.as_str() {
        "true" | "1" | "yes" | "t" => Some(true),
        "false" | "0" | "no" | "f" => Some(false),
        _ => None,
    }
}

fn map_tvtime_status(
    explicit_status: Option<&str>,
    is_for_later: Option<bool>,
    is_archived: Option<bool>,
    is_followed: Option<bool>,
) -> Option<TrackingState> {
    if let Some(raw) = explicit_status {
        let lower = raw.trim().to_ascii_lowercase();
        match lower.as_str() {
            "watching" | "continuing" | "up_to_date" => return Some(TrackingState::Watching),
            "for_later" | "planned" | "plan_to_watch" | "want_to_watch" => {
                return Some(TrackingState::Planned);
            }
            "completed" | "finished" | "watched" => return Some(TrackingState::Completed),
            "archived" | "paused" | "stopped" => return Some(TrackingState::Paused),
            "dropped" | "unfollowed" => return Some(TrackingState::Dropped),
            _ => {}
        }
    }
    if is_for_later == Some(true) {
        return Some(TrackingState::Planned);
    }
    if is_archived == Some(true) {
        return Some(TrackingState::Paused);
    }
    if is_followed == Some(true) {
        return Some(TrackingState::Watching);
    }
    None
}

/// Extracts `key:value` fields from Go-map literal strings (`map[k1:v1 k2:v2]`) in TV Time dumps.
fn parse_go_map_fields(row: &[String]) -> BTreeMap<String, String> {
    let mut fields = BTreeMap::new();
    for cell in row {
        let trimmed = cell.trim();
        let Some(start) = trimmed.find("map[") else {
            continue;
        };
        let inner = trimmed[start + 4..]
            .strip_suffix(']')
            .unwrap_or(&trimmed[start + 4..]);
        let mut current_key: Option<String> = None;
        let mut current_val = String::new();
        for token in inner.split_whitespace() {
            if let Some((k, v)) = token.split_once(':')
                && !k.is_empty()
                && k.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                if let Some(prev_k) = current_key.replace(k.to_ascii_lowercase()) {
                    fields.insert(prev_k, current_val.trim().to_string());
                }
                current_val.clear();
                current_val.push_str(v);
            } else if current_key.is_some() {
                if !current_val.is_empty() {
                    current_val.push(' ');
                }
                current_val.push_str(token);
            }
        }
        if let Some(last_k) = current_key {
            fields.insert(last_k, current_val.trim().to_string());
        }
    }
    fields
}

fn parse_flat_tvtime_rows(headers: &HeaderMap, rows: &[(usize, Vec<String>)]) -> ParsedImportBatch {
    let mut records: BTreeMap<String, ImportedTitleRecord> = BTreeMap::new();
    let mut skipped_rows = Vec::new();
    let expects_episode_rows =
        headers.has_any(&["episode_number", "episode_season_number", "episode"]);

    for (line, row) in rows.iter().skip(1) {
        let raw_show_id = headers
            .get_str(row, &["tv_show_id", "series_id", "s_id", "tvdb_id"])
            .and_then(parse_positive_u64_loose);
        let raw_name = headers
            .get_str(
                row,
                &[
                    "tv_show_name",
                    "series_name",
                    "show_name",
                    "movie_name",
                    "name",
                    "title",
                ],
            )
            .map(str::to_string);
        let imdb_id = headers
            .get_str(row, &["imdb_id"])
            .and_then(normalize_imdb_id);
        let explicit_kind = headers
            .get_str(row, &["entity_type", "kind", "media_type"])
            .and_then(|k| match k.trim().to_ascii_lowercase().as_str() {
                "movie" | "film" => Some(TitleKind::Movie),
                "tv" | "series" | "show" | "episode" => Some(TitleKind::Tv),
                _ => None,
            });

        let Some(title_name) = raw_name
            .filter(|s| !s.is_empty())
            .or_else(|| raw_show_id.map(|id| format!("TVDB #{id}")))
        else {
            skipped_rows.push(SkippedSourceRow {
                line: Some(*line),
                raw_label: row.join(", "),
                reason: "Missing show or movie name in TV Time row.".to_string(),
            });
            continue;
        };

        let kind = explicit_kind.unwrap_or(TitleKind::Tv);
        let source_key = if let Some(tvdb) = raw_show_id {
            format!("tvtime:{kind:?}:tvdb:{tvdb}").to_ascii_lowercase()
        } else if let Some(imdb) = imdb_id.as_deref() {
            format!("tvtime:{kind:?}:imdb:{imdb}").to_ascii_lowercase()
        } else {
            format!("tvtime:{kind:?}:name:{}", title_name.to_ascii_lowercase())
        };

        let status = map_tvtime_status(
            headers.get_str(row, &["status"]),
            parse_bool_flag(headers.get_str(row, &["is_for_later"])),
            parse_bool_flag(headers.get_str(row, &["is_archived"])),
            parse_bool_flag(headers.get_str(row, &["is_followed"])),
        );

        let timestamp = headers
            .get_str(
                row,
                &[
                    "created_at",
                    "watched_at",
                    "updated_at",
                    "date",
                    "watched_date",
                ],
            )
            .and_then(parse_flexible_datetime);

        let season_opt = headers
            .get_str(row, &["episode_season_number", "season_number", "season"])
            .and_then(|s| s.trim().parse::<u32>().ok());
        let episode_opt = headers
            .get_str(row, &["episode_number", "episode"])
            .and_then(|s| s.trim().parse::<u32>().ok());

        if expects_episode_rows && (season_opt.is_some() || episode_opt.is_some()) {
            let (Some(season), Some(number)) = (season_opt, episode_opt) else {
                skipped_rows.push(SkippedSourceRow {
                    line: Some(*line),
                    raw_label: title_name,
                    reason: "TV Time episode row is missing season or episode number.".to_string(),
                });
                continue;
            };
            let Some(watched_at) = timestamp else {
                skipped_rows.push(SkippedSourceRow {
                    line: Some(*line),
                    raw_label: format!("{title_name} S{season:02}E{number:02}"),
                    reason: "TV Time episode row has a missing or invalid watch timestamp."
                        .to_string(),
                });
                continue;
            };

            let rec = records
                .entry(source_key.clone())
                .or_insert_with(|| ImportedTitleRecord {
                    source_key: source_key.clone(),
                    kind: Some(kind),
                    title: title_name.clone(),
                    year: None,
                    external_ids: ExternalIds {
                        tmdb_id: None,
                        imdb_id: imdb_id.clone(),
                        tvdb_id: raw_show_id,
                    },
                    status,
                    rating: None,
                    note: None,
                    watched: Vec::new(),
                    added_at: Some(watched_at),
                });
            if rec.status.is_none() {
                rec.status = status;
            }
            if rec.title.starts_with("TVDB #") && !title_name.starts_with("TVDB #") {
                rec.title = title_name;
            }
            rec.watched.push(ImportedWatch {
                season,
                episode: number,
                watched_at,
            });
        } else {
            let rec = records
                .entry(source_key.clone())
                .or_insert_with(|| ImportedTitleRecord {
                    source_key: source_key.clone(),
                    kind: Some(kind),
                    title: title_name,
                    year: None,
                    external_ids: ExternalIds {
                        tmdb_id: None,
                        imdb_id,
                        tvdb_id: raw_show_id,
                    },
                    status,
                    rating: None,
                    note: None,
                    watched: Vec::new(),
                    added_at: timestamp,
                });
            if status.is_some() {
                rec.status = status;
            }
            if kind == TitleKind::Movie
                && let Some(watched_at) = timestamp
            {
                rec.watched.push(ImportedWatch {
                    season: 0,
                    episode: 0,
                    watched_at,
                });
            }
        }
    }

    finalize_batch("tvtime", "TV Time", records, skipped_rows)
}

fn parse_tracking_dump_rows(
    headers: &HeaderMap,
    rows: &[(usize, Vec<String>)],
) -> ParsedImportBatch {
    let mut records: BTreeMap<String, ImportedTitleRecord> = BTreeMap::new();
    let mut skipped_rows = Vec::new();
    let mut tvdb_to_key: BTreeMap<u64, String> = BTreeMap::new();

    for (line, row) in rows.iter().skip(1) {
        let go_map = parse_go_map_fields(row);
        let prefix_cell = row
            .iter()
            .find(|c| {
                let t = c.trim();
                t.starts_with("user-series-")
                    || t.starts_with("watch-episode-")
                    || t.starts_with("user-movie-")
                    || t.starts_with("watch-movie-")
                    || t == "tracking-stats"
            })
            .map(|c| c.trim())
            .unwrap_or("");

        if prefix_cell == "tracking-stats" {
            continue;
        }

        let entity_type = headers
            .get_str(row, &["entity_type", "type", "record_type", "sk"])
            .map(|s| s.to_ascii_lowercase())
            .or_else(|| go_map.get("entity_type").map(|s| s.to_ascii_lowercase()))
            .unwrap_or_default();

        if entity_type.contains("stats") {
            continue;
        }

        let is_movie_row = prefix_cell.starts_with("user-movie-")
            || prefix_cell.starts_with("watch-movie-")
            || entity_type.contains("movie");
        let is_watch_row = prefix_cell.starts_with("watch-episode-")
            || prefix_cell.starts_with("watch-movie-")
            || entity_type.contains("watch");
        let is_series_row = prefix_cell.starts_with("user-series-")
            || entity_type == "series"
            || entity_type == "show";

        if !is_movie_row && !is_watch_row && !is_series_row {
            // Check whether standard watch columns are populated anyway.
            let has_ep = headers.has_any(&["episode_number", "episode"])
                && headers
                    .get_str(row, &["episode_number", "episode"])
                    .is_some();
            if !has_ep && go_map.is_empty() {
                continue;
            }
        }

        let tvdb_id = headers
            .get_str(
                row,
                &["s_id", "tv_show_id", "series_id", "tvdb_id", "show_id"],
            )
            .and_then(parse_positive_u64_loose)
            .or_else(|| {
                go_map
                    .get("series_id")
                    .or_else(|| go_map.get("s_id"))
                    .or_else(|| go_map.get("tv_show_id"))
                    .and_then(|v| parse_positive_u64_loose(v))
            })
            .or_else(|| {
                prefix_cell
                    .strip_prefix("user-series-")
                    .and_then(parse_positive_u64_loose)
            });

        let imdb_id = headers
            .get_str(row, &["imdb_id"])
            .and_then(normalize_imdb_id)
            .or_else(|| go_map.get("imdb_id").and_then(|v| normalize_imdb_id(v)));

        let tmdb_id = headers
            .get_str(row, &["tmdb_id"])
            .and_then(parse_positive_u64_loose)
            .or_else(|| {
                go_map
                    .get("tmdb_id")
                    .and_then(|v| parse_positive_u64_loose(v))
            });

        let title_name = headers
            .get_str(
                row,
                &["series_name", "tv_show_name", "movie_name", "name", "title"],
            )
            .map(str::to_string)
            .or_else(|| {
                go_map
                    .get("series_name")
                    .or_else(|| go_map.get("tv_show_name"))
                    .or_else(|| go_map.get("name"))
                    .cloned()
                    .filter(|s| !s.is_empty())
            });

        let kind = if is_movie_row {
            TitleKind::Movie
        } else {
            TitleKind::Tv
        };

        let source_key = if let Some(tid) = tvdb_id.filter(|_| kind == TitleKind::Tv) {
            let k = format!("tvtime:tv:tvdb:{tid}");
            tvdb_to_key.insert(tid, k.clone());
            k
        } else if let Some(imdb) = imdb_id.as_deref() {
            format!("tvtime:{kind:?}:imdb:{imdb}").to_ascii_lowercase()
        } else if let Some(tmdb) = tmdb_id {
            format!("tvtime:{kind:?}:tmdb:{tmdb}").to_ascii_lowercase()
        } else if let Some(ref name) = title_name {
            format!("tvtime:{kind:?}:name:{}", name.to_ascii_lowercase())
        } else {
            skipped_rows.push(SkippedSourceRow {
                line: Some(*line),
                raw_label: prefix_cell.to_string(),
                reason: "TV Time record has no series/movie identifier or name.".to_string(),
            });
            continue;
        };

        let display_name = title_name
            .filter(|n| !n.is_empty())
            .or_else(|| tvdb_id.map(|id| format!("TVDB #{id}")))
            .unwrap_or_else(|| "Unknown title".to_string());

        let status = map_tvtime_status(
            headers
                .get_str(row, &["status"])
                .or_else(|| go_map.get("status").map(String::as_str)),
            parse_bool_flag(
                headers
                    .get_str(row, &["is_for_later"])
                    .or_else(|| go_map.get("is_for_later").map(String::as_str)),
            ),
            parse_bool_flag(
                headers
                    .get_str(row, &["is_archived"])
                    .or_else(|| go_map.get("is_archived").map(String::as_str)),
            ),
            parse_bool_flag(
                headers
                    .get_str(row, &["is_followed"])
                    .or_else(|| go_map.get("is_followed").map(String::as_str)),
            ),
        );

        let timestamp = headers
            .get_str(row, &["created_at", "watched_at", "updated_at", "date"])
            .and_then(parse_flexible_datetime)
            .or_else(|| {
                go_map
                    .get("created_at")
                    .or_else(|| go_map.get("watched_at"))
                    .or_else(|| go_map.get("updated_at"))
                    .and_then(|s| parse_flexible_datetime(s))
            });

        let rec = records
            .entry(source_key.clone())
            .or_insert_with(|| ImportedTitleRecord {
                source_key: source_key.clone(),
                kind: Some(kind),
                title: display_name.clone(),
                year: None,
                external_ids: ExternalIds {
                    tmdb_id,
                    imdb_id: imdb_id.clone(),
                    tvdb_id: tvdb_id.filter(|_| kind == TitleKind::Tv),
                },
                status,
                rating: None,
                note: None,
                watched: Vec::new(),
                added_at: timestamp,
            });

        if rec.title.starts_with("TVDB #") && !display_name.starts_with("TVDB #") {
            rec.title = display_name.clone();
        }
        if status.is_some() && rec.status.is_none() {
            rec.status = status;
        }
        if rec.external_ids.imdb_id.is_none() {
            rec.external_ids.imdb_id = imdb_id;
        }
        if rec.external_ids.tmdb_id.is_none() {
            rec.external_ids.tmdb_id = tmdb_id;
        }

        if is_watch_row {
            if kind == TitleKind::Movie {
                let Some(watched_at) = timestamp else {
                    skipped_rows.push(SkippedSourceRow {
                        line: Some(*line),
                        raw_label: display_name,
                        reason: "TV Time movie watch row is missing a valid timestamp.".to_string(),
                    });
                    continue;
                };
                rec.watched.push(ImportedWatch {
                    season: 0,
                    episode: 0,
                    watched_at,
                });
            } else {
                let season = headers
                    .get_str(row, &["episode_season_number", "season_number", "season"])
                    .and_then(|s| s.trim().parse::<u32>().ok())
                    .or_else(|| {
                        go_map
                            .get("season")
                            .or_else(|| go_map.get("episode_season_number"))
                            .and_then(|s| s.trim().parse::<u32>().ok())
                    });
                let episode = headers
                    .get_str(row, &["episode_number", "episode"])
                    .and_then(|s| s.trim().parse::<u32>().ok())
                    .or_else(|| {
                        go_map
                            .get("episode")
                            .or_else(|| go_map.get("episode_number"))
                            .and_then(|s| s.trim().parse::<u32>().ok())
                    });
                let (Some(season), Some(number), Some(watched_at)) = (season, episode, timestamp)
                else {
                    skipped_rows.push(SkippedSourceRow {
                        line: Some(*line),
                        raw_label: display_name,
                        reason: "TV Time watch-episode row is missing season, episode, or date."
                            .to_string(),
                    });
                    continue;
                };
                rec.watched.push(ImportedWatch {
                    season,
                    episode: number,
                    watched_at,
                });
            }
        }
    }

    finalize_batch("tvtime", "TV Time", records, skipped_rows)
}

fn finalize_batch(
    source_id: &str,
    source_name: &str,
    records: BTreeMap<String, ImportedTitleRecord>,
    skipped_rows: Vec<SkippedSourceRow>,
) -> ParsedImportBatch {
    let mut list: Vec<ImportedTitleRecord> = records
        .into_values()
        .map(|mut rec| {
            rec.watched
                .sort_by_key(|w| (w.watched_at, w.season, w.episode));
            let min_ts: Option<DateTime<Utc>> = rec.watched.iter().map(|w| w.watched_at).min();
            if rec.added_at.is_none() {
                rec.added_at = min_ts;
            }
            rec
        })
        .collect();
    list.sort_by(|a, b| {
        a.title
            .cmp(&b.title)
            .then_with(|| a.source_key.cmp(&b.source_key))
    });

    ParsedImportBatch {
        source_id: source_id.to_string(),
        source_name: source_name.to_string(),
        records: list,
        skipped_rows,
    }
}

impl Importer for TvTimeImporter {
    fn id(&self) -> &'static str {
        "tvtime"
    }

    fn display_name(&self) -> &'static str {
        "TV Time"
    }

    fn detect(&self, input: &ImportInput<'_>) -> bool {
        let Ok(rows) = parse_csv_rows(input.content) else {
            return false;
        };
        let Some((_, header_row)) = rows.first() else {
            return false;
        };
        let headers = HeaderMap::from_row(header_row);
        looks_like_flat_tvtime(&headers) || looks_like_tracking_dump(&headers, &rows)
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
        if looks_like_tracking_dump(&headers, &rows) {
            Ok(parse_tracking_dump_rows(&headers, &rows))
        } else if looks_like_flat_tvtime(&headers) {
            Ok(parse_flat_tvtime_rows(&headers, &rows))
        } else {
            Err(ImporterError::UnsupportedFormat)
        }
    }
}
