# 0003: API Host Spike B — Rust Worker (`workers-rs`) + TMDB

- **Status:** Accepted (continue with Cloudflare Workers in Rust)
- **Date:** 2026-12-03
- **Related:** Task 0.8

## What was tested

Implemented `crates/cue-api` using `worker = "0.9"` (`worker-build = "0.9.0"`) and deployed to `https://cue-api.cue-api.workers.dev`:

- `GET /api/health` returning `{"ok":true}`
- `GET /api/search?q=<query>` validating length (1–100 chars), authenticating to TMDB `/3/search/multi` using `TMDB_READ_ACCESS_TOKEN` stored via `wrangler secret put`, returning trimmed JSON (`{ query, results: [{ id, kind, name, year, poster_path }] }`), and caching for 300 s.

## Measured results

- **Worker bundle size:** 635.31 KiB raw / **219.67 KiB gzip**
- **Worker startup time (Cloudflare report):** **5 ms**
- **Local (`wrangler dev --port 8787`) for `?q=severance`:**
  - Cache MISS (`X-Cue-Cache: MISS`): **1,452 ms**
  - Cache HIT (`X-Cue-Cache: HIT`): **51 ms** (~28x faster)
- **Live (`https://cue-api.cue-api.workers.dev` via `BOM` edge POP):**
  - `?q=severance` #1 (`X-Cue-Cache: MISS`, cold TCP+TLS+TMDB): **2.594 s**
  - `?q=severance` #2 (`X-Cue-Cache: HIT-EDGE`, fresh connection): **0.925 s**
  - `?q=severance` #3 (`X-Cue-Cache: HIT-KV`, fresh connection): **1.405 s**
  - `?q=andor` #1 (`X-Cue-Cache: MISS`, includes 0.889 s TLS handshake): **3.131 s** (~2.24 s post-TLS)
  - `?q=andor` #2 (`X-Cue-Cache: HIT-EDGE`, reused TLS connection): **0.306 s** (~7.3x faster post-TLS)

## Findings & Caching Note

- `worker` `0.9` + `worker-build` `0.9.0` compiled cleanly, passed `cargo clippy -- -D warnings`, and deployed without friction. Native host unit tests (`cargo test`) run on pure-Rust parsing/validation helpers without needing `workerd`.
- **Important Cloudflare Cache API nuance:** Cloudflare's docs note that `Cache::default()` (`caches.default`) is officially supported on custom domains and `*.pages.dev` Pages Functions, while on `*.workers.dev` behavior can vary across edge nodes (before KV fallback was added, consecutive requests on `*.workers.dev` returned `MISS`; after adding KV fallback, both `HIT-EDGE` and `HIT-KV` were observed depending on which edge node served the request).
- **Mitigation for Phase 1+:** Free Workers KV is capped at **1,000 writes/day**, which is plenty for shared `/api/title`, `/api/season`, and `/api/trending` responses (6–24 h TTLs) but should not be exhausted by unbounded search queries. In Phase 1/2, either cache `/api/search` only in `Cache::default()` (skipping KV writes on search) or front `cue-api` behind a `*.pages.dev` Pages Function (via Service Binding) where `Cache::default()` has full edge cache support with no 1,000 writes/day cap.

## Decision

**Continue with Rust on Cloudflare Workers (`cue-api`).** No fallback to Axum + container host is needed.

