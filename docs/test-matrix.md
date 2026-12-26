# Cross-Browser Fix & Test Matrix (Task 6.2)

Date: **2026-12-26**  
Live app: <https://cue-app-d2i.pages.dev>

## Beta 2 & Cross-Browser Issues Fixed

| Issue | Impact / Browser | Root cause | Fix |
| --- | --- | --- | --- |
| IndexedDB write/commit race | Safari/iOS, Firefox, fast commits (potential hang or silent lost write) | Transaction `complete`/`error`/`abort` listeners were attached *after* `await_request(...)` returned | Added `TxCompletion::attach(tx)` in [`crates/cue-app/src/storage/idb.rs`](../crates/cue-app/src/storage/idb.rs) and attached handlers synchronously before issuing `put`, `put_batch`, `delete`, `clear`, or cursor-delete requests |
| Service worker caching `/api/sync/` | All browsers with E2EE sync enabled | `sw.js` cached all `GET /api/*` responses from `API_ORIGIN` | Excluded `/api/sync/` from `handleApiRequest` in [`crates/cue-app/public/sw.js`](../crates/cue-app/public/sw.js) |
| Unhandled offline rejection on shell asset miss | Offline reloads across all browsers | `handleShellAsset` did not catch failed network fetches for uncached assets | Wrapped `fetch(request)` in `try / catch` returning `Response.error()` in [`crates/cue-app/public/sw.js`](../crates/cue-app/public/sw.js) |
| Premature blob URL revocation on download | Safari/iOS & Firefox JSON/CSV exports | `URL.revokeObjectURL` ran synchronously right after `anchor.click()` | Deferred revocation by `1500` ms in [`crates/cue-app/public/pwa.js`](../crates/cue-app/public/pwa.js) and [`crates/cue-app/src/transfer.rs`](../crates/cue-app/src/transfer.rs) |
| Viewport height, notch/home-bar safe areas, blur, narrow phones | iOS Safari standalone PWA, Android Chrome, `<= 390px` / `<= 340px` screens | `100vh` overflowed mobile chrome; missing `viewport-fit=cover`, `env(safe-area-inset-*)`, `-webkit-backdrop-filter`, and narrow-screen rules | Updated [`crates/cue-app/index.html`](../crates/cue-app/index.html) and [`crates/cue-app/src/styles.rs`](../crates/cue-app/src/styles.rs) with `100dvh`, safe-area padding, `overflow-x: clip`, `-webkit-text-size-adjust: 100%`, `-webkit-backdrop-filter`, `max-width: 390px` nav tightening, and `max-width: 340px` single-column stats grid |
| Missing in-app OMDb credit | Attribution completeness (Task 6.4) | `AboutScreen` credited TMDB and JustWatch but not OMDb | Added OMDb credit in [`crates/cue-app/src/screens/about.rs`](../crates/cue-app/src/screens/about.rs) |

## Non-Test Panic & Safety Audit

An automated scan across all non-test source files in `crates/` (excluding `#[cfg(test)]`, `tests/`, and `pub mod contract`) found **zero** `.unwrap()`, `.expect()`, `panic!()`, `todo!()`, `unimplemented!()`, or `unreachable!()` calls in production code paths.

## Automated Test Coverage

- `cargo fmt --all -- --check` — formatting gate
- `cargo clippy --workspace --all-targets -- -D warnings` — native host lint gate
- `cargo clippy -p cue-app --target wasm32-unknown-unknown -- -D warnings` — browser WASM lint gate
- `cargo test --workspace`:
  - `cue-core` — model, progress, Up Next (Appendix E), watch/undo, export/import, importers (TV Time, Trakt, Letterboxd, CSV), calendar/ICS, stats, lists, E2EE sync, and property tests
  - `cue-tmdb` — DTO parsing, mapping, and fixture tests
  - `cue-api` — routing, CORS allowlist, caching, abuse caps, trimming, sync validation, and contract tests
  - `cue-sqlite` — full `cue-core::Store` contract suite + offline reopen persistence test
  - `cue-app` — API client, local cache, library filtering/virtualization, episode/title/series-end logic, import resume, crash fallback, contrast AA check, and safe-area/cross-browser stylesheet assertions
- `node scripts/verify-pwa-sw.mjs` — verifies `sw.js`, `pwa.js`, `index.html`, and `manifest.webmanifest`
- `node crates/cue-api/tests/wrangler_e2e.mjs` — live local Cloudflare Worker + D1 E2E test suite (including Pass 3 zero-plaintext inspection of raw `.sqlite` files)

## Manual Browser / Device Test Matrix

| Platform / Browser | Small (`360px`–`390px`) | Medium (`768px`) | Large (`1440px`) | Key checks |
| --- | --- | --- | --- | --- |
| Chrome (Desktop) | Verified via DevTools responsive mode | Responsive layout | Two-pane desktop layout | Track/undo, search, export/import, offline reload, update banner, Lighthouse |
| Safari (macOS) | Responsive mode | Responsive layout | Two-pane desktop layout | Deferred blob download, `-webkit-backdrop-filter`, IndexedDB commit |
| Firefox (Desktop) | Responsive mode | Responsive layout | Two-pane desktop layout | Deferred blob download, `100dvh`, IndexedDB commit, keyboard nav |
| Chrome / Android (PWA) | Primary phone viewport | Tablet/landscape | — | Install prompt, standalone launch, offline airplane mode, notch/gesture bar safe area |
| Safari / iOS (PWA) | Primary iPhone viewport | iPad split/landscape | — | Share → Add to Home Screen, `viewport-fit=cover` safe areas, offline reload, JSON export, persistent storage reminder |

> Note: Automated checks and static/CSS audits cover the code-level fixes above; confirm final visual rendering on physical Safari/iOS and Firefox devices before tagging `v1.0.0` (Task 6.5).
