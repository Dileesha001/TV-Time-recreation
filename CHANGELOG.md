# Changelog

All notable changes to Cue are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and Cue follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.2.0] - 2026-12-30

### Added
- **Automatic debounced background E2EE sync:** Pure `SyncSchedulerState` and `SyncScheduleConfig` in `cue-core` with 15 s debounce after local mutations, 30 s focus/online pull throttle, exponential retry backoff (capped at 5 min), and a quiet inline sync status indicator on `/sync` and **You** (hidden in Quiet mode when idle).
- **Live Cloudflare D1 `cue-sync` backend:** Provisioned production D1 database `cue-sync` (`APAC`), applied `0001_sync.sql`, and bound `SYNC_DB` in `crates/cue-api/wrangler.toml`.
- **Live sync verification script:** Added `scripts/verify-live-sync.mjs` testing full group create, opaque encrypted push, pairing grant/rendezvous/complete, device listing, pull without plaintext leakage, device revocation (`401`), and group wipe cleanup against production `cue-api`.
- **Guided first-run import card:** Dismissible, quiet shortcut card inside the empty **Next** (`/`) state linking directly to `/import` for TV Time, Trakt, Letterboxd, or CSV imports (hidden once titles are tracked, dismissed, or in Quiet mode).
- **Branding ADR (`0006`):** Recorded non-commercial `"Cue"` usage and the formal clearance / backup-name gate before any app-store or commercial launch (`docs/decisions/0006-branding.md`).
- **Post-v1.0 continuation checklist:** Added `temp_files/cue-post-v1-task-list.md`.

### Fixed
- **Android Release APK workflow:** Switched from deprecated `android-actions/setup-android@v3` legacy `tools` package to preinstalled `sdkmanager` and `dx bundle --android --release --package-types apk`.

## [1.0.0] - 2026-12-26

First public stable release of **Cue** — a fast, calm, local-first TV and movie tracker written in Rust.

### Added
- **Core tracking & Up Next:** One-tap yellow tick button with instant undo bar, automatic **Planned → Watching → Done** state transitions, gap detection, Season 0 specials ignored by default, ended-series rating page, and upcoming episode release countdowns.
- **Rich title & episode pages:** Synopses (visible before watching), 5-star ratings and emoji reaction feelings, TMDB community rating revealed after you rate, IMDb rating via OMDb, directors/writers/networks/main cast, and regional **Where to watch** providers via JustWatch/TMDB.
- **PWA & offline-first storage:** Installable web app on iOS, Android, and desktop backed by IndexedDB (`cue-db`), Service Worker app-shell/image/API caching with stamped cache versions, crash recovery overlay with offline JSON export, and monthly/low-storage reminders.
- **Two-pane desktop UI & themes:** Responsive layout from `360px` phones to `1440px` desktops, Dark/Light/System themes meeting WCAG AA contrast, keyboard navigation, reduced-motion support, Quiet mode, and self-hosted OFL fonts.
- **Discover, Calendar, Stats & Custom Lists:** Trending browser, weekly air-date calendar with `"Airing today"` indicator and `.ics` export, watch-time stats/genre breakdown/yearly recap, reorderable custom lists, and episode/season notes.
- **Importers & backups:** Full Cue JSON/CSV export and restore plus local-first importers for **TV Time** (GDPR CSV formats), **Trakt**, **Letterboxd**, and **generic CSV** with batched TMDB resolution and resumable import sessions.
- **Account-free E2EE sync (optional):** Client-side `XChaCha20-Poly1305` encryption, `HKDF-SHA256` key derivation, `Argon2id`-wrapped short pairing codes (`XXXX-XXXX`), QR code SVG pairing, device revocation, deterministic LWW merge + tombstones, and Cloudflare D1 opaque-blob backend (`cue-api`).
- **Native SQLite & Android build pipeline:** `cue-sqlite` `Store` adapter backed by `rusqlite 0.44` (`libsqlite3-sys 0.41.0`) and GitHub Actions APK release workflow (`.github/workflows/android-release.yml`).
- **Documentation & legal compliance:** `README.md`, install/import/FAQ guides, plain-language `PRIVACY.md`, `CONTRIBUTING.md`, `docs/test-matrix.md`, `docs/legal-check.md`, `docs/monitoring.md`, `docs/maintenance.md`, `docs/roadmap-v1.2.md`, and generated `THIRD_PARTY_LICENSES`.

### Fixed
- **Cross-browser reliability (6.2):** Synchronous IndexedDB transaction completion attachment (`TxCompletion`) preventing Safari/iOS/Firefox commit races, Service Worker `/api/sync/` bypass and offline asset error handling, deferred blob URL revocation for Safari/iOS/Firefox downloads, `100dvh`, `viewport-fit=cover` safe-area insets, `-webkit-backdrop-filter`, and narrow-screen layout rules.
- **Security audit:** Upgraded `rusqlite` to `0.44` (`libsqlite3-sys 0.41.0`) resolving `RUSTSEC-2026-0459` (`CVE-2026-119375`).
