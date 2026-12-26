# Zero-Cost Monitoring Runbook (Task 6.7)

Cue runs strictly on free tiers with hard stops (never auto-billed). This guide defines the weekly 2-minute check, 80% alert thresholds, and built-in emergency kill switches.

## Free-Tier Limits & 80% Alert Thresholds

| Resource | Free-tier daily limit | **80% alarm threshold** | Where to check |
| --- | --- | --- | --- |
| **Cloudflare Workers (`cue-api`)** | `100,000` requests/day (00:00 UTC reset) | **`80,000` requests/day** | Cloudflare Dashboard → **Workers & Pages** → `cue-api` → **Metrics** |
| **Cloudflare Workers KV** | `1,000` writes/day, `100,000` reads/day | **`800` writes/day** / **`80,000` reads/day** | Cloudflare Dashboard → **Storage & Databases** → **KV** |
| **Cloudflare D1 (`cue-sync`, optional)** | `100,000` row writes/day, `5M` row reads/day, `5 GB` | **`80,000` writes/day** / **`4M` reads/day** / **`4 GB`** | Cloudflare Dashboard → **Storage & Databases** → **D1** |
| **Worker upstream TMDB cap (built-in)** | `DAILY_UPSTREAM_CAP` (default `5,000`/day in `crates/cue-api/src/abuse.rs`) | **`4,000`/day** (80% log alert) | Worker Logs (`cue-api` → **Logs**) |

Reference limits: [docs/free-tier-watchlist.md](free-tier-watchlist.md).

## Weekly Check Procedure (2 minutes)

Import [`docs/reminders/cue-upkeep-reminders.ics`](reminders/cue-upkeep-reminders.ics) into your calendar for a weekly reminder.

1. Open **Cloudflare Dashboard → Workers & Pages → `cue-api` → Metrics** (set range to **Last 7 days**).
2. Record **Total Requests**, **Errors (4xx/5xx)**, and **Median CPU time** (target `< 10 ms`).
3. Estimate **Cache hit rate**:
   $$\text{Cache hit rate} = \frac{\text{Total requests} - \text{Upstream TMDB calls}}{\text{Total requests}} \times 100\%$$
   Target: **> 80%** on steady traffic (title/season/trending responses are cached 6–24h; search is intentionally uncached).
4. Spot-check **KV writes/day** (must stay well below `1,000`/day) and **D1 row writes/day** once E2EE sync is provisioned.
5. Check **Logs** for any `80%` upstream cap warning or repeated `429`/`5xx` spikes.

## Setting a Personal Alarm in Cloudflare

1. In Cloudflare Dashboard, open **Notifications → Add**.
2. Choose **Workers** (or **Usage Based / Billing** if available on your plan) alerts for error rate spikes or daily request thresholds.
3. Configure email delivery to your personal inbox at **80%** of your chosen ceiling (`80,000` requests/day or lower during early launch).
4. Remember: the free plan stops serving rather than auto-billing if a limit is hit, so your weekly check is purely to keep Cue reliably online.

## Emergency Kill Switches (Built into `cue-api`)

If a scraper or traffic spike ever threatens your free-tier cap, set these Worker environment variables in **Cloudflare Dashboard → `cue-api` → Settings → Variables and Secrets** (values parsed by `crates/cue-api/src/abuse.rs`):

- **`CACHE_ONLY=true`** — serves cached responses only and blocks all upstream TMDB/OMDb calls immediately.
- **`DAILY_UPSTREAM_CAP=<number>`** — lowers the hard daily upstream fetch cap (default: `5000`).
- **`RATE_LIMIT_PER_MIN=<number>`** — tightens per-client total requests/minute (default: `60`).
- **`MISS_RATE_LIMIT_PER_MIN=<number>`** — tightens per-client cache-miss requests/minute (default: `20`).
