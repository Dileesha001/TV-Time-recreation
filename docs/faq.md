# Frequently Asked Questions

## Does Cue require an account?

No. You can open Cue and start tracking immediately with zero sign-up, email, or password.

## Where is my watch history stored?

In the web app/PWA, your library, watched episodes, ratings, notes, lists, and settings are stored locally in your browser's **IndexedDB** (`cue-db`). On native Android builds, they are stored in a local **SQLite** database file. Your history is not sent to any server unless you explicitly turn on optional encrypted sync.

## What happens if I clear browser data or lose my phone?

Clearing browser site data deletes local IndexedDB storage. To keep your data safe:

- Install Cue to your Home Screen (see [Install Guide](install.md)) so browsers treat storage as persistent.
- Save a periodic backup via **You → Backup & restore → Export JSON**. (Cue shows a quiet monthly reminder when Quiet mode is off.)
- Optionally pair a second device using encrypted sync (**You → Encrypted sync**, `/sync`).

## How does multi-device sync work without an account?

Open **You → Encrypted sync** (`/sync`). Your device generates a random sync group secret and lets you pair another device using a QR code or a short `XXXX-XXXX` code (wrapped with `Argon2id` and valid for 3 tries before expiring). All records are encrypted client-side with `XChaCha20-Poly1305` before uploading; the sync server only stores opaque ciphertext blobs and cannot read what you watch. See [docs/decisions/0004-sync.md](decisions/0004-sync.md) for the full design and threat model.

## Does Cue work offline?

Yes. After loading Cue once online, the Service Worker caches the app shell, fonts, icons, and previously viewed posters and API metadata. Marking episodes watched, undo, Library, Stats, Calendar, and Export JSON/CSV all work offline. Searching for brand-new titles or refreshing episode dates requires a connection.

## How do updates work when I've installed Cue as a web app?

When a new release ships, Cue's Service Worker downloads the updated bundle in the background. On your next visit or refresh, a banner offers to reload into the new version without touching your local watch data.

## Does Cue send push notifications?

No. Zero-cost free tiers, iOS Web Push requirements, and end-to-end encryption make background push impractical without reading users' watch lists on a server. Instead, Cue provides:

- An in-app **"Airing today"** count badge on navigation (hidden when **Quiet mode** is enabled)
- A weekly **Calendar** screen (`/calendar`)
- One-click **`.ics` calendar export** you can open in Apple Calendar, Google Calendar, or any calendar app for native device reminders

See [docs/decisions/0005-notifications.md](decisions/0005-notifications.md) for details.

## Where do posters, ratings, and "Where to watch" providers come from?

- **Titles, episodes, images, trending:** [The Movie Database (TMDB)](https://www.themoviedb.org/)
- **Streaming & purchase providers:** [JustWatch](https://www.justwatch.com/) via TMDB
- **Optional IMDb ratings:** [OMDb API](https://www.omdbapi.com/)

Cue is not endorsed, certified, or otherwise approved by TMDB.

## Why isn't the TMDB community rating shown immediately on an episode page?

To avoid biasing your own reaction, the episode page hides the TMDB community rating until you submit your own star rating.

## My export download didn't trigger on Safari or Firefox, or something looks broken — what should I do?

1. Make sure you are on the latest version (reload when the update banner appears, or close and reopen the installed app while online).
2. If you ever hit a runtime error, Cue displays a recovery screen with **Export JSON** so you can save your full local database before reloading.
3. For import issues (unmatched shows or skipped rows), review the summary report after importing and see [docs/import.md](import.md).
4. Still stuck? Open an issue on GitHub with your browser, OS, and steps to reproduce.
