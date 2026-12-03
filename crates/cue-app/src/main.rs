//! Dioxus web/PWA frontend for Cue (Phase 0 Spike A: 500-title virtualised list).

use dioxus::prelude::*;

const TOTAL_ITEMS: usize = 500;
const ROW_HEIGHT_PX: f64 = 72.0;
const VIEWPORT_HEIGHT_PX: f64 = 640.0;
const OVERSCAN_ROWS: usize = 5;

#[derive(Clone, PartialEq)]
struct FakeTitle {
    id: usize,
    name: String,
    episode: String,
    watched: bool,
}

fn main() {
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    let mut titles = use_signal(|| {
        (0..TOTAL_ITEMS)
            .map(|i| FakeTitle {
                id: i,
                name: format!("Show Title {}", i + 1),
                episode: format!("S{:02} E{:02} · 42 min", (i % 5) + 1, (i % 12) + 1),
                watched: false,
            })
            .collect::<Vec<_>>()
    });

    let mut scroll_top = use_signal(|| 0.0_f64);

    let current_scroll = *scroll_top.read();
    let start_idx = ((current_scroll / ROW_HEIGHT_PX).floor() as isize - OVERSCAN_ROWS as isize)
        .max(0) as usize;
    let visible_count = (VIEWPORT_HEIGHT_PX / ROW_HEIGHT_PX).ceil() as usize + OVERSCAN_ROWS * 2;
    let end_idx = (start_idx + visible_count).min(TOTAL_ITEMS);
    let total_height = TOTAL_ITEMS as f64 * ROW_HEIGHT_PX;
    let offset_y = start_idx as f64 * ROW_HEIGHT_PX;

    let watched_count = titles.read().iter().filter(|t| t.watched).count();

    rsx! {
        style { {SPIKE_CSS} }
        main { class: "cue-shell",
            header { class: "cue-header",
                h1 { "Tonight (Spike A)" }
                p { class: "cue-sub", "{watched_count} of {TOTAL_ITEMS} marked watched" }
            }
            div {
                class: "cue-viewport",
                style: "height: {VIEWPORT_HEIGHT_PX}px; overflow-y: auto; position: relative;",
                onscroll: move |evt| {
                    scroll_top.set(evt.data().scroll_top());
                },
                div {
                    style: "height: {total_height}px; position: relative;",
                    div {
                        style: "position: absolute; top: {offset_y}px; left: 0; right: 0;",
                        for idx in start_idx..end_idx {
                            {
                                let item = titles.read()[idx].clone();
                                let pressed = item.watched;
                                rsx! {
                                    div {
                                        key: "{item.id}",
                                        class: "cue-row",
                                        style: "height: {ROW_HEIGHT_PX}px;",
                                        div { class: "cue-meta",
                                            div { class: "cue-title", "{item.name}" }
                                            div { class: "cue-ep", "{item.episode}" }
                                        }
                                        button {
                                            class: if pressed { "cue-tick is-seen" } else { "cue-tick" },
                                            aria_pressed: "{pressed}",
                                            aria_label: "Mark {item.name} watched",
                                            onclick: move |_| {
                                                let mut list = titles.write();
                                                if let Some(entry) = list.get_mut(idx) {
                                                    entry.watched = !entry.watched;
                                                }
                                            },
                                            if pressed { "✓" } else { "○" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

const SPIKE_CSS: &str = r#"
:root {
    --harbor: #13273D;
    --deck: #1D3A57;
    --fog: #E8EEF4;
    --slate: #8FA6BD;
    --standby: #FFB224;
    --seen: #3CC9A8;
}
* { box-sizing: border-box; }
body {
    margin: 0;
    background: var(--harbor);
    color: var(--fog);
    font-family: system-ui, -apple-system, sans-serif;
}
.cue-shell {
    max-width: 600px;
    margin: 0 auto;
    padding: 16px;
}
.cue-header h1 {
    margin: 0 0 4px 0;
    font-size: 26px;
}
.cue-sub {
    margin: 0 0 12px 0;
    color: var(--slate);
    font-size: 14px;
}
.cue-viewport {
    border-top: 1px solid rgba(143, 166, 189, 0.2);
}
.cue-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 8px;
    border-bottom: 1px solid rgba(143, 166, 189, 0.15);
}
.cue-title {
    font-size: 16px;
    font-weight: 600;
}
.cue-ep {
    font-size: 14px;
    color: var(--slate);
    font-variant-numeric: tabular-nums;
}
.cue-tick {
    min-width: 48px;
    min-height: 48px;
    border-radius: 24px;
    border: 2px solid var(--standby);
    background: transparent;
    color: var(--standby);
    font-size: 20px;
    cursor: pointer;
    transition: background-color 200ms ease, color 200ms ease, border-color 200ms ease;
}
.cue-tick.is-seen {
    background: var(--seen);
    border-color: var(--seen);
    color: var(--harbor);
}
"#;
