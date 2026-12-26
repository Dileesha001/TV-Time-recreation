# Launch Posts Drafts (Task 6.6)

Ready-to-post, plain-language drafts for places where TV Time users look for calm, privacy-respecting replacements. Review links/wording and post manually — no automated posting or spam.

## Demo Screenshot / GIF Checklist (attach 3 shots)

1. **One-tap tick + Undo:** `Next` (`/`) screen showing the yellow round tick button and the Undo bar immediately after marking an episode watched.
2. **TV Time import:** `You → Import from another app` (`/import`) showing a synthetic TV Time CSV preview with matched/unmatched summary counts.
3. **Episode or Title detail:** Episode page showing synopsis, 5-star rating + emoji feeling, and post-rate TMDB community rating (or Title page with Where to watch).

---

## 1. r/TVTime

**Title:** I built Cue (v1.0) — a free, open-source, offline-first TV & movie tracker with TV Time CSV import

**Body:**
> I built **Cue** as a calm, no-account alternative for tracking shows and movies after exporting my history from TV Time.
>
> **Try it (web / installable PWA):** https://cue-app-d2i.pages.dev  
> **Source & v1.0 release:** https://github.com/Dileesha001/TV-Time-recreation/releases/tag/v1.0.0
>
> **What it is:**
> - **One-tap tracking + Undo:** tap the round yellow circle on `Next` to mark an episode watched immediately, no pop-ups.
> - **TV Time import (local only):** extract your TV Time GDPR ZIP and pick `tracking-prod-records*.csv` or `seen_episode*.csv` under **You → Import from another app**. Your CSV never leaves your browser.
> - **Also imports** Trakt, Letterboxd, and generic CSV, plus full Cue JSON/CSV backup & restore.
> - **Works offline:** data lives in your browser's IndexedDB (or local SQLite on the Android build).
> - **Calendar & `.ics` export**, stats, custom lists, episode notes/ratings, Light/Dark themes, and optional account-free E2EE sync (QR or short code).
> - Zero ads, zero tracking, zero paid tiers (MIT licensed).
>
> **What it is not:**
> - No social feed, comments, or friend profiles.
> - No streaming playback (it shows where to watch via JustWatch/TMDB).
> - No background push notifications (instead: an `"Airing today"` badge and `.ics` calendar export).
> - Because data is local by default, clearing browser storage wipes it unless you save a JSON backup or pair a second device.
>
> Metadata is from TMDB/OMDb/JustWatch (not endorsed or certified by TMDB). Happy to hear honest feedback or bugs!

---

## 2. r/selfhosted & r/SideProject

**Title:** Cue v1.0 — local-first TV & movie tracker in Rust (Dioxus WASM + Cloudflare Workers, no accounts, optional E2EE sync)

**Body:**
> Just tagged **v1.0.0** of **Cue**, an open-source local-first TV and movie tracker written in Rust.
>
> - **Live PWA:** https://cue-app-d2i.pages.dev
> - **Repo & release:** https://github.com/Dileesha001/TV-Time-recreation
>
> **Architecture:**
> - `cue-core`: pure domain logic, Up Next engine, undo, CSV/JSON/TV Time/Trakt/Letterboxd importers, ICS export, and `XChaCha20-Poly1305` + `HKDF-SHA256` + `Argon2id` sync crypto.
> - `cue-app`: Dioxus 0.7 WASM PWA storing everything in IndexedDB with Service Worker offline caching and self-hosted OFL fonts.
> - `cue-api`: stateless Cloudflare Worker proxy for TMDB/OMDb metadata + optional D1 opaque-blob sync backend.
> - `cue-sqlite`: native SQLite `Store` adapter for Android builds.
>
> **What it is / is not:** free, ad-free, tracker-free, no accounts, no analytics, MIT licensed. It is *not* a media server, social network, or background-push service — just a fast watchlist with one-tap episode ticks, clean backups, and optional client-encrypted sync.
>
> Install/import docs, privacy policy, and `THIRD_PARTY_LICENSES` are in the repo. Feedback welcome!

---

## 3. Lemmy / Show HN

**Title:** Show HN: Cue – A calm, local-first TV and movie tracker in Rust (WASM PWA, no accounts)

**Body:**
> Cue is an open-source (MIT) TV and movie tracker built in Rust + Dioxus 0.7 that runs as an offline-first PWA on Cloudflare Pages with a tiny Workers metadata proxy.
>
> - Live app: https://cue-app-d2i.pages.dev  
> - Code & docs: https://github.com/Dileesha001/TV-Time-recreation  
> - Release v1.0.0: https://github.com/Dileesha001/TV-Time-recreation/releases/tag/v1.0.0
>
> Core choices:
> - **Local-first by default:** watch history lives in IndexedDB (or SQLite on Android) with one-click JSON/CSV backup and monthly reminders.
> - **Clean migration:** local-only parsers for TV Time GDPR CSVs, Trakt, Letterboxd, and generic CSVs — files never get uploaded.
> - **Optional E2EE sync:** QR or 8-char `Argon2id`-wrapped pairing code; `XChaCha20-Poly1305` ciphertext blobs only in D1.
> - **What it is not:** no accounts, no social feed, no analytics/ads, no push notifications (uses `.ics` export + in-app badge).
> - **Zero-cost stack:** Cloudflare Pages + Workers free tier + TMDB API (non-commercial, with attribution).
>
> Built to be fast, accessible (WCAG AA Dark/Light, keyboard, reduced motion), and respectful of your attention. Curious what fellow self-hosters and ex-TV Time users think!
