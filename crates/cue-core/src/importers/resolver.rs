//! Local matching, batched external-ID resolution planning, and title+year review scoring.

use std::collections::{BTreeMap, BTreeSet};

use chrono::Datelike;
use serde::{Deserialize, Serialize};

use crate::model::{Title, TitleId, TitleKind};

use super::{ImportedTitleRecord, MatchSource, ResolvedTitleMatch};

/// Maximum number of external IDs resolved in a single `/api/resolve` request.
pub const MAX_RESOLVE_BATCH_SIZE: usize = 10;

/// Polite spacing (ms) between uncached batch calls during client import resolution.
pub const RESOLVE_BATCH_SPACING_MS: u64 = 3_200;

/// External database identifier supported by TMDB `/3/find/{external_id}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalIdSource {
    ImdbId,
    TvdbId,
}

impl ExternalIdSource {
    /// Short query prefix used by `/api/resolve?ids=...`.
    pub const fn short_prefix(self) -> &'static str {
        match self {
            Self::ImdbId => "imdb",
            Self::TvdbId => "tvdb",
        }
    }

    /// TMDB `external_source` query parameter name.
    pub const fn tmdb_source(self) -> &'static str {
        match self {
            Self::ImdbId => "imdb_id",
            Self::TvdbId => "tvdb_id",
        }
    }
}

/// Deduplicated `(source, external_id)` lookup key sent to `/api/resolve`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ExternalLookupKey {
    pub source: ExternalIdSource,
    pub id: String,
}

impl ExternalLookupKey {
    /// Formats this lookup as a wire token for `/api/resolve?ids=...` (e.g. `imdb:tt0903747`).
    pub fn to_wire_token(&self) -> String {
        format!("{}:{}", self.source.short_prefix(), self.id)
    }
}

/// Normalizes a title string for punctuation- and case-insensitive title+year comparison.
pub fn normalize_title_for_match(raw: &str) -> String {
    let replaced = raw.replace('&', " and ");
    let mut out = String::with_capacity(replaced.len());
    let mut prev_space = true;
    for ch in replaced.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

/// Attempts to match an imported record against already-cached titles in the local store.
pub fn match_against_local_store(
    record: &ImportedTitleRecord,
    existing: &BTreeMap<TitleId, Title>,
) -> Option<ResolvedTitleMatch> {
    if let Some(tmdb_id) = record.external_ids.tmdb_id {
        if let Some(kind) = record.kind {
            if let Some(found) = existing.get(&TitleId::new(kind, tmdb_id)) {
                return Some(ResolvedTitleMatch {
                    title: found.clone(),
                    matched_via: MatchSource::TmdbId,
                });
            }
        } else {
            let tv_match = existing.get(&TitleId::tv(tmdb_id));
            let movie_match = existing.get(&TitleId::movie(tmdb_id));
            match (tv_match, movie_match) {
                (Some(t), None) | (None, Some(t)) => {
                    return Some(ResolvedTitleMatch {
                        title: t.clone(),
                        matched_via: MatchSource::TmdbId,
                    });
                }
                _ => {}
            }
        }
    }

    if let Some(imdb) = record.external_ids.imdb_id.as_deref() {
        let matches: Vec<&Title> = existing
            .values()
            .filter(|t| {
                record.kind.is_none_or(|k| k == t.kind)
                    && t.details
                        .imdb_id
                        .as_deref()
                        .is_some_and(|existing_imdb| existing_imdb.eq_ignore_ascii_case(imdb))
            })
            .collect();
        if matches.len() == 1 {
            return Some(ResolvedTitleMatch {
                title: matches[0].clone(),
                matched_via: MatchSource::ImdbId,
            });
        }
    }

    let wanted_name = normalize_title_for_match(&record.title);
    if wanted_name.is_empty() {
        return None;
    }

    let exact_local: Vec<&Title> = existing
        .values()
        .filter(|t| {
            record.kind.is_none_or(|k| k == t.kind)
                && normalize_title_for_match(&t.name) == wanted_name
                && record.year.is_none_or(|y| {
                    t.first_air_date
                        .map(|d| d.year() == i32::from(y))
                        .unwrap_or(false)
                })
        })
        .collect();

    if exact_local.len() == 1 && (record.year.is_some() || existing.len() <= 50) {
        return Some(ResolvedTitleMatch {
            title: exact_local[0].clone(),
            matched_via: MatchSource::ExistingStore,
        });
    }

    None
}

/// Result of scoring TMDB search candidates against an imported title + optional release year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TitleMatchOutcome {
    AutoMatched(Box<ResolvedTitleMatch>),
    NeedsManualReview {
        candidates: Vec<Title>,
        reason: String,
    },
    NoCandidates {
        reason: String,
    },
}

fn candidate_score(record: &ImportedTitleRecord, candidate: &Title, idx: usize) -> i32 {
    let wanted_norm = normalize_title_for_match(&record.title);
    let cand_norm = normalize_title_for_match(&candidate.name);
    let mut score: i32 = 0;

    if cand_norm == wanted_norm {
        score += 100;
    } else if !wanted_norm.is_empty()
        && (cand_norm.starts_with(&wanted_norm) || wanted_norm.starts_with(&cand_norm))
    {
        score += 40;
    }

    if let Some(kind) = record.kind {
        if candidate.kind == kind {
            score += 50;
        } else {
            score -= 80;
        }
    }

    if let (Some(wanted_y), Some(cand_date)) = (record.year, candidate.first_air_date) {
        let diff = (cand_date.year() - i32::from(wanted_y)).abs();
        if diff == 0 {
            score += 60;
        } else if diff == 1 {
            score += 25;
        } else {
            score -= 20;
        }
    }

    score - (idx as i32).min(20)
}

/// Evaluates search candidates for fallback title+year matching, returning unambiguous matches
/// or up to 5 ranked candidates for manual review.
pub fn evaluate_title_year_candidates(
    record: &ImportedTitleRecord,
    candidates: &[Title],
) -> TitleMatchOutcome {
    let filtered: Vec<Title> = candidates
        .iter()
        .filter(|c| record.kind.is_none_or(|k| k == c.kind))
        .cloned()
        .collect();

    if filtered.is_empty() {
        return TitleMatchOutcome::NoCandidates {
            reason: format!(
                "No {} matches found on TMDB for “{}”.",
                match record.kind {
                    Some(TitleKind::Tv) => "TV show",
                    Some(TitleKind::Movie) => "movie",
                    None => "catalog",
                },
                record.title
            ),
        };
    }

    let wanted_norm = normalize_title_for_match(&record.title);
    let exact_name: Vec<&Title> = filtered
        .iter()
        .filter(|c| normalize_title_for_match(&c.name) == wanted_norm)
        .collect();

    if let Some(wanted_y) = record.year {
        let exact_year: Vec<&Title> = exact_name
            .iter()
            .copied()
            .filter(|c| {
                c.first_air_date
                    .is_some_and(|d| d.year() == i32::from(wanted_y))
            })
            .collect();
        if exact_year.len() == 1 {
            return TitleMatchOutcome::AutoMatched(Box::new(ResolvedTitleMatch {
                title: exact_year[0].clone(),
                matched_via: MatchSource::TitleYear,
            }));
        }
        let near_year: Vec<&Title> = exact_name
            .iter()
            .copied()
            .filter(|c| {
                c.first_air_date
                    .is_some_and(|d| (d.year() - i32::from(wanted_y)).abs() <= 1)
            })
            .collect();
        if exact_year.is_empty() && near_year.len() == 1 {
            return TitleMatchOutcome::AutoMatched(Box::new(ResolvedTitleMatch {
                title: near_year[0].clone(),
                matched_via: MatchSource::TitleYear,
            }));
        }
    } else if exact_name.len() == 1 && filtered.len() == 1 {
        return TitleMatchOutcome::AutoMatched(Box::new(ResolvedTitleMatch {
            title: exact_name[0].clone(),
            matched_via: MatchSource::TitleYear,
        }));
    }

    let mut ranked: Vec<(i32, Title)> = filtered
        .into_iter()
        .enumerate()
        .map(|(idx, title)| (candidate_score(record, &title, idx), title))
        .collect();
    ranked.sort_by_key(|a| std::cmp::Reverse(a.0));
    let top: Vec<Title> = ranked.into_iter().take(5).map(|(_, t)| t).collect();

    let reason = if record.year.is_some() {
        format!(
            "Multiple possible matches for “{}” ({}); please pick one.",
            record.title,
            record.year.unwrap_or_default()
        )
    } else {
        format!(
            "Multiple possible matches for “{}” (missing release year); please confirm.",
            record.title
        )
    };

    TitleMatchOutcome::NeedsManualReview {
        candidates: top,
        reason,
    }
}

/// Resolution plan breaking an import batch into cached local hits, batched external IDs, and
/// fallback title+year searches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvePlan {
    pub already_resolved_locally: usize,
    pub external_id_batches: Vec<Vec<ExternalLookupKey>>,
    pub title_search_keys: Vec<String>,
    pub estimated_duration_secs: u64,
}

/// Plans how an [`ImportedTitleRecord`] slice will be resolved within API rate limits.
pub fn plan_resolution(
    records: &[ImportedTitleRecord],
    existing: &BTreeMap<TitleId, Title>,
    batch_size: usize,
) -> ResolvePlan {
    let clamped_batch = batch_size.clamp(1, MAX_RESOLVE_BATCH_SIZE);
    let mut already_resolved_locally = 0usize;
    let mut unique_external = BTreeSet::new();
    let mut title_search_keys = Vec::new();

    for rec in records {
        if match_against_local_store(rec, existing).is_some() {
            already_resolved_locally += 1;
            continue;
        }
        if let Some(imdb) = rec.external_ids.imdb_id.as_ref() {
            unique_external.insert(ExternalLookupKey {
                source: ExternalIdSource::ImdbId,
                id: imdb.clone(),
            });
        } else if let Some(tvdb) = rec.external_ids.tvdb_id {
            unique_external.insert(ExternalLookupKey {
                source: ExternalIdSource::TvdbId,
                id: tvdb.to_string(),
            });
        } else {
            title_search_keys.push(rec.source_key.clone());
        }
    }

    let ordered_keys: Vec<ExternalLookupKey> = unique_external.into_iter().collect();
    let external_id_batches: Vec<Vec<ExternalLookupKey>> = ordered_keys
        .chunks(clamped_batch)
        .map(|chunk| chunk.to_vec())
        .collect();

    let total_network_steps = external_id_batches.len() + title_search_keys.len();
    let spacing_gaps = total_network_steps.saturating_sub(1) as u64;
    let estimated_duration_secs = (spacing_gaps * RESOLVE_BATCH_SPACING_MS) / 1_000;

    ResolvePlan {
        already_resolved_locally,
        external_id_batches,
        title_search_keys,
        estimated_duration_secs,
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use crate::model::{TitleDetails, TitleStatus};

    use super::*;

    fn mk_title(id: TitleId, name: &str, year: Option<i32>, imdb: Option<&str>) -> Title {
        Title {
            tmdb_id: id.tmdb_id,
            kind: id.kind,
            name: name.to_string(),
            poster_path: None,
            status: TitleStatus::Ended,
            first_air_date: year.and_then(|y| NaiveDate::from_ymd_opt(y, 1, 1)),
            tint: None,
            details: TitleDetails {
                imdb_id: imdb.map(str::to_string),
                ..Default::default()
            },
        }
    }

    fn mk_record(
        key: &str,
        title: &str,
        year: Option<u16>,
        kind: Option<TitleKind>,
        imdb: Option<&str>,
        tvdb: Option<u64>,
    ) -> ImportedTitleRecord {
        ImportedTitleRecord {
            source_key: key.to_string(),
            kind,
            title: title.to_string(),
            year,
            external_ids: super::super::ExternalIds {
                tmdb_id: None,
                imdb_id: imdb.map(str::to_string),
                tvdb_id: tvdb,
            },
            status: None,
            rating: None,
            note: None,
            watched: Vec::new(),
            added_at: None,
        }
    }

    #[test]
    fn importing_500_titles_batches_into_budget_and_minutes() {
        let mut records = Vec::with_capacity(500);
        for i in 1..=500u64 {
            let (imdb, tvdb, kind) = if i % 2 == 0 {
                (
                    Some(format!("tt{:07}", 1_000_000 + i)),
                    None,
                    Some(TitleKind::Movie),
                )
            } else {
                (None, Some(80_000 + i), Some(TitleKind::Tv))
            };
            records.push(mk_record(
                &format!("row:{i}"),
                &format!("Title {i}"),
                Some(2020),
                kind,
                imdb.as_deref(),
                tvdb,
            ));
        }

        let plan = plan_resolution(&records, &BTreeMap::new(), MAX_RESOLVE_BATCH_SIZE);
        assert_eq!(plan.already_resolved_locally, 0);
        assert_eq!(plan.external_id_batches.len(), 50);
        assert!(plan.title_search_keys.is_empty());
        // 50 batched requests spaced out (~156 seconds = ~2.6 minutes, well under limits).
        assert!(plan.estimated_duration_secs < 180);
    }

    #[test]
    fn title_plus_year_auto_matches_unique_and_flags_ambiguous_for_manual_review() {
        let rec = mk_record(
            "row:dune",
            "Dune",
            Some(2021),
            Some(TitleKind::Movie),
            None,
            None,
        );
        let c1984 = mk_title(TitleId::movie(841), "Dune", Some(1984), None);
        let c2021 = mk_title(TitleId::movie(438631), "Dune", Some(2021), None);

        let exact = evaluate_title_year_candidates(&rec, &[c1984.clone(), c2021.clone()]);
        assert_eq!(
            exact,
            TitleMatchOutcome::AutoMatched(Box::new(ResolvedTitleMatch {
                title: c2021,
                matched_via: MatchSource::TitleYear,
            }))
        );

        let no_year_rec = mk_record(
            "row:dune2",
            "Dune",
            None,
            Some(TitleKind::Movie),
            None,
            None,
        );
        let c2021b = mk_title(TitleId::movie(438631), "Dune", Some(2021), None);
        let review = evaluate_title_year_candidates(&no_year_rec, &[c1984, c2021b]);
        match review {
            TitleMatchOutcome::NeedsManualReview { candidates, .. } => {
                assert_eq!(candidates.len(), 2);
            }
            other => panic!("expected NeedsManualReview, got {other:?}"),
        }
    }

    #[test]
    fn local_store_matches_by_imdb_before_network() {
        let mut store_map = BTreeMap::new();
        let show = mk_title(
            TitleId::tv(1396),
            "Breaking Bad",
            Some(2008),
            Some("tt0903747"),
        );
        store_map.insert(show.id(), show.clone());

        let rec = mk_record(
            "row:bb",
            "Breaking Bad",
            Some(2008),
            Some(TitleKind::Tv),
            Some("tt0903747"),
            Some(81189),
        );
        let resolved = match_against_local_store(&rec, &store_map).expect("local match");
        assert_eq!(resolved.title, show);
        assert_eq!(resolved.matched_via, MatchSource::ImdbId);
    }
}
