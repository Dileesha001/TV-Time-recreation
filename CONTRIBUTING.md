# Contributing to Cue

Thank you for helping improve Cue. Contributions that keep the app fast, calm, offline-first, and zero-cost are very welcome.

## Workspace Layout

| Crate | Purpose |
| --- | --- |
| `crates/cue-core` | Pure domain logic (`Store` trait, Up Next, watch/undo, progress, calendar/ICS, stats, lists, export/import, importers, E2EE sync). Keep business logic here. |
| `crates/cue-tmdb` | TMDB / OMDb / watch-provider DTOs and mappings. |
| `crates/cue-api` | Cloudflare Worker proxy, caching, abuse caps, trimming, and optional D1 sync endpoints. |
| `crates/cue-sqlite` | Native SQLite `Store` implementation for Android/mobile builds. |
| `crates/cue-app` | Dioxus web/PWA frontend (IndexedDB, Service Worker, styles, UI screens). |

## Prerequisites

- **Rust stable** with target `wasm32-unknown-unknown` (`rustup target add wasm32-unknown-unknown`)
- **`dioxus-cli` (`dx`)** for local web serving and release PWA builds
- **Node.js 22+** (for scripts and Wrangler E2E tests)
- **`wrangler`** + **`worker-build`** (only needed for `cue-api` local/E2E runs)
- **`wasm-opt`** (from `binaryen`, for release WASM optimization)

> **Windows note:** Building `cue-sqlite` (`rusqlite` with `bundled` SQLite) uses MSVC C compilation. Run native workspace commands inside `vcvars64.bat`, and do **not** pass `--features mobile` to `cue-app` on a Windows host (Android builds run on Linux in `.github/workflows/android-release.yml`).

## Verification Commands

Run these before opening a pull request:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p cue-app --target wasm32-unknown-unknown -- -D warnings
cargo test --workspace
node scripts/verify-pwa-sw.mjs
node crates/cue-api/tests/wrangler_e2e.mjs
```

If you add or upgrade dependencies, regenerate `THIRD_PARTY_LICENSES` and verify license/advisory policy:

```bash
node scripts/generate-third-party-licenses.mjs
cargo audit
cargo deny check
```

## Engineering Rules & Definition of Done

1. **Logic in `cue-core`:** Keep UI components thin and put testable business logic in `cue-core`.
2. **No panics on external data:** Do not use `unwrap()`, `expect()`, or `panic!()` on user, storage, or network data in non-test code.
3. **Tests first:** Add unit/property/contract tests for new behavior and bug fixes.
4. **Offline-first:** Keep core tracking, reading, and export flows working offline. Never cache authenticated `/api/sync/` routes in `sw.js`.
5. **Accessible & calm UI:** Maintain WCAG AA contrast in both Dark and Light themes, keyboard focus styles, `prefers-reduced-motion`, safe-area insets, and sentence-case UI copy without pop-ups or apologies.
6. **Zero cost & privacy:** Do not add analytics, trackers, ads, forced accounts, or paid dependencies.
7. **Docs & ADRs:** Update documentation or add a record in `docs/decisions/` when changing architecture or user-facing behavior.
8. **Synthetic fixtures only:** Never commit real personal viewing histories, tokens, `.dev.vars`, or build outputs.

## Submitting a Pull Request

1. Branch from `main`.
2. Keep diffs small and focused on one logical change.
3. Run the verification commands above and confirm CI passes (`Format, Clippy, Test, WASM Size` and `Security Audit & Dependency Policy`).
4. Note any manual device checks you performed (especially for mobile/Safari/iOS UI changes).
