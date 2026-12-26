# Privacy Policy

Effective date: **2026-12-26**

Cue is built to respect your privacy by default. In plain language:

- **No accounts.** You never give us your name, email address, or password.
- **No analytics or tracking.** Cue contains zero ad scripts, analytics SDKs, session recorders, or third-party tracking cookies.
- **No ads and nothing sold.** We do not sell, rent, or share user data.

## Data Stored on Your Device

Your watch list, watched episode timestamps, ratings, notes, custom lists, preferences, recent searches, and cached metadata are stored locally on your device in your browser's **IndexedDB** (`cue-db`) and **`localStorage`** (or a local **SQLite** file on native Android builds).

## Network Requests

When you search for titles, browse Discover, load episode details, or refresh airing dates, Cue contacts our Cloudflare Worker API proxy (`cue-api.cue-api.workers.dev`), which fetches public catalog metadata from:

- **TMDB** (The Movie Database) — titles, episodes, cast, crew, watch providers, and images
- **OMDb API** — optional IMDb rating lookups

Your personal watch history, ratings, notes, and imported CSV/JSON files are **never** uploaded during catalog lookups or imports. Only anonymous title IDs, search queries, and region codes are sent. Images are loaded directly from `image.tmdb.org`.

Like any web host or CDN, Cloudflare and TMDB/image hosts may process standard network metadata (such as your IP address and request timestamp) to deliver responses and prevent abuse. Cue itself does not log or store personal viewing history on the proxy.

## Optional Encrypted Sync

If you choose to pair devices via **You → Encrypted sync** (`/sync`):

- Your watch data is encrypted **on your device** using `XChaCha20-Poly1305` before it leaves your browser or phone.
- Our optional Cloudflare D1 sync backend stores only opaque encrypted blobs, random group/device identifiers, and SHA-256 hashes of device bearer tokens.
- Short pairing codes wrap the sync key using `Argon2id` and expire automatically after a short window or 3 failed attempts.
- The server operator cannot read your shows, episodes, ratings, or notes.

## Your Controls (Export & Delete)

- **Export:** go to **You → Backup & restore** and choose **Export JSON** or **Export CSV** at any time, even offline.
- **Delete local data:** go to **You → Danger zone** to clear all local data on your device, or clear site data in your browser settings.
- **Revoke or delete synced data:** go to **You → Encrypted sync** (`/sync`) to revoke any paired device or permanently delete your remote encrypted sync group from the server.

## Changes to This Policy

Because Cue is open source, any future change to network behavior or data handling is reviewed publicly in the repository and updated in this file with a new effective date.
