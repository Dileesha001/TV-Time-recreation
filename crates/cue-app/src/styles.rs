//! Design system CSS, palette tokens (Harbor/Deck dark + Paper light), and self-hosted fonts.

use dioxus::prelude::*;

const BRICOLAGE_600: Asset = asset!("/assets/fonts/bricolage-grotesque-600.woff2");
const BRICOLAGE_700: Asset = asset!("/assets/fonts/bricolage-grotesque-700.woff2");
const ATKINSON_400: Asset = asset!("/assets/fonts/atkinson-hyperlegible-next-400.woff2");
const ATKINSON_600: Asset = asset!("/assets/fonts/atkinson-hyperlegible-next-600.woff2");
const ATKINSON_700: Asset = asset!("/assets/fonts/atkinson-hyperlegible-next-700.woff2");

/// Builds the full stylesheet string with resolved self-hosted font URLs.
pub fn build_stylesheet() -> String {
    format!(
        r#"
@font-face {{
    font-family: 'Bricolage Grotesque';
    src: url('{BRICOLAGE_600}') format('woff2');
    font-weight: 600;
    font-style: normal;
    font-display: swap;
}}
@font-face {{
    font-family: 'Bricolage Grotesque';
    src: url('{BRICOLAGE_700}') format('woff2');
    font-weight: 700;
    font-style: normal;
    font-display: swap;
}}
@font-face {{
    font-family: 'Atkinson Hyperlegible Next';
    src: url('{ATKINSON_400}') format('woff2');
    font-weight: 400;
    font-style: normal;
    font-display: swap;
}}
@font-face {{
    font-family: 'Atkinson Hyperlegible Next';
    src: url('{ATKINSON_600}') format('woff2');
    font-weight: 600;
    font-style: normal;
    font-display: swap;
}}
@font-face {{
    font-family: 'Atkinson Hyperlegible Next';
    src: url('{ATKINSON_700}') format('woff2');
    font-weight: 700;
    font-style: normal;
    font-display: swap;
}}

:root,
.cue-theme-root[data-theme="dark"] {{
    --bg: #13273D;
    --surface: #1D3A57;
    --text: #E8EEF4;
    --text-muted: #8FA6BD;
    --accent: #FFB224;
    --accent-ink: #13273D;
    --seen: #3CC9A8;
    --seen-ink: #13273D;
    --hairline: rgba(143, 166, 189, 0.22);
    --hairline-soft: rgba(143, 166, 189, 0.12);
    --focus-ring: #FFB224;
    --nav-bg: rgba(19, 39, 61, 0.96);
}}

.cue-theme-root[data-theme="light"] {{
    --bg: #F3F6F9;
    --surface: #FFFFFF;
    --text: #13273D;
    --text-muted: #455C73;
    --accent: #8A5200;
    --accent-ink: #FFFFFF;
    --seen: #0E8F77;
    --seen-ink: #FFFFFF;
    --hairline: rgba(19, 39, 61, 0.16);
    --hairline-soft: rgba(19, 39, 61, 0.08);
    --focus-ring: #8A5200;
    --nav-bg: rgba(243, 246, 249, 0.96);
}}

@media (prefers-color-scheme: light) {{
    .cue-theme-root[data-theme="system"] {{
        --bg: #F3F6F9;
        --surface: #FFFFFF;
        --text: #13273D;
        --text-muted: #455C73;
        --accent: #8A5200;
        --accent-ink: #FFFFFF;
        --seen: #0E8F77;
        --seen-ink: #FFFFFF;
        --hairline: rgba(19, 39, 61, 0.16);
        --hairline-soft: rgba(19, 39, 61, 0.08);
        --focus-ring: #8A5200;
        --nav-bg: rgba(243, 246, 249, 0.96);
    }}
}}

:root {{
    --font-display: 'Bricolage Grotesque', system-ui, -apple-system, sans-serif;
    --font-body: 'Atkinson Hyperlegible Next', system-ui, -apple-system, sans-serif;
    --fs-12: 0.75rem;
    --fs-14: 0.875rem;
    --fs-16: 1rem;
    --fs-20: 1.25rem;
    --fs-26: 1.625rem;
    --fs-34: 2.125rem;
}}

* {{
    box-sizing: border-box;
}}

html,
body {{
    margin: 0;
    padding: 0;
    min-height: 100%;
    font-family: var(--font-body);
    font-size: var(--fs-16);
    line-height: 1.5;
    background: #13273D;
}}

.cue-theme-root {{
    min-height: 100vh;
    background: var(--bg);
    color: var(--text);
    font-family: var(--font-body);
}}

.cue-app-frame {{
    max-width: 720px;
    margin: 0 auto;
    min-height: 100vh;
    padding: 20px 16px 104px;
}}

a {{
    color: inherit;
    text-decoration: none;
}}

button,
input,
select {{
    font-family: inherit;
    font-size: inherit;
    color: inherit;
}}

:focus-visible {{
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
}}

h1, h2, h3 {{
    font-family: var(--font-display);
    margin: 0;
    letter-spacing: -0.01em;
}}

p {{
    margin: 0;
    max-width: 68ch;
}}

.cue-num {{
    font-variant-numeric: tabular-nums;
}}

/* Top page header */
.cue-top-bar {{
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 16px;
}}

.cue-page-title {{
    font-size: var(--fs-26);
    font-weight: 700;
    line-height: 1.2;
}}

.cue-page-sub {{
    font-size: var(--fs-14);
    color: var(--text-muted);
    margin-top: 4px;
}}

.cue-text-link {{
    display: inline-flex;
    align-items: center;
    min-height: 44px;
    padding: 0 10px;
    font-size: var(--fs-14);
    font-weight: 600;
    color: var(--accent);
    border-radius: 8px;
}}

.cue-text-link:hover {{
    text-decoration: underline;
}}

/* Rows */
.cue-list {{
    border-top: 1px solid var(--hairline);
}}

.cue-row {{
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 12px 2px;
    border-bottom: 1px solid var(--hairline-soft);
    touch-action: pan-y;
    transition: transform 120ms ease;
}}

.cue-row-main {{
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 14px;
}}

.cue-row-info {{
    flex: 1;
    min-width: 0;
}}

.cue-row-title {{
    display: block;
    font-family: var(--font-display);
    font-size: var(--fs-20);
    font-weight: 600;
    line-height: 1.25;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}}

.cue-ep-link {{
    display: block;
    text-decoration: underline;
    text-decoration-color: var(--hairline);
    text-underline-offset: 3px;
}}

.cue-ep-link:hover {{
    color: var(--accent);
    text-decoration-color: var(--accent);
}}

.cue-row-meta {{
    font-size: var(--fs-14);
    color: var(--text-muted);
    margin-top: 2px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}}

.cue-progress-line {{
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 6px;
    font-size: var(--fs-12);
    color: var(--text-muted);
}}

.cue-progress-track {{
    flex: 0 1 120px;
    height: 4px;
    background: var(--hairline);
    border-radius: 999px;
    overflow: hidden;
}}

.cue-progress-fill {{
    height: 100%;
    background: var(--seen);
    border-radius: 999px;
}}

/* Poster */
.cue-poster {{
    flex-shrink: 0;
    width: 44px;
    height: 66px;
    border-radius: 4px;
    overflow: hidden;
    background: var(--surface);
    display: flex;
    align-items: center;
    justify-content: center;
}}

.cue-poster-lg {{
    width: 84px;
    height: 126px;
    border-radius: 6px;
}}

.cue-poster img {{
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
}}

.cue-poster-placeholder {{
    font-family: var(--font-display);
    font-weight: 700;
    font-size: var(--fs-20);
    color: #E8EEF4;
    opacity: 0.9;
}}

/* Tick button: 48x48 target, single Standby accent -> Seen fill */
.cue-tick {{
    flex-shrink: 0;
    width: 48px;
    height: 48px;
    border-radius: 24px;
    border: 2px solid var(--accent);
    background: transparent;
    color: var(--accent);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    padding: 0;
    user-select: none;
    -webkit-tap-highlight-color: transparent;
    transition: background-color 200ms ease, border-color 200ms ease, color 200ms ease;
}}

.cue-tick.is-seen {{
    background: var(--seen);
    border-color: var(--seen);
    color: var(--seen-ink);
}}

.cue-tick-wide {{
    width: auto;
    min-width: 168px;
    padding: 0 20px;
    gap: 10px;
    font-weight: 600;
    font-size: var(--fs-16);
}}

@media (prefers-reduced-motion: reduce) {{
    .cue-tick,
    .cue-row {{
        transition: none;
    }}
}}

/* Section headers */
.cue-section-heading {{
    font-family: var(--font-body);
    font-size: var(--fs-14);
    font-weight: 600;
    color: var(--text-muted);
    margin: 24px 0 8px;
}}

/* Buttons and pills */
.cue-btn {{
    min-height: 44px;
    padding: 8px 14px;
    border-radius: 8px;
    border: 1px solid var(--hairline);
    background: var(--surface);
    color: var(--text);
    font-size: var(--fs-14);
    font-weight: 600;
    cursor: pointer;
}}

.cue-btn-accent {{
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
}}

.cue-btn-ghost {{
    background: transparent;
    border-color: transparent;
    color: var(--text-muted);
}}

.cue-btn-sm {{
    min-height: 36px;
    padding: 4px 10px;
    font-size: var(--fs-12);
}}

/* Inputs */
.cue-input,
.cue-select {{
    width: 100%;
    min-height: 44px;
    padding: 10px 12px;
    border-radius: 8px;
    border: 1px solid var(--hairline);
    background: var(--surface);
    color: var(--text);
    font-size: var(--fs-16);
}}

.cue-input::placeholder {{
    color: var(--text-muted);
}}

/* Title page flat tint header */
.cue-title-banner {{
    margin: -20px -16px 20px;
    padding: 16px 16px 24px;
    color: #E8EEF4;
}}

.cue-title-banner-nav {{
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 14px;
}}

.cue-title-banner-nav a,
.cue-title-banner-nav button {{
    min-height: 44px;
    display: inline-flex;
    align-items: center;
    color: #E8EEF4;
    background: transparent;
    border: none;
    font-size: var(--fs-14);
    font-weight: 600;
    cursor: pointer;
    padding: 0 6px;
}}

.cue-title-hero {{
    display: flex;
    gap: 16px;
    align-items: flex-start;
}}

.cue-title-hero h1 {{
    font-size: var(--fs-26);
    line-height: 1.15;
    color: #E8EEF4;
}}

.cue-title-meta {{
    font-size: var(--fs-14);
    color: rgba(232, 238, 244, 0.85);
    margin-top: 6px;
}}

.cue-title-controls {{
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    margin-top: 12px;
}}

.cue-title-controls select {{
    min-height: 40px;
    padding: 6px 10px;
    border-radius: 8px;
    border: 1px solid rgba(232, 238, 244, 0.35);
    background: rgba(19, 39, 61, 0.45);
    color: #E8EEF4;
    font-size: var(--fs-14);
}}

.cue-title-controls button {{
    min-height: 40px;
    padding: 6px 12px;
    border-radius: 8px;
    border: 1px solid rgba(232, 238, 244, 0.35);
    background: rgba(19, 39, 61, 0.35);
    color: #E8EEF4;
    font-size: var(--fs-14);
    cursor: pointer;
}}

/* Season chips */
.cue-chips-bar {{
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    margin-bottom: 12px;
}}

.cue-chips {{
    display: flex;
    gap: 8px;
    overflow-x: auto;
    padding-bottom: 4px;
}}

.cue-chip {{
    min-height: 40px;
    padding: 6px 14px;
    border-radius: 999px;
    border: 1px solid var(--hairline);
    background: transparent;
    color: var(--text-muted);
    font-size: var(--fs-14);
    font-weight: 600;
    white-space: nowrap;
    cursor: pointer;
}}

.cue-chip.is-active {{
    background: var(--surface);
    border-color: var(--accent);
    color: var(--text);
}}

/* Library filter tabs & controls */
.cue-filter-tabs {{
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-bottom: 12px;
}}

.cue-filter-tab {{
    min-height: 40px;
    padding: 6px 10px;
    border: none;
    border-bottom: 2px solid transparent;
    background: transparent;
    color: var(--text-muted);
    font-size: var(--fs-14);
    font-weight: 600;
    cursor: pointer;
}}

.cue-filter-tab.is-active {{
    color: var(--text);
    border-bottom-color: var(--accent);
}}

.cue-library-tools {{
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 10px;
    margin-bottom: 12px;
}}

.cue-virtual-viewport {{
    height: 62vh;
    min-height: 360px;
    max-height: 680px;
    overflow-y: auto;
    position: relative;
    border-top: 1px solid var(--hairline);
}}

.cue-virtual-row {{
    height: 76px;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px 2px;
    border-bottom: 1px solid var(--hairline-soft);
}}

/* Notices, empty states, error states */
.cue-notice {{
    padding: 12px 14px;
    border-radius: 8px;
    background: var(--surface);
    border: 1px solid var(--hairline);
    font-size: var(--fs-14);
    color: var(--text-muted);
    margin: 12px 0;
}}

.cue-notice-error {{
    border-color: var(--accent);
    color: var(--text);
}}

.cue-notice-row {{
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
}}

.cue-card-box {{
    padding: 14px;
    border-radius: 10px;
    background: var(--surface);
    border: 1px solid var(--hairline);
}}

.cue-setting-row {{
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 10px 0;
    border-bottom: 1px solid var(--hairline-soft);
}}

.cue-switch {{
    min-width: 64px;
    min-height: 44px;
    padding: 6px 14px;
    border-radius: 999px;
    border: 1px solid var(--hairline);
    background: var(--surface);
    color: var(--text-muted);
    font-size: var(--fs-14);
    font-weight: 700;
    cursor: pointer;
}}

.cue-switch.is-on {{
    background: var(--seen);
    border-color: var(--seen);
    color: var(--seen-ink);
}}

.cue-file-label {{
    display: inline-flex;
    align-items: center;
    cursor: pointer;
}}

.cue-sr-only {{
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0, 0, 0, 0);
    white-space: nowrap;
}}

.cue-preview-list {{
    margin: 0;
    padding-left: 18px;
    font-size: var(--fs-14);
    color: var(--text-muted);
}}

.cue-btn-danger {{
    border-color: #E06C75;
    color: #E06C75;
}}

.cue-danger-box {{
    border-color: #E06C75;
}}

.cue-about-brand {{
    font-size: var(--fs-26);
    margin-bottom: 6px;
}}

.cue-tmdb-logo {{
    display: block;
    width: 96px;
    max-width: 100%;
    height: auto;
}}

.cue-empty {{
    padding: 28px 4px;
    color: var(--text-muted);
    font-size: var(--fs-16);
}}

/* Undo bar */
.cue-undo-bar {{
    position: fixed;
    left: 50%;
    transform: translateX(-50%);
    bottom: 72px;
    width: min(688px, calc(100vw - 24px));
    background: var(--surface);
    border: 1px solid var(--hairline);
    border-radius: 10px;
    padding: 10px 14px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    z-index: 40;
}}

.cue-undo-btn {{
    min-height: 40px;
    padding: 6px 14px;
    border-radius: 8px;
    border: none;
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 700;
    font-size: var(--fs-14);
    cursor: pointer;
}}

/* Bottom 4-tab bar */
.cue-bottom-nav {{
    position: fixed;
    left: 0;
    right: 0;
    bottom: 0;
    background: var(--nav-bg);
    border-top: 1px solid var(--hairline);
    backdrop-filter: blur(8px);
    z-index: 30;
}}

.cue-bottom-nav-inner {{
    max-width: 720px;
    margin: 0 auto;
    display: grid;
    grid-template-columns: repeat(4, 1fr);
}}

.cue-nav-tab {{
    min-height: 58px;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: var(--fs-14);
    font-weight: 600;
    color: var(--text-muted);
    border-top: 2px solid transparent;
}}

.cue-nav-tab[aria-current="page"] {{
    color: var(--accent);
    border-top-color: var(--accent);
}}

/* Episode detail page */
.cue-ep-hero {{
    margin: -18px -16px 18px;
    padding: 16px 16px 22px;
    color: #E8EEF4;
}}

.cue-ep-still-wrap {{
    position: relative;
    width: 100%;
    aspect-ratio: 16 / 9;
    border-radius: 10px;
    overflow: hidden;
    background: rgba(19, 39, 61, 0.45);
    margin-bottom: 14px;
}}

.cue-ep-still-img {{
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    transition: filter 200ms ease, transform 200ms ease;
}}

.cue-ep-still-img.is-blurred {{
    filter: blur(22px) brightness(0.75);
    transform: scale(1.08);
}}

.cue-ep-still-fallback {{
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    font-family: var(--font-display);
    font-size: var(--fs-26);
    font-weight: 700;
    color: rgba(232, 238, 244, 0.85);
    letter-spacing: 0.04em;
}}

.cue-ep-badges {{
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-bottom: 6px;
}}

.cue-ep-code {{
    font-size: var(--fs-14);
    font-weight: 700;
    color: #FFB224;
    letter-spacing: 0.03em;
}}

.cue-ep-badge {{
    display: inline-flex;
    align-items: center;
    padding: 2px 9px;
    border-radius: 999px;
    background: rgba(232, 238, 244, 0.16);
    border: 1px solid rgba(232, 238, 244, 0.28);
    color: #E8EEF4;
    font-size: var(--fs-12);
    font-weight: 600;
}}

.cue-ep-title {{
    font-family: var(--font-display);
    font-size: var(--fs-26);
    line-height: 1.15;
    color: #E8EEF4;
    margin: 2px 0 6px;
}}

.cue-ep-section {{
    margin-bottom: 20px;
}}

.cue-ep-watch-row {{
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    margin-bottom: 10px;
}}

.cue-ep-overview {{
    font-size: var(--fs-16);
    line-height: 1.55;
    color: var(--text);
}}

.cue-ep-spoiler-card {{
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
}}

.cue-stars {{
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin: 10px 0;
}}

.cue-star-btn {{
    min-width: 44px;
    min-height: 44px;
    border-radius: 8px;
    border: 1px solid var(--hairline);
    background: var(--bg);
    color: var(--text-muted);
    font-size: 22px;
    line-height: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
}}

.cue-star-btn.is-active {{
    border-color: var(--accent);
    color: var(--accent);
    background: var(--surface);
}}

.cue-community-box {{
    margin-top: 12px;
    padding: 10px 12px;
    border-radius: 8px;
    border: 1px solid var(--hairline);
    background: var(--bg);
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
}}

.cue-community-score {{
    font-family: var(--font-display);
    font-size: var(--fs-20);
    font-weight: 700;
    color: var(--seen);
}}

.cue-mood-row {{
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
}}

.cue-mood-pill {{
    min-height: 40px;
    padding: 6px 12px;
    border-radius: 999px;
    border: 1px solid var(--hairline);
    background: var(--surface);
    color: var(--text-muted);
    font-size: var(--fs-14);
    font-weight: 600;
    cursor: pointer;
}}

.cue-mood-pill.is-selected {{
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
}}

.cue-note-input {{
    width: 100%;
    min-height: 88px;
    padding: 10px 12px;
    border-radius: 8px;
    border: 1px solid var(--hairline);
    background: var(--surface);
    color: var(--text);
    font-family: var(--font-body);
    font-size: var(--fs-16);
    resize: vertical;
}}

.cue-credits-list {{
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: var(--fs-14);
}}

.cue-guest-strip {{
    display: flex;
    gap: 12px;
    overflow-x: auto;
    padding-bottom: 6px;
}}

.cue-guest-card {{
    flex: 0 0 112px;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 6px;
    padding: 10px 8px;
    border-radius: 10px;
    background: var(--surface);
    border: 1px solid var(--hairline);
}}

.cue-guest-avatar {{
    width: 64px;
    height: 64px;
    border-radius: 999px;
    overflow: hidden;
    background: var(--bg);
    border: 1px solid var(--hairline);
    display: flex;
    align-items: center;
    justify-content: center;
    font-family: var(--font-display);
    font-weight: 700;
    color: var(--text-muted);
}}

.cue-guest-avatar img {{
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
}}

.cue-guest-name {{
    font-size: var(--fs-12);
    font-weight: 700;
    color: var(--text);
    line-height: 1.25;
}}

.cue-guest-char {{
    font-size: var(--fs-12);
    color: var(--text-muted);
    line-height: 1.2;
}}

.cue-ep-nav-bar {{
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
    margin-top: 24px;
    padding-top: 16px;
    border-top: 1px solid var(--hairline);
}}

.cue-ep-nav-btn {{
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-height: 48px;
    padding: 10px 12px;
    border-radius: 8px;
    border: 1px solid var(--hairline);
    background: var(--surface);
    color: var(--text);
    text-align: left;
}}

.cue-ep-nav-btn.is-right {{
    text-align: right;
}}

.cue-series-end-card {{
    display: flex;
    flex-direction: column;
    gap: 8px;
}}

.cue-series-end-title {{
    font-family: var(--font-display);
    font-size: var(--fs-26);
    line-height: 1.2;
    color: var(--text);
}}

.cue-release-pill {{
    display: inline-flex;
    align-items: center;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--bg);
    border: 1px solid var(--seen);
    color: var(--seen);
    font-size: var(--fs-12);
    font-weight: 700;
}}

.cue-next-cta {{
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    border-color: var(--accent);
}}

/* Title overview, ratings, watch providers, companies, and main actors */
.cue-title-details {{
    display: flex;
    flex-direction: column;
    gap: 16px;
    margin-bottom: 22px;
}}

.cue-rating-strip {{
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
}}

.cue-rating-pill {{
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 36px;
    padding: 4px 12px;
    border-radius: 999px;
    background: var(--surface);
    border: 1px solid var(--hairline);
    color: var(--text);
    font-size: var(--fs-14);
    font-weight: 600;
}}

.cue-imdb-pill {{
    border-color: var(--accent);
    color: var(--accent);
}}

.cue-provider-group {{
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 10px;
}}

.cue-provider-chips {{
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
}}

.cue-provider-chip {{
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 5px 10px;
    border-radius: 8px;
    background: var(--bg);
    border: 1px solid var(--hairline);
    color: var(--text);
    font-size: var(--fs-12);
    font-weight: 600;
}}

.cue-provider-logo {{
    width: 22px;
    height: 22px;
    border-radius: 5px;
    object-fit: cover;
    display: block;
}}

.cue-company-list {{
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 4px;
}}

@media (prefers-reduced-motion: reduce) {{
    .cue-ep-still-img {{
        transition: none;
    }}
}}

/* Wide screen framing */
@media (min-width: 760px) {{
    .cue-app-frame {{
        padding: 28px 24px 110px;
    }}
    .cue-title-banner {{
        margin: -28px -24px 24px;
        padding: 20px 24px 28px;
        border-radius: 0 0 10px 10px;
    }}
    .cue-ep-hero {{
        margin: -28px -24px 24px;
        padding: 20px 24px 26px;
        border-radius: 0 0 10px 10px;
    }}
}}
"#
    )
}
