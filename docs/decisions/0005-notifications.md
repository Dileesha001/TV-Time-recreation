# 0005: Notifications & Airing Alerts Spike

- **Status:** Accepted (ship **ICS calendar export + in-app "Airing today" badge** instead of server-driven Web Push)
- **Date:** 2026-12-17
- **Related:** Tasks 4.3, 4.4, 5.6, 5.8, 5.11

---

## Context & Spike Findings

Task 5.11 evaluates whether Web Push (VAPID) driven by a Cloudflare Workers Scheduled Cron Trigger can deliver reliable episode airing alerts for Cue within **zero-cost free-tier constraints** and Cue's **account-free zero-knowledge privacy model**.

### 1. Cloudflare Workers Free Plan Cron Limits
- **5 Cron Triggers max** per Cloudflare account; **minimum 1-minute interval**, strictly **UTC** (requires storing per-subscriber timezone offsets in D1 to fire at local release times).
- **10 ms CPU time limit per invocation** on Workers Free (`docs/free-tier-watchlist.md`). Signing ES256 VAPID JWTs plus ECDH/AES-128-GCM RFC 8291 Web Push payload encryption inside a single cron fan-out hits the 10 ms CPU cap quickly once subscriber counts grow, risking dropped alerts or requiring a paid Workers plan (`$5/mo`).

### 2. iOS Safari PWA Push Constraints
- Web Push on iOS (16.4+) **only works when the site is added to the Home Screen and launched standalone**, never in regular Safari tabs, and permission requests fail unless triggered directly by an explicit user tap gesture.
- Push delivery depends on Apple's APNs endpoint uptime and periodic iOS background budget rules; silent subscriptions can expire if the user clears website data or switches browsers.

### 3. Conflict With End-to-End Encrypted Sync (ADR 0004)
- In ADR `0004-sync.md`, Cue guarantees a **zero-knowledge server**: Cloudflare D1 stores **only opaque ciphertexts** and never learns which shows a user watches or what timezone they live in.
- A server-driven Worker cron cannot determine *"User X watches Severance, and S02E05 airs today"* without User X uploading their tracked show list in plaintext alongside push endpoints — undermining Cue's core privacy promise.

---

## Decision (Task 5.11 Decision Gate)

**Do not implement server-stored Web Push or Cron episode notifications on the free plan.**

Instead, Cue ships two completely zero-cost, privacy-preserving mechanisms:
1. **Local ICS Calendar Export (Task 4.4):** Users export upcoming episodes directly to their phone's native calendar app (Apple Calendar, Google Calendar, Fossil/Proton Calendar), which delivers reliable OS-level notifications at their chosen reminder lead time with zero server CPU or push tokens.
2. **"Airing today" Badge (Task 5.11):** In-app badge counter on the **Next** tab (`AppShell`) and an interactive **"Airing today"** pill in `UpNext` linking straight to `Calendar`, computed 100% locally in `cue-core` using cached season data and hidden when **Quiet mode** is enabled.
