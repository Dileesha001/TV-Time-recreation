# 0002: UI Spike A — Dioxus Bundle Size and Virtual List

- **Status:** Accepted (continue with Dioxus)
- **Date:** 2026-12-03
- **Related:** Task 0.7

## What was tested

Built a Dioxus `0.7.10` (`dioxus-cli 0.7.11`) web release spike in `crates/cue-app` rendering a windowed/virtualised list of 500 fake titles (72 px fixed row height, 5-row overscan, ~19 DOM rows mounted at once) with a 48 px `aria-pressed` tick button on each row, built with:

- `[profile.release]`: `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`
- `dx build --release` (runs `wasm-bindgen` + `wasm-opt`)

## Measured bundle sizes

Measured from `target/dx/cue-app/release/web/public` (gzip level 9, brotli quality 11):

| Asset | Raw (bytes) | Gzip-9 (bytes) | Brotli-11 (bytes) |
| --- | ---: | ---: | ---: |
| `cue-app_bg.wasm` | 722,263 | 258,245 (~252 KB) | 209,206 (~204 KB) |
| `cue-app.js` | 41,164 | 10,548 (~10.3 KB) | 9,213 (~9.0 KB) |
| `index.html` | 502 | 296 | 186 |
| **Total** | **763,929 (~746 KB)** | **269,089 (~263 KB)** | **218,605 (~213 KB)** |

- **Budget check:** 263 KB gzip / 213 KB brotli is well under the 1.5 MB target and 3.0 MB hard limit.
- **Note on runtime profiling:** Lighthouse throttled mid-range phone load time and 60 fps scroll profiling in Chrome DevTools are pending live serving (to be verified after `0.9` deploy / Phase 2). Because the virtualised list mounts only ~19 rows in the DOM at a time, DOM size stays constant regardless of library size.

## Decision

**Continue with Dioxus.** The release WASM bundle is ~5.7x smaller than the 1.5 MB target, leaving ample headroom for `cue-core`, `cue-tmdb`, IndexedDB storage, and self-hosted fonts.

