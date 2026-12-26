# Legal Check & Attribution Audit (Task 6.4)

Date: **2026-12-26**  
License inventory: [`THIRD_PARTY_LICENSES`](../THIRD_PARTY_LICENSES)

> **Disclaimer:** This audit records factual repository checks and public web-search findings for planning purposes. It is **not** formal legal advice. Consult a qualified trademark/IP attorney before any commercial launch, monetization, or app-store submission.

## 1. TMDB, JustWatch & OMDb Attribution

- [x] **TMDB disclaimer verbatim:** `"This product uses TMDB and the TMDB APIs but is not endorsed, certified, or otherwise approved by TMDB."` appears in [`crates/cue-app/src/screens/about.rs`](../crates/cue-app/src/screens/about.rs), [`README.md`](../README.md), and [`THIRD_PARTY_LICENSES`](../THIRD_PARTY_LICENSES).
- [x] **TMDB logo:** `tmdb-logo.svg` is stored in [`assets/tmdb-logo.svg`](../assets/tmdb-logo.svg) and [`crates/cue-app/assets/tmdb-logo.svg`](../crates/cue-app/assets/tmdb-logo.svg), displayed on `/about` sized smaller than Cue branding (`width="96"`).
- [x] **Non-commercial use & caching:** Cue is free, ad-free, and tracker-free, with bounded edge caching (no indefinite redistribution) documented in [`docs/free-tier-watchlist.md`](free-tier-watchlist.md).
- [x] **JustWatch attribution:** Linked and credited on both the Title detail **Where to watch** section ([`crates/cue-app/src/screens/title.rs`](../crates/cue-app/src/screens/title.rs)) and `/about` ([`crates/cue-app/src/screens/about.rs`](../crates/cue-app/src/screens/about.rs)).
- [x] **OMDb attribution:** Credited in `/about` ([`crates/cue-app/src/screens/about.rs`](../crates/cue-app/src/screens/about.rs)), [`README.md`](../README.md), and [`THIRD_PARTY_LICENSES`](../THIRD_PARTY_LICENSES).

## 2. Font & Crate Licenses

- [x] **Self-hosted fonts:**
  - **Bricolage Grotesque** (600, 700) — SIL Open Font License 1.1 (`assets/fonts/OFL-Bricolage-Grotesque.txt`)
  - **Atkinson Hyperlegible Next** (400, 600, 700) — SIL Open Font License 1.1 (`assets/fonts/OFL-Atkinson-Hyperlegible-Next.txt`)
  - Both full OFL texts are included inside [`THIRD_PARTY_LICENSES`](../THIRD_PARTY_LICENSES).
- [x] **Rust crate licenses:** Generated deterministically from `cargo metadata` by [`scripts/generate-third-party-licenses.mjs`](../scripts/generate-third-party-licenses.mjs) and checked against the allowlist in [`deny.toml`](../deny.toml) (enforced in CI via `cargo audit` and `cargo deny check`).
- [x] **Cue license:** MIT License ([`LICENSE`](../LICENSE)).

## 3. Trademark & Naming Check for "Cue"

Public web and app-store searches conducted on **2026-12-26** found notable **existing uses and collisions**:

- **Apple App Store:** `"Cue: TV & Movie Tracker"` already exists as an iOS TV/movie tracking app.
- **Google Play Store:** `"Cue"` (by *Signalcaster*) exists as a social watch-companion app for movies and shows.
- **Registered trademarks:** Multiple active **`CUE`** word marks exist in **Class 9** (downloadable software/mobile apps) and **Class 42** (SaaS/non-downloadable software) covering media, broadcasting, and digital platforms across multiple jurisdictions.
- **USPTO filing classes:** Downloadable apps fall under **Class 9**; hosted web/SaaS apps fall under **Class 42**.

### Recommendation Before Public Store Submission / Monetization
1. Fine to keep working/self-hosting privately or as a non-commercial open-source project under review, **but** do **not** submit to the Apple App Store or Google Play under the bare name `"Cue"` without completing a formal regional trademark clearance search (e.g., USPTO, EUIPO, or your national IP office).
2. Consider choosing a distinctive backup/brand name if you plan to publish to app stores or monetize (for example, adding a unique coined word rather than `"Cue"`).

## 4. TV Time Asset Provenance Check

A full tracked-file audit (`git ls-files`) confirmed all media and font assets in the repository are original, self-hosted OFL fonts, or official TMDB logo attribution assets:

- `assets/tmdb-logo.svg` & `crates/cue-app/assets/tmdb-logo.svg` — official TMDB attribution logo
- `crates/cue-app/assets/fonts/*.woff2` — SIL OFL 1.1 self-hosted fonts
- `crates/cue-app/public/favicon.svg` & `crates/cue-app/public/icons/*.png` — original Cue geometric icons
- Files referencing `tvtime` (`crates/cue-core/src/importers/tvtime.rs`, synthetic CSV test fixtures under `crates/cue-core/tests/fixtures/`, and `docs/importers/tvtime.md`) implement **clean-room GDPR CSV import interoperability only** with **100% synthetic test data**.
- [x] Confirmed **zero** TV Time images, logos, icons, fonts, CSS, UI copy, or proprietary code were copied into this repository.
