# Import & Backup Guide

Cue reads export files **directly on your device**. Your CSV, JSON, or ZIP history files are never uploaded to a server; only anonymous external title IDs or search terms are resolved via the API proxy to fetch TMDB show/movie metadata.

Open the importer from **You → Import from another app** (route `/import`).

## Supported Sources

### 1. TV Time

1. Request your GDPR data export from TV Time account settings and download the ZIP archive.
2. Extract the archive locally and locate your CSV file(s):
   - Modern single-table export: `tracking-prod-records.csv` or `tracking-prod-records-v2.csv`
   - Older normalized exports: `seen_episode.csv`, `seen_episode_latest.csv`, or `followed_tv_show.csv`
3. In Cue, go to **You → Import from another app**, select **TV Time**, and pick the extracted CSV file(s).
4. Cue preserves Season `0` specials in watch history (ignored by **Next**), keeps distinct rewatch timestamps, and maps statuses (`is_for_later` → **Planned**, `is_archived` → **Paused**, `is_followed` → **Watching**).

For column-level format details, see [docs/importers/tvtime.md](importers/tvtime.md).

### 2. Trakt

1. Export your Trakt history/watchlist/ratings (JSON or CSV).
2. In **You → Import from another app**, choose **Trakt** and select your exported file.
3. Watched episodes, movies, watchlist items, and ratings are mapped into your local library.

### 3. Letterboxd

1. In Letterboxd, go to **Settings → Data → Export Your Data** and extract the downloaded ZIP.
2. Select your `diary.csv`, `watched.csv`, or `watchlist.csv` file under **Letterboxd** in Cue's importer.
3. Movies, watch dates, ratings, and watchlist entries are imported locally.

### 4. Generic CSV

Use any UTF-8 CSV containing a header row. Cue detects common column names (case-insensitive), including:

- Title: `title`, `name`, `series_name`, `movie_name`, `show`
- Media type (optional): `kind`, `type`, `media_type` (`tv` or `movie`)
- External IDs (optional): `tmdb_id`, `imdb_id`, `tvdb_id`
- Year (optional): `year`, `release_year`
- Episode fields (for TV): `season` / `episode_season_number`, `episode` / `episode_number`
- Watch date (optional): `watched_at`, `date`, `created_at`, `updated_at` (ISO-8601, `YYYY-MM-DD`, or Unix timestamps)
- Status / rating / note (optional): `status`, `rating`, `note`

### 5. Cue Backup & Restore (JSON / CSV)

To move your full Cue library or restore after clearing browser data:

1. On the source device, go to **You → Backup & restore** and tap **Export JSON** (full backup including lists, ratings, notes, and settings) or **Export CSV** (portable watch-history spreadsheet).
2. On the destination device, go to **You → Backup & restore**, select the saved `.json` or `.csv` file, review the preview counts, and confirm import.

## Conflict Rules, Batching & Resuming

- **Safe default:** Existing local statuses, ratings, and notes are **kept** unless you explicitly choose **Overwrite conflicting fields**.
- **Batched resolution:** Large imports (for example, 500+ shows) resolve external IDs in small batches so they stay within free-tier API limits.
- **Resumable sessions:** Your import cursor is saved locally. If you close the tab or lose connection mid-import, reopen **You → Import from another app** to continue from where you left off.
- **Unmatched & skipped rows:** Rows that cannot be auto-matched or are malformed never abort the import. Cue reports them clearly so you can review or add any ambiguous titles manually.

## After Importing

- Open **Next** (`/`) to verify your active queue.
- Open **Library** (`/library`) to spot-check **Watching**, **Planned**, **Paused**, and **Done** counts.
- Export a fresh **Cue JSON backup** once your import is complete.
