# Maintenance Routine (Task 6.8)

Simple recurring schedule to keep Cue secure, dependency-clean, and strictly free-tier compliant.

Calendar reminders for all three cadences live in [`docs/reminders/cue-upkeep-reminders.ics`](reminders/cue-upkeep-reminders.ics) — double-click or import it into Apple Calendar, Google Calendar, or Thunderbird.

## Automated Monthly Audit (CI)

[`.github/workflows/maintenance.yml`](../.github/workflows/maintenance.yml) runs automatically on the **1st of every month at 09:00 UTC** (and on manual `workflow_dispatch`):

- `cargo audit` — flags newly published RustSec advisories in `Cargo.lock`
- `cargo deny check` — enforces license allowlist (`deny.toml`) and allowed sources
- `node scripts/verify-pwa-sw.mjs` — checks PWA manifest, safe-area meta tags, deferred download revocation, and `/api/sync/` Service Worker bypass

## Monthly Routine (10–15 minutes)

1. Review the latest **Monthly Maintenance** workflow result on GitHub Actions.
2. Pull the latest `main` and update dependencies on a branch:
   ```bash
   cargo update
   node scripts/generate-third-party-licenses.mjs
   ```
3. Run verification:
   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo clippy -p cue-app --target wasm32-unknown-unknown -- -D warnings
   cargo test --workspace
   cargo audit
   cargo deny check
   node scripts/verify-pwa-sw.mjs
   node crates/cue-api/tests/wrangler_e2e.mjs
   ```
4. If any security advisory appears, bump the affected crate (as we did for `rusqlite 0.44` / `RUSTSEC-2026-0459`), regenerate `THIRD_PARTY_LICENSES`, and merge via PR.

## Quarterly Routine (15–20 minutes)

Re-check every row in [`docs/free-tier-watchlist.md`](free-tier-watchlist.md) and update `Last verified:`:

1. **TMDB API Terms of Use** — confirm non-commercial definition, caching rules, and attribution requirements remain unchanged.
2. **JustWatch & OMDb terms** — verify attribution and free-tier quotas.
3. **Cloudflare free tiers** — Workers (`100k` req/day), Pages (`500` builds/mo, unlimited bandwidth), KV (`1k` writes/day), D1 (`5 GB`, `100k` row writes/day).
4. **GitHub Actions** — confirm public repo free-tier minutes and SHA-256 repo checkout compatibility.
5. **Test live PWA offline** — confirm `https://cue-app-d2i.pages.dev` opens offline, marks watched, and exports JSON cleanly on a real phone.
