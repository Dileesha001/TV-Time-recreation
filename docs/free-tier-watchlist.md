# Free-Tier Watchlist

Last verified: **2026-12-26**

This document tracks every free-tier limit, term, and constraint that keeps Cue running at zero cost. Re-verify before major releases.

| Service | Used for | Verified free-tier limits | Watch out for | Reference |
| --- | --- | --- | --- | --- |
| **GitHub** (public repo) | Source hosting, CI/CD, APK releases | Unlimited free Actions minutes on standard GitHub-hosted runners (Linux, Windows, macOS) for public repos; free artifact/log storage. | Repo must remain public. Larger runners are billed. | https://docs.github.com/en/billing/managing-billing-for-github-actions/about-billing-for-github-actions |
| **Cloudflare Pages** | Static app hosting (WASM, fonts, icons) | Unlimited bandwidth; 500 builds/month; 1 concurrent build; 20 min build timeout; up to 20,000 files per deployment; 25 MiB max file size. | Build Rust/WASM in GitHub Actions and deploy artifacts to Pages if Rust builds approach the 20-min or 500-build limit. Pages Functions count toward Workers limits. | https://developers.cloudflare.com/pages/platform/limits/ |
| **Cloudflare Workers** | `cue-api` TMDB proxy & cache | 100,000 requests/day (resets 00:00 UTC); 10 ms CPU time per invocation (network I/O wait excluded); 128 MB memory; 50 subrequests/request. | Hard stop at daily limit (returns errors until UTC reset, never auto-billed). Cache API (`Cache::default()`) is officially documented for custom domains and `*.pages.dev` Pages Functions (behavior on `*.workers.dev` varies by edge node). | https://developers.cloudflare.com/workers/platform/limits/ |
| **Cloudflare Workers KV** | Optional edge cache on `*.workers.dev` | 100,000 reads/day; 1,000 writes/day; 1 GB storage. | Keep KV writes well below 1,000/day (reserve KV for 6–24 h title/season/trending entries or front `cue-api` via `*.pages.dev` Cache API). | https://developers.cloudflare.com/kv/platform/limits/ |
| **Cloudflare D1** *(optional E2EE sync)* | Encrypted sync blobs | 5 GB total storage; 5 million row reads/day; 100,000 row writes/day; up to 10 databases; 50 MB max query result. | Hard stop at daily limits (queries fail until UTC reset). Provision only when enabling live multi-device sync. | https://developers.cloudflare.com/d1/platform/limits/ |
| **TMDB API** | Titles, episodes, images, trending, watch providers | Free for non-commercial use with attribution. | **Commercial definition:** primary purpose is generating revenue (ads, paid tiers, etc.) requires a commercial license. **Caching:** do not cache indefinitely (periodic refresh required; purge cached data if license ends). **Attribution:** TMDB logo (smaller than app branding) + *"This product uses TMDB and the TMDB APIs but is not endorsed, certified, or otherwise approved by TMDB."* **Watch providers (v1.1):** sourced from JustWatch — verify JustWatch attribution rules before shipping v1.1. | https://www.themoviedb.org/api-terms-of-use |
| **Fonts** | Bricolage Grotesque, Atkinson Hyperlegible Next | Open-license, self-hosted in `assets/`. | Keep font license files in the repository. | — |

