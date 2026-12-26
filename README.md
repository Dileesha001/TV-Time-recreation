# Cue

Cue is a fast, calm, local-first TV and movie tracker written in Rust. It keeps your watch list on your own device, works offline, lets you mark episodes watched in one tap without forced pop-ups or ads, and exports your full history at any time.

**Live app:** <https://cue-app-d2i.pages.dev>

## What Cue Is — and Is Not

- **Is:** free, open source, local-first, offline-capable, installable as a PWA (with an optional Android APK build), account-free, ad-free, and tracker-free.
- **Is not:** a streaming service, a social network, or an account-locked cloud database. Your history stays on your device unless you explicitly enable optional end-to-end encrypted (E2EE) sync or export a backup.

## Key Features

- **One-tap tracking & undo:** mark episodes or movies watched immediately with a yellow round tick button and instant undo bar.
- **Up Next & Caught up:** automatically tracks the next aired episode per show, handles gaps, skips Season 0 specials by default, detects ended series (with an overall rating page), and shows release dates for upcoming episodes.
- **Rich title & episode pages:** synopses, IMDb/TMDB ratings (community rating reveals after you rate), directors, writers, networks, main cast, and regional **Where to watch** providers.
- **Discover, Calendar & ICS:** browse trending titles, view a weekly air-date calendar with an `"Airing today"` badge, and export an `.ics` calendar file.
- **Stats, custom lists & notes:** watch time totals, genre breakdown, yearly recap, reorderable custom lists, and episode/season ratings & notes.
- **Offline-first & data ownership:** IndexedDB in browsers (SQLite on native Android), full JSON/CSV backup and restore, and low-storage / monthly backup reminders.
- **Importers:** bring your history from **TV Time**, **Trakt**, **Letterboxd**, or any **generic CSV**, with batched TMDB resolution and resume-after-refresh support.
- **Account-free E2EE sync (optional):** pair devices via QR code or short pairing code (`XXXX-XXXX`). Data is encrypted on your device with `XChaCha20-Poly1305` before leaving it.
- **Accessible & calm UI:** Dark, Light, and System themes meeting WCAG AA contrast, keyboard navigation, reduced-motion support, Quiet mode, and self-hosted fonts.

## Guides & Documentation

- [Install Guide (iOS, Android, Desktop)](docs/install.md)
- [Import & Backup Guide (TV Time, Trakt, Letterboxd, CSV)](docs/import.md)
- [FAQ & Troubleshooting](docs/faq.md)
- [Privacy Policy](PRIVACY.md)
- [Contributing Guide](CONTRIBUTING.md)
- [Android APK Build Guide](docs/android-build.md)
- [Changelog](CHANGELOG.md)
- [Cross-Browser Fix & Test Matrix](docs/test-matrix.md)
- [Legal Check & Attribution Audit](docs/legal-check.md)
- [Zero-Cost Monitoring Runbook](docs/monitoring.md)
- [Maintenance Routine](docs/maintenance.md)
- [v1.2 Roadmap](docs/roadmap-v1.2.md)
- [Free-Tier Watchlist](docs/free-tier-watchlist.md)
- Architecture Decision Records: [Stack](docs/decisions/0001-stack.md) · [UI Spike](docs/decisions/0002-ui-spike.md) · [API Host](docs/decisions/0003-api-host.md) · [Sync](docs/decisions/0004-sync.md) · [Notifications](docs/decisions/0005-notifications.md)

## Repository Structure

| Path | Responsibility |
| --- | --- |
| `crates/cue-core` | Pure domain model, `Store` trait, Up Next engine, watch/undo, progress, calendar/ICS, stats, lists, export/import, importers, and E2EE sync cryptography |
| `crates/cue-tmdb` | TMDB / OMDb / watch-provider DTOs and domain mapping |
| `crates/cue-api` | Cloudflare Worker API proxy, edge cache, abuse caps, response trimming, and optional D1 opaque-blob sync endpoints |
| `crates/cue-sqlite` | Native SQLite `cue_core::Store` implementation for Android/mobile builds |
| `crates/cue-app` | Dioxus web/PWA frontend (IndexedDB storage, Service Worker, offline shell, routing, styles, self-hosted fonts) |
| `scripts/` | Build and audit helpers (`generate-sw-manifest.mjs`, `verify-pwa-sw.mjs`, `generate-third-party-licenses.mjs`) |

## Quickstart (Local Development)

Prerequisites: Rust stable (`wasm32-unknown-unknown` target), [`dioxus-cli`](https://dioxuslabs.com/learn/0.7/) (`dx`), Node.js 22+, and `wrangler` (for the API Worker).

```bash
# Run workspace checks and tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
node scripts/verify-pwa-sw.mjs

# Run the web app locally
cd crates/cue-app
dx serve

# Run the Cloudflare Worker API locally (in a separate terminal, with .dev.vars)
cd crates/cue-api
wrangler dev
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the full contributor workflow and PR checklist.

## Attribution

This product uses TMDB and the TMDB APIs but is not endorsed, certified, or otherwise approved by TMDB.

- **Catalog metadata & images:** [The Movie Database (TMDB)](https://www.themoviedb.org/)
- **Watch providers:** [JustWatch](https://www.justwatch.com/) via TMDB
- **Optional IMDb ratings:** [OMDb API](https://www.omdbapi.com/)
- **Typography:** self-hosted **Bricolage Grotesque** and **Atkinson Hyperlegible Next** (SIL Open Font License 1.1)

## License

Cue is licensed under the [MIT License](LICENSE). Third-party crate, font, and data attributions are listed in [THIRD_PARTY_LICENSES](THIRD_PARTY_LICENSES).
