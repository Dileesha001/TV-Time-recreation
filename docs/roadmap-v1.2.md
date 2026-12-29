# Cue v1.2 Roadmap (Task 6.9)

Date: **2026-12-26**

These **three concrete v1.2 tasks** are grounded in findings from Beta 2, the cross-browser audit ([`docs/test-matrix.md`](test-matrix.md)), the legal check ([`docs/legal-check.md`](legal-check.md)), and Phase 5 follow-ups — not a speculative wish list.

---

## 1. Brand / App-Store Readiness & Signed Android Releases

- **Why:** Task 6.4 found existing `"Cue"` TV/movie apps on both Apple App Store (`"Cue: TV & Movie Tracker"`) and Google Play (`"Cue"` by *Signalcaster*), plus active **`CUE`** marks in Class 9/42. In addition, `.github/workflows/android-release.yml` currently outputs an unsigned APK unless keystore secrets are configured.
- **Scope:**
  - Complete a formal regional trademark clearance search (or select a distinctive backup brand name if publishing to app stores).
  - Generate an Android release keystore and configure GitHub repository secrets (`ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`) so tagged releases ship signed APKs.
  - Install and smoke-test the signed APK on a physical Android phone.
- **Done when:** a naming decision is recorded in `docs/decisions/` and tagged releases attach a verified signed `.apk`.

## 2. Automatic Debounced Background E2EE Sync & Quiet Status Indicator *(Code Complete)*

- **Why:** Right now, paired devices sync only when the user taps **Sync now** on `/sync`. Beta testers who use both phone and desktop benefit from hands-off synchronization without pop-ups or extra taps.
- **Scope:**
  - [x] Queue local store mutations automatically into `SyncOutbox` and debounce pushes (`~15 s` after changes, plus pull on app focus/online reconnect) whenever valid sync credentials exist (`SyncSchedulerState` in `crates/cue-core/src/sync.rs`, wired in `crates/cue-app/src/state.rs` and `screens/import.rs`).
  - [x] Show a subtle, calm inline status indicator (e.g. `Synced just now` / `3 queued` / `Offline` / `Sync retry pending`) on `/sync` and in **You**, hidden in Quiet mode when idle.
  - [x] Add unit tests in `cue-core` for debounce/focus throttle/backoff retry cap/quiet mode behavior.
- **Done when:** marking an episode watched on Device A appears automatically on Device B upon opening/focusing it online, with zero pop-ups and zero plaintext sent to `cue-api`. *(Verify live across two physical devices once D1 `cue-sync` is provisioned in Item #3.)*

## 3. Production D1 `cue-sync` Provisioning & Guided First-Run Import Card

- **Why:** The E2EE sync Worker endpoints pass local Wrangler + D1 E2E tests, and TV Time/Trakt/Letterboxd importers work cleanly, but live multi-device sync requires provisioning the Cloudflare D1 binding (`cue-sync`), and brand-new users landing on an empty **Next** (`/`) screen benefit from a single calm shortcut to import their existing history.
- **Scope:**
  - [ ] Provision Cloudflare D1 (`npx wrangler d1 create cue-sync`), apply `crates/cue-api/migrations/0001_sync.sql`, bind it in `crates/cue-api/wrangler.toml`, and verify live pairing between two real devices. *(Requires your Cloudflare account.)*
  - [x] Add one quiet, dismissible **Moving from another tracker?** import card inside the empty state of **Next** (`/`) routing directly to `/import` (no modal, no forced prompt, hidden in Quiet mode).
- **Done when:** two physical devices pair and sync end-to-end against production `cue-api`, and a first-time user can jump straight from empty **Next** to `/import` in one tap.
