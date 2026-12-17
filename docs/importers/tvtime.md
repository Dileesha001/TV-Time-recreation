# TV Time GDPR Export Format Notes

Last documented: **2026-12-17**

TV Time GDPR data exports (requested from TV Time account settings before migration) are delivered as a ZIP archive containing one or more CSV files depending on when the account's export was generated. Because Cue uses a browser-local architecture and never uploads personal export files to any server, users extract the CSV files locally and select them in Cue's Importer.

> **Privacy rule:** All test fixtures in `crates/cue-core/tests/fixtures/` are 100% synthetic and anonymised (no real user IDs, emails, IPs, or personal viewing histories).

---

## Format A: Single-table DynamoDB dump (`tracking-prod-records.csv` / `tracking-prod-records-v2.csv`)

Modern TV Time GDPR archives pack all tracking entities into a single sparse table CSV where different entity types share columns.

### Identifying columns and row prefixes
- Key/type markers:
  - `tracking-stats` — aggregate account summary row (ignored during import).
  - `user-series-<tvdb_id>` (`entity_type = series`) — tracked show metadata and library status.
  - `watch-episode-<id>` (`entity_type = watch`) — individual watched episode actions.
  - `user-movie-<id>` / `watch-movie-<id>` (`entity_type = movie`) — tracked or watched movies.
- Typical columns read by Cue:
  - `uuid` / `pk` / `entity_type`
  - `s_id` / `series_id` / `tv_show_id` — TheTVDB series identifier (sometimes formatted by spreadsheet tools in scientific notation such as `3.71572E+05`)
  - `series_name` / `tv_show_name` / `movie_name` — RFC-4180 quoted strings (titles frequently contain commas)
  - `episode_season_number` / `season` (Season `0` denotes specials)
  - `episode_number` / `episode`
  - `is_followed`, `is_for_later`, `is_archived`, `status`
  - `created_at` / `updated_at` — ISO-8601 strings or Unix timestamps in seconds/milliseconds/microseconds (e.g. `1.7000001E+15`)
  - Optional Go-map literal strings (`map[series_id:... season:... episode:...]`) when nested columns are exported verbatim.

---

## Format B: Normalized table CSVs (`seen_episode.csv`, `seen_episode_latest.csv`, `followed_tv_show.csv`)

Older or companion GDPR archives split entities into flat per-table CSV files.

### Typical columns
- `tv_show_id` (TheTVDB show ID)
- `tv_show_name` (show title)
- `episode_season_number` (integer season; `0` for specials)
- `episode_number` (integer episode)
- `created_at` / `updated_at` (ISO-8601 UTC timestamp, `YYYY-MM-DD HH:MM:SS`, or Unix timestamp)
- Optional state flags: `is_for_later`, `is_archived`, `is_followed`, `status`

---

## How Cue maps TV Time fields

| TV Time input | Cue domain mapping |
| --- | --- |
| `tv_show_id` / `s_id` | Stored as `ExternalIds.tvdb_id`, resolved in batches via `/api/resolve?ids=tvdb:...` (cached on Worker/KV and client) -> TMDB TV `TitleId` |
| `is_for_later = true` | `TrackingState::Planned` |
| `is_archived = true` | `TrackingState::Paused` |
| `is_followed = true` | `TrackingState::Watching` |
| Season `0` episodes | Preserved as Season `0` specials on watch history (ignored by Up Next queue per blueprint) |
| Duplicate episode rows with distinct timestamps | Preserved as separate `WatchedEpisode` rewatch records |
| Unparseable/incomplete rows | Recorded in `ExternalImportReport.skipped` (never aborting the entire file) |
| Existing Cue titles | Matched first without overwriting existing local status, rating, or note unless user explicitly selects **Overwrite conflicting fields** |
