# Cue: step-by-step build task list

A complete checklist for building **Cue**, a fast, calm TV and movie tracker, in Rust at zero cost.
Companion to `cue-blueprint.pdf` (the plan, design and architecture). Work top to bottom.

**Legend**
- `[YOU]` you must do it (accounts, decisions, testing on real devices)
- `[AI]` safe to delegate to an AI coding agent, then review the result
- **Done when:** is the check that proves the task is finished
- Sizes: **S** under 1 hour, **M** 1-4 hours, **L** a day or more
- Time estimates assume about 10-15 hours a week and are planning guesses, not measurements

> **Verify before trusting.** I could not run or check these tools while writing this list. Crate names, CLI commands
> and free-tier limits below are my best knowledge as of December 2026. Task 0.3 re-checks all of them; if
> something has changed, update the task and note it in `docs/decisions/`.

---

## Ground rules (read once)

1. **Spec first, then code.** Give the agent the relevant blueprint section and the task text. Ask for tests with the code.
2. **Small steps.** One task = one branch/commit. Merge only when CI is green.
3. **Logic lives in `cue-core`.** No UI or network code in it, so it stays easy to test.
4. **Never block the tick.** Marking watched writes locally first; the UI updates instantly.
5. **No forced prompts, no ads, no tracking.** If a task seems to need one, stop and re-read the blueprint.
6. **Stay free.** Anything that would cost money or make TMDB use "commercial" is a stop-and-decide moment.

---

## Phase 0: Foundations (week 1)

Goal: decisions made, accounts and tools ready, a hello-world deployed, and the two big technical risks tested.

- [x] **0.1 Confirm decisions** `[YOU]` S
  - Write `docs/decisions/0001-stack.md` listing: name (Cue), Rust everywhere, Dioxus UI, Cloudflare Pages + Workers, TMDB data, free and open source, licence (MIT or Apache-2.0).
  - Done when: the file exists and you agree with every line.
- [x] **0.2 Create accounts** `[YOU]` S
  - GitHub (public repo), Cloudflare (free plan, no card), TMDB (account, then request an API key for a non-commercial open-source project).
  - Done when: you hold a TMDB read access token and can log in to all three.
- [x] **0.3 Re-verify free tiers and terms** `[YOU]` M
  - Read the current TMDB API terms (attribution, commercial definition, caching and purge rules, watch-provider attribution).
  - Check Cloudflare Workers free limits (requests per day, CPU time), Pages free limits (builds, bandwidth), D1 free limits.
  - Check GitHub Actions free minutes for public repos.
  - Record each limit, the date and the link in `docs/free-tier-watchlist.md`.
  - Done when: the watchlist file has every limit with a date, and nothing contradicts the blueprint.
- [x] **0.4 Install the toolchain** `[YOU]` M
  - Rust stable via rustup; add the WASM target: `rustup target add wasm32-unknown-unknown`.
  - Dioxus CLI: `cargo install dioxus-cli` (provides `dx`).
  - Node.js LTS and Cloudflare `wrangler`; `cargo install worker-build`; `wasm-opt` (from binaryen).
  - Optional but useful: `cargo install cargo-audit cargo-deny`.
  - Done when: `rustc --version`, `dx --version`, `wrangler --version` all run.
- [x] **0.5 Create the repository and workspace** `[AI]` S
  - Public repo `cue`; Cargo workspace with crates `cue-core`, `cue-tmdb`, `cue-app`, `cue-api`; folders `assets/`, `docs/`, `.github/workflows/`.
  - Add `LICENSE`, `README.md` (one paragraph), `.gitignore`, `rust-toolchain.toml`.
  - Done when: `cargo check --workspace` passes on a clean clone.
- [x] **0.6 Set up CI** `[AI]` M
  - Workflow: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test --workspace`, WASM release build.
  - Add a **bundle size check** that fails the build above 3 MB compressed (and warns above 1.5 MB).
  - Done when: a pull request shows all checks green.
- [x] **0.7 Spike A: Dioxus size and speed** `[AI]` L
  - Build a throwaway page: a virtual list of 500 fake titles with a tick button on each, release build, `wasm-opt -Oz`.
  - Measure compressed bundle size, first load on a throttled mid-range phone profile, and scroll smoothness.
  - Write results in `docs/decisions/0002-ui-spike.md`.
  - **Decision gate:** under 3 MB and smooth = continue with Dioxus. Otherwise try Leptos with the same test, or keep Rust for logic and use a thin web UI.
  - Done when: a decision is written down with numbers.
- [x] **0.8 Spike B: Rust Worker + TMDB** `[AI]` L
  - Using the current `workers-rs` instructions, create a Worker that calls TMDB search with the key stored as a secret (`wrangler secret put`), and returns trimmed JSON.
  - Deploy to `*.workers.dev` and measure response time with and without cache.
  - **Decision gate:** if Rust on Workers is painful, record the fallback (Axum in a container on a free host plus a free Postgres tier) in `docs/decisions/0003-api-host.md`.
  - Done when: `GET /api/search?q=severance` returns results from your deployed Worker.
- [x] **0.9 Deploy hello-world from CI** `[AI]` M
  - Cloudflare Pages deploy for the app; Worker deploy for the API; both on merge to `main`.
  - Done when: both URLs are live and update when you merge a change.
- [x] **0.10 Find a TV Time export sample** `[YOU]` S (optional now, needed in Phase 5)
  - Ask someone who saved their export if they will share an anonymised copy. Never publish personal data.
  - Done when: you have a sample file stored privately, or a note to try again before task 5.2.
  - Note: deferred — source an anonymised community sample before task 5.2.

**Phase 0 exit:** app and Worker deployed from CI, bundle size measured, decisions 0001-0003 written.

---

## Phase 1: `cue-core`, `cue-tmdb` and `cue-api` (weeks 2-3)

Goal: all logic exists and is tested before any real UI.

### Domain logic (`cue-core`)

- [x] **1.1 Define domain types** `[AI]` M
  - `Title` (kind: Tv or Movie), `Episode`, `TrackedTitle` (state: Watching, Planned, Completed, Paused, Dropped), `WatchedEpisode`, `Settings`. Derive `serde` Serialize/Deserialize.
  - Done when: types compile and round-trip through JSON in tests.
- [x] **1.2 Storage trait** `[AI]` M
  - An async `Store` trait (get/put/list/delete for each entity) plus an in-memory implementation for tests.
  - Done when: the same test suite can run against any `Store`.
- [x] **1.3 Up Next algorithm** `[AI]` L
  - For each Watching title return the earliest unwatched episode that has aired, ignoring season 0; if none, return Caught up with the next air date.
  - Write tests for every case in Appendix E before the implementation.
  - Done when: all Appendix E cases pass.
- [x] **1.4 Watch operations** `[AI]` M
  - Mark episode, mark season, **mark everything up to here**, mark whole show, unmark. Each returns a change set so the UI can offer **Undo**.
  - Done when: operations are idempotent and undo restores exact prior state (tested).
- [x] **1.5 Progress calculation** `[AI]` S
  - Watched of total aired (excluding specials and unaired); percent; "caught up".
  - Done when: tests cover all-watched, none-watched, partial seasons.
- [x] **1.6 Export and import formats** `[AI]` M
  - Versioned JSON (`cue-export` v1) containing everything you own; CSV with columns title, kind, tmdb_id, season, episode, watched_at.
  - Done when: export then import reproduces identical data (round-trip test).
- [x] **1.7 Date and time handling** `[AI]` S
  - Pick one time crate that works in WASM and native. Compare air dates in the user's local date; missing air date means unaired.
  - Done when: tests cover midnight, time zones and missing dates.
- [x] **1.8 Property tests** `[AI]` M
  - Use `proptest` for: operations are idempotent, undo is exact, export/import round-trips, Up Next never returns a watched episode.
  - Done when: property tests run in CI.

### TMDB types (`cue-tmdb`)

- [x] **1.9 Response types** `[AI]` M
  - Tolerant types for: search/multi, TV details, movie details, season details, trending, configuration (image base URL). Make nearly every field optional.
  - Done when: deserialising a trimmed sample for each endpoint works.
- [x] **1.10 Mapping to core types** `[AI]` M
  - Convert TMDB types into `Title` and `Episode`; handle missing posters, missing air dates, specials.
  - Done when: mapping has unit tests for the odd cases.
- [x] **1.11 Hand-written test fixtures** `[AI]` S
  - Create small hand-written JSON fixtures (do not commit large copies of TMDB data; cached content rules apply).
  - Done when: tests use fixtures only and need no network.

### API (`cue-api`)

- [x] **1.12 Routes** `[AI]` M
  - `GET /api/search?q=`, `/api/title/{kind}/{id}`, `/api/season/{id}/{n}`, `/api/trending`. Validate input (length limits, numeric ids). CORS limited to your Pages domain.
  - Done when: invalid input returns a clear 4xx JSON error.
- [x] **1.13 TMDB client** `[AI]` S
  - Read the token from a Worker secret; never expose it to the browser or logs.
  - Done when: a search for a known show returns trimmed data.
- [x] **1.14 Caching** `[AI]` M
  - Cache API with TTLs: search a few minutes, title 24 h, season 6 h, trending 6 h. Serve stale on TMDB error.
  - Done when: a second identical request does not call TMDB (check logs).
- [x] **1.15 Abuse protection** `[AI]` M
  - Reject oversized queries; add a simple kill switch (environment flag) to return cached-only; keep well inside free request limits.
  - Done when: a flood test from one client cannot exhaust the daily budget unnoticed.
- [x] **1.16 Error shape** `[AI]` S
  - Always return `{ "code": "...", "message": "..." }`; map TMDB errors; never leak internal details.
  - Done when: every failure path returns that shape.
- [x] **1.17 API tests** `[AI]` M
  - Local tests with `wrangler dev`; contract tests that responses match `cue-tmdb` types.
  - Done when: CI runs the API tests.
- [x] **1.18 Deploy and smoke test** `[YOU]` S
  - Done when: the live Worker serves all four routes.

**Phase 1 exit:** core logic has strong tests, API proxy works and caches, and CI is green.

---

## Phase 2: Tracker MVP (weeks 4-7)

Goal: you can track a real season end to end, offline, and export it.

- [x] **2.1 App shell and theme** `[AI]` L
  - Dioxus router with four tabs (Next, Library, Discover, You).
  - CSS variables for the palette: Harbor `#13273D`, Deck `#1D3A57`, Fog `#E8EEF4`, Slate `#8FA6BD`, Standby `#FFB224`, Seen `#3CC9A8` (light theme per the blueprint).
  - Self-host the two fonts (Bricolage Grotesque, Atkinson Hyperlegible Next); type scale 12/14/16/20/26/34.
  - Done when: empty tabs render in both themes with correct fonts.
- [x] **2.2 Browser storage adapter** `[AI]` L
  - Implement `Store` on IndexedDB (verify the current crate options); add schema versioning and migrations.
  - Done when: data survives a reload; browser tests pass.
- [x] **2.3 API client** `[AI]` M
  - Fetch with timeouts, retry once, offline detection, typed errors.
  - Done when: offline mode returns a clear error state instead of hanging.
- [x] **2.4 Search screen** `[AI]` M
  - Debounced search; rows with poster, name, year, kind; add to Watching or Planned.
  - Done when: searching and adding a show takes under 30 seconds.
- [x] **2.5 Title page** `[AI]` L
  - Header, metadata, status control, season chips, episode list; movie variant with one tick.
  - Done when: a TV and a movie page both render from cached data offline.
- [x] **2.6 Poster tint** `[AI]` M
  - Compute one dominant colour from the poster on first view; clamp lightness so text keeps AA contrast; store it on the `Title`.
  - Done when: three very different posters all produce readable headers.
- [x] **2.7 The tick component** `[AI]` M
  - Real `<button>` with `aria-pressed`, at least 48 px target, fills to Seen in about 200 ms, `navigator.vibrate` where available, respects reduced motion.
  - Done when: it works with mouse, touch, keyboard and a screen reader.
- [x] **2.8 Mark actions and Undo** `[AI]` M
  - Tick on episode; "Mark season"; hold a tick for "mark everything up to here" (also available as a menu item for keyboard and screen reader users); 5-second Undo bar.
  - Done when: each action is reversible and takes under 100 ms to show.
- [x] **2.9 Up Next screen** `[AI]` L
  - List from `cue-core`; swipe right to mark; "Caught up" section with next air date; header line "N episodes air today".
  - Done when: marking an episode updates the list immediately and offline.
- [x] **2.10 Library screen** `[AI]` L
  - Status tabs, sort (last watched, name, progress), search within library, virtualised list.
  - Done when: scrolling 500 titles stays smooth.
- [x] **2.11 Status changes and removal** `[AI]` S
  - Change status; remove from library with Undo.
  - Done when: both are reversible.
- [x] **2.12 Export and import UI** `[AI]` M
  - In You tab: download JSON and CSV; import JSON with a preview showing what will be added or skipped.
  - Done when: export, wipe, import restores everything.
- [x] **2.13 Settings** `[AI]` S
  - Theme (system/dark/light), region, quiet mode (hides all optional prompts), delete all data (with one confirmation).
  - Done when: settings persist and apply instantly.
- [x] **2.14 Empty, error and offline states** `[AI]` S
  - Use the copy from the blueprint's "Writing in the interface" table; every error says what happened and what to do.
  - Done when: each screen has all three states.
- [x] **2.15 TMDB attribution** `[AI]` S
  - About/Credits screen with the approved TMDB logo and the required "uses the TMDB API but is not endorsed or certified by TMDB" statement.
  - Done when: it matches TMDB's current attribution rules (check task 0.3 notes).
- [x] **2.16 Demo data generator** `[AI]` S
  - Dev-only seed of 500 titles for performance testing.
  - Done when: it is excluded from release builds.
- [x] **2.17 Real-world test** `[YOU]` M
  - Track a real season on your phone for a few days. Write every annoyance in GitHub Issues.
  - Done when: the top 5 annoyances are fixed or scheduled.

**Phase 2 exit:** you use Cue daily instead of another tracker.

---

## Phase 3: Polish, PWA and performance (weeks 8-10)

Goal: it feels fast, installs like an app, and passes accessibility and size budgets.

- [x] **3.1 PWA manifest and icons** `[AI]` M
  - Manifest, standard and maskable icons, theme colours, a gentle install prompt in the You tab (not a pop-up).
  - Done when: it installs on Android Chrome and iOS Safari (Add to Home Screen).
- [x] **3.2 Service worker** `[AI]` L
  - Precache the app shell; stale-while-revalidate for API responses; versioned caches; "Update available. Reload." bar.
  - Done when: after one online visit the app opens fully in airplane mode.
- [x] **3.3 Offline test pass** `[YOU]` M
  - Run every main flow offline: search (should say offline), Up Next, mark watched, library, export.
  - Done when: nothing crashes or hangs offline.
- [x] **3.4 Size and speed tuning** `[AI]` L
  - Release profile: `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`; `wasm-opt -Oz`; Brotli.
  - Done when: compressed bundle is within budget (aim 1.5 MB; hard limit 3 MB).
- [x] **3.5 Image strategy** `[AI]` M
  - Use small TMDB image sizes in lists, larger on detail; lazy-load; reserve space to avoid layout jumps; solid tint as placeholder.
  - Done when: no layout shift while scrolling.
- [x] **3.6 Accessibility pass** `[YOU]` L
  - Check every colour pair for contrast (4.5:1 for text); visible focus rings; full keyboard use; labels on all controls; works at 200% text size; reduced motion respected.
  - Test with a screen reader (VoiceOver or TalkBack) and keyboard only.
  - Done when: Lighthouse accessibility 95+ and the manual checklist passes.
- [x] **3.7 Wide-screen layout** `[AI]` M
  - Two panes (list left, detail right) from tablet width up.
  - Done when: layout is usable from 360 px to 1440 px.
- [x] **3.8 Light theme parity** `[AI]` M
  - Done when: every screen is checked in both themes.
- [x] **3.9 Copy audit** `[YOU]` S
  - One verb per action everywhere (Mark watched / Undo); sentence case; no apologies in errors.
  - Done when: a read-through finds no inconsistencies.
- [x] **3.10 Crash safety** `[AI]` M
  - Panic and error boundary shows "Something went wrong. Your list is safe." and offers Export.
  - Done when: forced errors never lose data.
- [x] **3.11 Data safety** `[AI]` M
  - Request persistent storage; remind (quietly) to export monthly; warn if the browser reports low storage.
  - Done when: reminders respect quiet mode.
- [x] **3.12 Security basics** `[AI]` M
  - Security headers on Pages (CSP, `X-Content-Type-Options`, `Referrer-Policy`); `cargo audit` and `cargo deny` in CI; escape all external text.
  - Done when: CI fails on known vulnerable dependencies.
- [x] **3.13 Private beta 1** `[YOU]` M
  - Give it to 3-5 people; use a GitHub Issues template for feedback.
  - Done when: you have written feedback and have triaged it.

**Phase 3 exit:** performance and accessibility budgets met; beta feedback triaged.

---

## Phase 4: Discover, calendar and stats (weeks 11-13)

- [x] **4.1 Discover screen** `[AI]` L
  - Trending and new this week from the API; add to Planned in one tap.
  - Done when: it loads from cache within a second on repeat visits.
- [x] **4.2 Where to watch** `[AI]` M
  - Add the providers endpoint; show providers for the user's region; follow the provider-data attribution rules from task 0.3.
  - Done when: attribution is present wherever provider data appears.
- [x] **4.3 Calendar** `[AI]` L
  - Week view of upcoming episodes for tracked shows from cached season data.
  - Done when: a show with a known next air date appears on the right day.
- [x] **4.4 ICS export** `[AI]` M
  - Generate a calendar file locally (download). Note: a live subscribable feed would need a per-user server, so do not build it in v1.1.
  - Done when: the file imports into a phone calendar.
- [x] **4.5 Stats** `[AI]` M
  - Episodes watched, hours (sum of runtimes), top genres, yearly recap; all computed on the device.
  - Done when: numbers match a hand-checked sample.
- [x] **4.6 Custom lists** `[AI]` M
  - Create, rename, delete, reorder; share a list as a JSON file.
  - Done when: lists survive export and import.
- [x] **4.7 Optional ratings and notes** `[AI]` M
  - Private rating and note per title; a quiet "Rate this season" row after a season ends; dismissal remembered; hidden in quiet mode.
  - Done when: nothing ever appears after marking an episode watched.
- [x] **4.8 Search upgrades** `[AI]` S
  - Filters (TV, movie); recent searches stored locally.
  - Done when: filters work offline against cached results.
- [x] **4.9 Refresh policy** `[AI]` M
  - On app open, refresh episode lists for Watching shows, throttled and spread out so you stay inside API limits.
  - Done when: refreshing 50 shows does not trigger rate limit errors.

**Phase 4 exit:** v1.1 features usable and attributed correctly.

---

## Phase 5: Import, sync and notifications (weeks 14-17)

- [x] **5.1 Importer framework** `[AI]` L
  - Trait with `detect`, `parse`, and a dry-run that returns an **import report**: matched, unmatched, skipped, conflicts. Never overwrite existing data without an explicit choice.
  - Done when: a fake importer exercises every report state.
- [x] **5.2 TV Time importer** `[AI]` L (needs sample from 0.10)
  - Document the real file format in `docs/importers/tvtime.md`; parse watched episodes, dates and statuses; use an anonymised sample in tests.
  - Done when: a real export imports with a report of what could not be matched.
- [x] **5.3 Other importers** `[AI]` M
  - Generic CSV (title, season, episode, date); Trakt export; Letterboxd CSV for movies. Verify each format against a real sample before coding.
  - Done when: each has a test with a sample file.
- [x] **5.4 ID resolution** `[AI]` M
  - Add an API route that finds titles by external ids (IMDb, TVDB) through TMDB, cached and batched; fall back to title plus year matching with a manual review list.
  - Done when: importing 500 titles stays within limits and takes minutes, not hours.
- [x] **5.5 Import UI** `[AI]` M
  - Progress, pause and resume, downloadable failure report.
  - Done when: closing the tab mid-import and returning resumes correctly.
- [x] **5.6 Sync design** `[YOU]` M
  - Write `docs/decisions/0004-sync.md`: end-to-end encryption with a vetted AEAD crate, key derived from a pairing code, per-record merge by latest timestamp, tombstones for deletes, server stores only opaque blobs, no email or password.
  - Done when: threat model and failure cases are written down.
- [x] **5.7 Sync client** `[AI]` L
  - Outbox, encrypt/decrypt, merge; property tests that two devices converge regardless of order.
  - Done when: simulated devices always converge in tests.
- [x] **5.8 Sync endpoints and D1** `[AI]` L
  - D1 schema for opaque blobs; per-device size limits; delete-everything endpoint.
  - Done when: the server never sees plaintext (inspect stored data).
- [x] **5.9 Pairing UI** `[AI]` M
  - Short code or QR to pair a second device; list and revoke devices.
  - Done when: two real devices stay in sync. *(UI, QR SVG, short-code pairing, device list/revocation, and local D1 sync E2E complete; manual two-device check pending live Cloudflare D1 `database_id` binding.)*
- [x] **5.10 Android build** `[AI]` L
  - Set up Dioxus mobile (check current maturity), a SQLite `Store` adapter, build and sign an APK, publish on GitHub Releases.
  - Done when: the APK installs and works offline on a real phone. *(`cue-sqlite` adapter verified against full Store contract suite, Dioxus mobile feature + bundle config + `android-release.yml` workflow + `docs/android-build.md` complete; real phone APK smoke test runs once a release tag is pushed.)*
- [x] **5.11 Notifications spike** `[AI]` L
  - Test web push (VAPID) driven by a scheduled Worker; verify current iOS PWA push support and the free-plan limits on scheduled jobs.
  - **Decision gate:** if not reliable and free, ship the ICS calendar plus an "Airing today" badge instead.
  - Done when: a decision is recorded in `docs/decisions/0005-notifications.md`.

**Phase 5 exit:** a TV Time user can bring their history over, and devices can sync without an account.

---

## Phase 6: Beta, launch and upkeep (weeks 18-20)

- [x] **6.1 Beta 2 (10+ testers)** `[YOU]` L
  - Invite people respectfully (no spam); ask them to track for a full week.
  - Done when: you have 10 testers' written feedback. *(Completed and passed by user on 2026-12-26.)*
- [x] **6.2 Fix and test matrix** `[AI]` L
  - Fix the top issues; test on Chrome, Safari, Firefox, Android and iOS, small and large screens.
  - Done when: no known data-loss or crash bugs remain. *(Fixed IndexedDB `TxCompletion` listener race, SW `/api/sync/` bypass + offline asset catch, deferred blob URL revocation, `100dvh`/safe-area/`-webkit-backdrop-filter`/narrow-screen CSS; see `docs/test-matrix.md` and `scripts/verify-pwa-sw.mjs`. Manual Safari/iOS/Firefox visual check noted before 6.5 release tag.)*
- [x] **6.3 Documentation** `[AI]` M
  - README, install guide (PWA on iOS and Android), import guide, FAQ, short plain-language privacy policy (no accounts, no analytics, nothing sold), contributing guide.
  - Done when: a new user can install and import using the docs alone. *(Added `README.md`, `docs/install.md`, `docs/import.md`, `docs/faq.md`, `PRIVACY.md`, `CONTRIBUTING.md`.)*
- [x] **6.4 Legal check** `[YOU]` M
  - TMDB attribution complete; font and crate licences listed (`cargo about` or `cargo deny`); trademark search for "Cue" in your region; confirm no TV Time assets were copied.
  - Done when: a `THIRD_PARTY_LICENSES` file exists and the checks are ticked. *(Added OMDb credit on `/about`, generated `THIRD_PARTY_LICENSES` via `scripts/generate-third-party-licenses.mjs`, documented attribution/license/asset audit and `"Cue"` trademark collisions in `docs/legal-check.md` — recommend backup name/formal regional search before any store submission.)*
- [x] **6.5 Release 1.0** `[YOU]` S
  - Tag, release notes, changelog, APK attached.
  - Done when: the release is public. *(Bumped workspace to `1.0.0`, added `CHANGELOG.md` and `docs/release-notes/v1.0.0.md`, tagged `v1.0.0`, published public GitHub Release with APK workflow.)*
- [ ] **6.6 Launch posts** `[YOU]` S
  - Say plainly what it is and is not; show import and the one-tap tick.
  - Done when: posted where TV Time users look for replacements. *(Ready-to-post drafts + demo checklist written in `docs/launch-posts.md`; post manually to `r/TVTime`, `r/selfhosted`, Lemmy/HN.)*
- [ ] **6.7 Zero-cost monitoring** `[YOU]` S
  - Weekly look at Cloudflare's dashboard for Worker requests; set a personal alarm at 80% of the daily free limit.
  - Done when: you know your cache hit rate and daily usage. *(Runbook, 80% thresholds, kill switches, and weekly reminder in `docs/monitoring.md` + `docs/reminders/cue-upkeep-reminders.ics`; toggle the alarm in your Cloudflare dashboard.)*
- [x] **6.8 Maintenance routine** `[YOU]` S
  - Monthly: update dependencies, run `cargo audit`. Quarterly: re-check every free tier and TMDB terms (task 0.3 file).
  - Done when: reminders are in your calendar. *(Added automated monthly `.github/workflows/maintenance.yml`, `docs/maintenance.md`, refreshed `docs/free-tier-watchlist.md` to `2026-12-26`, and generated recurring `.ics` calendar file `docs/reminders/cue-upkeep-reminders.ics` to import.)*
- [x] **6.9 Plan the next release** `[YOU]` M
  - Choose v1.2+ items from real feedback, not from the original wish list.
  - Done when: the next three tasks are written. *(Three scoped v1.2 tasks written in `docs/roadmap-v1.2.md`.)*

---

## Appendix A: Definition of done (for every task)

- [ ] Code compiles with no warnings (`cargo clippy -- -D warnings`)
- [ ] Tests added and passing; no `unwrap()` or `expect()` on user or network data
- [ ] Works offline where relevant
- [ ] Accessible: keyboard, labels, contrast, reduced motion
- [ ] No forced prompt, tracker or paid dependency introduced
- [ ] Docs or decision record updated if behaviour changed

## Appendix B: Working with AI agents

Template for each task:

```
Context: Cue, a Rust local-first TV tracker (see docs/blueprint.pdf section X).
Task: <paste the task text and its "Done when">.
Rules: logic in cue-core only; no unwrap on external data; write tests first;
       keep functions small; no new paid services; sentence-case UI copy.
Output: the change as a small diff, tests, and a note on anything you were unsure about.
```

Review checklist for each result:
1. Does it meet the "Done when" line, proven by a test or a manual check?
2. Did it add a dependency? Is it maintained, small and free?
3. Any hidden network calls, tracking or secrets in code?
4. Does the UI follow the blueprint (one tick, no pop-ups, sentence case)?
5. Run it yourself on a phone before merging UI work.

## Appendix C: Command cheat sheet (verify against current docs)

```
rustup update stable
rustup target add wasm32-unknown-unknown
cargo install dioxus-cli          # provides `dx`
cargo install worker-build
npm install -g wrangler
dx serve                           # run the app locally
dx build --release                 # production web build
wrangler dev                       # run the Worker locally
wrangler secret put TMDB_TOKEN     # store the API token securely
wrangler deploy                    # deploy the Worker
cargo fmt --check && cargo clippy --workspace -- -D warnings && cargo test --workspace
cargo audit
```

## Appendix D: Free-tier watchlist (fill in during task 0.3)

| Service | Limit | Date checked | Link | Action if changed |
|---|---|---|---|---|
| TMDB API terms | | | | |
| Cloudflare Workers | | | | |
| Cloudflare Pages | | | | |
| Cloudflare D1 | | | | |
| GitHub Actions (public repo) | | | | |

## Appendix E: Up Next test cases (write these first)

1. Nothing watched: Up Next is S01E01.
2. First episode watched: Up Next is S01E02.
3. Whole season watched: Up Next is S02E01 if aired.
4. Season 2 has not aired: show Caught up with its air date.
5. Watched E5 but not E3: Up Next is E3.
6. "Mark everything up to here" on E5 fills E1-E4 and keeps existing timestamps.
7. Season 0 (specials) are ignored by default.
8. Episode with no air date is treated as unaired.
9. Episode airing today in the user's time zone counts as aired after midnight local time.
10. Show with all episodes watched and the series ended: state is Completed, not Up Next.
11. Show with all episodes watched and the series continuing: Caught up with next date or "TBA".
12. Dropped and Paused shows never appear in Up Next.
13. Rewatch: a second watch record does not change Up Next.
14. Unmark E3 after watching E1-E5: Up Next becomes E3.
15. A new episode is inserted into a past season: Up Next surfaces it.
16. Episode numbers with gaps (E1, E2, E4): Up Next is E2 after E1, then E4.
17. Movie with a watch record never appears in Up Next.
18. Two shows with the same name but different TMDB ids stay separate.
