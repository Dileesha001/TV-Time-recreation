# Phase 3 Human Verification Checklists

The code, automated tests, and templates for Phase 3 are complete. Check off these manual passes on real devices before merging or checking off `[YOU]` items `3.3`, `3.6`, `3.9`, and `3.13` in `temp_files/cue-task-list.md`:

## 3.3 Offline test pass
- [x] Visit `https://cue-app-d2i.pages.dev` online once and track at least one show so the Service Worker caches the shell + images.
- [x] Enable Airplane Mode / DevTools Offline:
  - [x] Reload page: app opens cleanly with the calm offline banner.
  - [x] Search screen: displays calm offline notice instead of hanging.
  - [x] Tonight / Up Next screen: renders cached queue and Caught up list.
  - [x] Mark episode watched + Undo: persists immediately in IndexedDB offline.
  - [x] Library screen: filters, sorts, and virtualizes without errors.
  - [x] You tab -> Export JSON / CSV: downloads full local backup offline.

## 3.6 Accessibility pass
- [x] Run Chrome Lighthouse Accessibility audit (target **95+**).
- [x] Verify keyboard-only navigation (`Tab`, `Shift+Tab`, `Enter`, `Space`) across all 4 tabs, search, title detail, episode detail, ratings, and modal/export actions, including the `Skip to content` link.
- [x] Test at **200% browser zoom** and narrow `360px` up to `1440px` desktop widths (no clipped controls or horizontal scrolling).
- [x] Test with `prefers-reduced-motion: reduce` enabled.
- [x] Spot-check VoiceOver (iOS/macOS) or TalkBack (Android) on tick buttons, tabs, episode links, and star ratings.

## 3.9 Copy audit
- [x] Walk through Dark and Light themes reading headings, buttons, empty states, and error banners:
  - [x] Confirm one verb per action (`Mark watched` / `Undo`, `Export JSON`, `Export CSV`).
  - [x] Confirm sentence case and zero apologies (`sorry`, `oops`) in errors or notices.

## 3.13 Private beta 1
- [x] Share `https://cue-app-d2i.pages.dev` with 3–5 testers along with the **Private Beta Feedback** GitHub Issue template (`.github/ISSUE_TEMPLATE/beta-feedback.yml`).
- [x] Triage incoming beta issues and track top fixes.
