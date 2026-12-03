# 0001: Technology Stack and Project Decisions

- **Status:** Accepted
- **Date:** 2026-12-03

## Decisions

1. **Name:** Cue *(working name — verify trademarks before public launch).*
2. **Language:** Rust everywhere (`cue-core`, `cue-tmdb`, `cue-app`, `cue-api`).
3. **UI Framework:** Dioxus (web-first PWA via WASM, with future Android/desktop targets). Fallback: Leptos or a thin web UI if Phase 0 Spike A fails the 3 MB compressed bundle or scroll-smoothness budget.
4. **Hosting & Backend:** Cloudflare Pages (static app) + Cloudflare Workers (`workers-rs` caching proxy for TMDB). Fallback: Axum on a free container host if Phase 0 Spike B shows excessive `workers-rs` friction.
5. **Data Source:** TMDB API (free, non-commercial, with required attribution).
6. **Business Model:** Free and open source, no ads, no paid tier, no user tracking.
7. **License:** MIT (or Apache-2.0 — confirm preference).

