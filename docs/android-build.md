# Android Build & SQLite Adapter Notes (Task 5.10)

Last evaluated: **2026-12-17**

## 1. Dioxus 0.7 Mobile Maturity Assessment

- **Status:** Functional webview-backed Android builds (`dx build --platform android --release` using Rust + Android NDK + Gradle), suitable for offline-capable APKs while remaining more toolchain-sensitive than Dioxus Web/Desktop (requires exact JDK 17, Android SDK 34, and NDK 26 setup).
- **Web vs. Mobile Separation:** Because browser PWAs cannot bundle native `rusqlite`, Cue isolates SQLite in a dedicated workspace crate `crates/cue-sqlite` gated behind the optional `--no-default-features --features mobile` configuration in `crates/cue-app`. Web WASM bundle size (`< 1.5 MB` Brotli) is unaffected.

---

## 2. Persistence: `cue-sqlite` (`SqliteStore`)

- Implements `cue_core::Store` over bundled SQLite (`rusqlite` with `WAL` journal mode and `NORMAL` sync) for all 8 entity collections (`titles`, `episodes`, `tracked_titles`, `watched_episodes`, `episode_feedback`, `season_feedback`, `custom_lists`, `settings`).
- Verified against the full shared `cue_core::store::contract::run_all` contract suite plus cross-restart file persistence tests (`cargo test -p cue-sqlite`).

---

## 3. Building & Signing an APK Locally or via CI

### CI Workflow (`.github/workflows/android-release.yml`)
- Triggered automatically on `v*` git tags (attaching the APK to GitHub Releases) or manually via **Actions → Android Release APK → Run workflow**.
- Optionally signs the aligned release APK when repository secrets `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, and `ANDROID_KEY_ALIAS` are configured (otherwise outputs an unsigned APK artifact ready for debug/sideload testing or manual `apksigner` signing).

### Local Build Requirements
1. Install JDK 17, Android SDK (`platforms;android-34`, `build-tools;34.0.0`), and NDK `26.3.11579264`.
2. Add the Rust Android target: `rustup target add aarch64-linux-android`
3. Build release APK:
   `cd crates/cue-app && dx build --platform android --release --no-default-features --features mobile`

---

## 4. Physical Android Phone Checklist (Manual `[YOU]`)

1. Generate a signing keystore once (`keytool -genkey -v -keystore cue.jks -keyalg RSA -keysize 2048 -validity 10000 -alias cue`) and add its base64 + password to GitHub Secrets (or trigger a test tag).
2. Download the APK from GitHub Releases onto your Android phone and install it.
3. Add a title, tick an episode, turn on Airplane Mode, force-close the app, reopen it, and confirm the title/watch state persists offline in SQLite.
