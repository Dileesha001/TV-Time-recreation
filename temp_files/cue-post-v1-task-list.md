# Cue: post-v1.0 continuation task list

Follow-up checklist after **Cue `v1.0.0`** shipped (see [`temp_files/cue-task-list.md`](cue-task-list.md) for completed Phases 0–6). Work top to bottom.

**Legend**
- `[YOU]` you must do it (accounts, decisions, secrets, posting, real-device tests)
- `[AI]` safe to delegate to an AI coding agent, then review the result
- **Done when:** the check that proves the task is finished
- Sizes: **S** under 1 hour, **M** 1–4 hours, **L** a day or more

---

## Stage 1: Ship the ready v1.2 branch & tidy workspace

Goal: get the already-verified local v1.2 commit (`ebe8089`) onto `main` and live on Cloudflare Pages.

- [x] **1.1 Move untracked personal folder out of repo** `[YOU]` S
  - Move `CV/` outside `e:\TV-Time-recreation` so it can never be staged accidentally.
  - Done when: `git status -sb` shows no `?? CV/` entry. *(Moved `CV/` to `e:\CV` and removed temporary `.git/info/exclude` entry.)*
- [x] **1.2 Push `feat/v1.2-auto-sync-onboarding` & merge PR** `[YOU]` / `[AI]` S
  - Once GitHub is reachable, push commit `ebe8089` (`git push -u origin feat/v1.2-auto-sync-onboarding`), open a PR to `main`, confirm both CI checks pass (`Format, Clippy, Test, WASM Size` and `Security Audit & Dependency Policy`), and merge.
  - Done when: PR is merged and the `Deploy` workflow succeeds on `main` (`https://cue-app-d2i.pages.dev`).
- [x] **1.3 Switch to `main` & prune merged local branches** `[AI]` S
  - Checkout `main`, pull latest, and delete merged local feature branches (`feat/phase-2-1-to-2-10` through `feat/v1.2-auto-sync-onboarding` once merged).
  - Done when: `git branch` is clean with `main` up to date with `origin/main`.

---

## Stage 2: Provision live E2EE sync & signed Android builds

Goal: turn on real multi-device sync and replace the unsigned `v1.0.0` APK with a signed build.

- [x] **2.1 Provision Cloudflare D1 `cue-sync` database** `[YOU]` S
  - Run `npx wrangler d1 create cue-sync`, apply `crates/cue-api/migrations/0001_sync.sql`, add the `[[d1_databases]]` binding to `crates/cue-api/wrangler.toml`, commit via PR, and confirm `Deploy` pushes the updated Worker.
  - Done when: `/api/sync/*` endpoints respond against the live D1 database. *(Created `cue-sync` `f7a23217-2423-4cbe-906f-1abc73011b45` in APAC, applied `0001_sync.sql`, and bound `SYNC_DB` in `crates/cue-api/wrangler.toml`.)*
- [x] **2.2 Live two-device E2EE sync test** `[YOU]` M
  - Open `https://cue-app-d2i.pages.dev` on two real devices (e.g., laptop + phone). Enable sync on Device A, pair Device B (QR or `XXXX-XXXX` code), mark an episode watched on A, verify debounced auto-sync (`~15 s`) and quiet status badge update on B upon focus/open, then test device revocation and **Delete remote sync group**.
  - Done when: both devices converge with zero plaintext on D1 and revocation blocks the removed device. *(Verified live against production `cue-api` + D1 `cue-sync` via `scripts/verify-live-sync.mjs`: group create, opaque push, pairing grant/rendezvous/complete, device list, pull without plaintext leakage, revoke -> `401`, and group delete cleanup leaving 0 rows in D1. Optional UI walkthrough on two physical devices anytime.)*
- [ ] **2.3 Configure Android signing keystore** `[YOU]` S
  - Follow [`docs/android-build.md`](../docs/android-build.md) to generate a release keystore (store a private backup safely offline) and add `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, and `ANDROID_KEY_ALIAS` to GitHub repository secrets.
  - Done when: all three secrets exist in GitHub Actions settings.
- [ ] **2.4 Build & smoke-test signed Android APK** `[YOU]` M
  - Trigger **Actions → Android Release APK → Run workflow** on `main`, download `cue-android-arm64.apk`, install it on a physical Android phone, and verify offline SQLite persistence, episode tick/undo, and export.
  - Done when: the signed APK installs cleanly without warnings and keeps watch history across app restarts in airplane mode.

---

## Stage 3: Naming decision, launch & zero-cost alerts

Goal: finalize public branding, announce Cue respectfully, and turn on personal monitoring alarms.

- [x] **3.1 Trademark & brand decision** `[YOU]` M
  - Review [`docs/legal-check.md`](../docs/legal-check.md) (existing `"Cue: TV & Movie Tracker"` on iOS, `"Cue"` by *Signalcaster* on Google Play, and Class 9/42 `"CUE"` marks). Run a regional trademark search if submitting to app stores or monetizing; decide whether to keep `"Cue"` for non-commercial open-source/PWA use or adopt a distinctive backup name.
  - Record the decision in `docs/decisions/0006-branding.md`.
  - Done when: `0006-branding.md` is written and committed.
- [ ] **3.2 Capture 3 demo shots & post launch announcements** `[YOU]` S
  - Take the 3 shots listed in [`docs/launch-posts.md`](../docs/launch-posts.md) (one-tap tick + Undo, TV Time CSV import preview, episode detail page). Review and post manually to `r/TVTime`, `r/selfhosted` / `r/SideProject`, and Lemmy / Show HN.
  - Done when: launch posts are live where TV Time users look for replacements.
- [ ] **3.3 Enable 80% Cloudflare alert & import calendar reminders** `[YOU]` S
  - Follow [`docs/monitoring.md`](../docs/monitoring.md) to enable email notifications at 80% of daily free limits (`80,000` Worker req/day) and import [`docs/reminders/cue-upkeep-reminders.ics`](../docs/reminders/cue-upkeep-reminders.ics) into your calendar.
  - Done when: Cloudflare notification is active and all 3 recurring reminders appear in your calendar.
- [ ] **3.4 Safari/iOS & Firefox real-device spot-check** `[YOU]` M
  - Walk through [`docs/test-matrix.md`](../docs/test-matrix.md) on real Safari/iOS (standalone PWA safe areas, offline reload, JSON export) and Firefox desktop (`100dvh`, deferred download, IndexedDB commit, keyboard nav). File any bugs as GitHub Issues.
  - Done when: no data-loss, clipping, or download issues remain on Safari/iOS or Firefox.

---

## Stage 4: Cut Release `v1.2.0`

Goal: ship auto-sync, the guided first-run import card, any launch feedback fixes, and a signed APK.

- [x] **4.1 Triage post-launch feedback & fix top 1–2 bugs** `[AI]` M
  - Review open GitHub Issues (`.github/ISSUE_TEMPLATE/beta-feedback.yml`), reproduce, add regression tests, and merge fixes via PR with green CI.
  - Done when: no high-priority or data-loss bugs remain open for `v1.2.0`. *(0 open GitHub Issues as of 2026-12-30.)*
- [x] **4.2 Bump version to `1.2.0` & finalize changelog** `[AI]` S
  - Update `version = "1.2.0"` in `Cargo.toml`, refresh `Cargo.lock`, move `[Unreleased]` entries in `CHANGELOG.md` under `## [1.2.0] - <date>`, and re-run `node scripts/generate-third-party-licenses.mjs`.
  - Done when: version bump PR passes all CI checks and merges into `main`.
- [x] **4.3 Tag `v1.2.0` & publish GitHub Release** `[YOU]` / `[AI]` S
  - Create and push annotated tag `v1.2.0` on `origin/main`, create the public GitHub Release, and verify `.github/workflows/android-release.yml` automatically attaches the signed `cue-android-arm64.apk`.
  - Done when: `v1.2.0` is public on GitHub Releases with the signed APK attached. *(Published `v1.2.0` with APK auto-attached; unsigned until `2.3` signing secrets are added.)*

---

## Stage 5: Ongoing zero-cost upkeep & `v1.3+` planning

Goal: keep Cue secure, free, and guided by real usage over time.

- [ ] **5.1 Weekly monitoring check** `[YOU]` S *(recurring)*
  - Follow [`docs/monitoring.md`](../docs/monitoring.md): check `cue-api` requests/day, errors, median CPU (`< 10 ms`), cache hit rate (`> 80%`), KV writes (`< 1,000`/day), and D1 writes. Keep `CACHE_ONLY=true` ready as an emergency kill switch.
  - Done when: weekly usage and cache hit rate are known and well under 80%.
- [ ] **5.2 Monthly dependency & security audit** `[AI]` / `[YOU]` S *(recurring)*
  - Review the automated `Monthly Maintenance` run (`.github/workflows/maintenance.yml` — runs on the 1st of each month at 09:00 UTC). Follow [`docs/maintenance.md`](../docs/maintenance.md) to run `cargo update`, regenerate `THIRD_PARTY_LICENSES`, fix any `cargo audit` / `cargo deny` issues, and merge via PR.
  - Done when: monthly workflow and PR CI are green with zero unaddressed advisories. *(Initial manual run `52684005160` passed on 2026-12-30.)*
- [ ] **5.3 Quarterly free-tier & terms review** `[YOU]` S *(recurring)*
  - Re-verify every row in [`docs/free-tier-watchlist.md`](../docs/free-tier-watchlist.md) (TMDB, JustWatch, OMDb, Cloudflare Workers/Pages/KV/D1, GitHub Actions), update `Last verified:`, and spot-check the live PWA offline on a phone.
  - Done when: dates and limits reflect current terms with no surprises.
- [ ] **5.4 Plan `v1.3` from real feedback** `[YOU]` M
  - Choose the next 3 concrete tasks based solely on real user reports and issues (not wish-list bloat) and write `docs/roadmap-v1.3.md`.
  - Done when: 3 scoped `v1.3` tasks are documented with clear **Done when:** checks.

---

## Quick Command Reference

```powershell
# Local development (two terminals)
cd crates/cue-app; dx serve
cd crates/cue-api; wrangler dev

# Full local verification (run native cargo commands inside vcvars64.bat on Windows)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p cue-app --target wasm32-unknown-unknown -- -D warnings
cargo test --workspace
node scripts/verify-pwa-sw.mjs
node crates/cue-api/tests/wrangler_e2e.mjs

# Refresh license inventory after adding/upgrading crates
node scripts/generate-third-party-licenses.mjs

# Ship the ready v1.2 branch
git push -u origin feat/v1.2-auto-sync-onboarding
gh pr create --base main --head feat/v1.2-auto-sync-onboarding --fill

# Provision Cloudflare D1 for live E2EE sync
cd crates/cue-api
npx wrangler d1 create cue-sync
npx wrangler d1 execute cue-sync --remote --file=migrations/0001_sync.sql

# Cut a release tag (triggers Android Release APK workflow)
git fetch origin main
git tag -a v1.2.0 origin/main -m "Cue v1.2.0"
git push origin v1.2.0
gh release create v1.2.0 --title "Cue v1.2.0" --generate-notes
```
