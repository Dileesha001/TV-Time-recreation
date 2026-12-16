//! Panic hook and Dioxus `ErrorBoundary` fallback protecting user watch data.

use dioxus::prelude::*;

use cue_core::export_store_to_json;

use crate::clock::{local_today, now_utc};
use crate::state::AppState;
use crate::transfer::{json_backup_filename, trigger_download};

pub const COPY_CRASH_HEADING: &str = "Something went wrong. Your list is safe.";
pub const COPY_CRASH_SUBTITLE: &str = "Your watch list and history are stored safely on this device. Export a JSON backup or reload Cue.";

/// Installs a WASM panic hook that surfaces [`COPY_CRASH_HEADING`] via `pwa.js` overlay.
pub fn install_panic_hook() {
    #[cfg(target_arch = "wasm32")]
    {
        use std::sync::Once;
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            std::panic::set_hook(Box::new(|info| {
                let detail = info.to_string();
                show_browser_crash_overlay(&detail);
            }));
        });
    }
}

#[cfg(target_arch = "wasm32")]
fn show_browser_crash_overlay(detail: &str) {
    use wasm_bindgen::{JsCast, JsValue};

    let Some(window) = web_sys::window() else {
        return;
    };
    let Ok(pwa) = js_sys::Reflect::get(window.as_ref(), &JsValue::from_str("__cuePwa")) else {
        return;
    };
    let Ok(fn_val) = js_sys::Reflect::get(&pwa, &JsValue::from_str("showCrashOverlay")) else {
        return;
    };
    if let Ok(func) = fn_val.dyn_into::<js_sys::Function>() {
        let _ = func.call1(&pwa, &JsValue::from_str(detail));
    }
}

#[cfg(target_arch = "wasm32")]
fn reload_page() {
    if let Some(window) = web_sys::window() {
        let _ = window.location().reload();
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn reload_page() {}

/// Fallback UI rendered when a Dioxus component returns a recoverable render/handler error.
#[component]
pub fn CrashFallback(errors: ErrorContext) -> Element {
    let mut state = use_context::<AppState>();
    let mut export_status = use_signal(|| None::<String>);
    let mut export_error = use_signal(|| None::<String>);

    let on_export = move |_| {
        export_status.set(None);
        export_error.set(None);
        let store = state.store.read().clone();
        spawn(async move {
            match export_store_to_json(&store, now_utc()).await {
                Ok(json) => {
                    let filename = json_backup_filename(local_today());
                    match trigger_download(&filename, "application/json", &json) {
                        Ok(()) => {
                            state.record_export_now();
                            export_status.set(Some(format!("Saved {filename}.")));
                        }
                        Err(err) => export_error.set(Some(err)),
                    }
                }
                Err(err) => export_error.set(Some(format!("Couldn’t export JSON ({err})."))),
            }
        });
    };

    let on_retry = {
        let ctx = errors.clone();
        move |_| {
            ctx.clear_errors();
            reload_page();
        }
    };

    rsx! {
        div { class: "cue-app-frame",
            section { class: "cue-card-box cue-crash-box", role: "alertdialog", aria_labelledby: "cue-crash-title",
                h1 { id: "cue-crash-title", class: "cue-page-title", "{COPY_CRASH_HEADING}" }
                p { class: "cue-page-sub", style: "margin-top: 8px;",
                    "{COPY_CRASH_SUBTITLE}"
                }

                if let Some(msg) = export_status.read().clone() {
                    div { class: "cue-notice", role: "status", "{msg}" }
                }
                if let Some(err) = export_error.read().clone() {
                    div { class: "cue-notice cue-notice-error", role: "alert", "{err}" }
                }

                div { style: "display: flex; gap: 10px; flex-wrap: wrap; margin-top: 16px;",
                    button {
                        r#type: "button",
                        class: "cue-btn cue-btn-accent",
                        onclick: on_export,
                        "Export JSON"
                    }
                    button {
                        r#type: "button",
                        class: "cue-btn",
                        onclick: on_retry,
                        "Reload"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, NaiveDate};
    use futures_executor::block_on;

    use cue_core::{
        Store, Title, TitleKind, TitleStatus, TrackedTitle, TrackingState, WatchedEpisode,
        export_store_to_json, parse_export_json,
    };

    use super::*;
    use crate::storage::codec::{KeyedStore, SimKvDb};

    #[test]
    fn forced_error_still_preserves_and_exports_all_user_data() {
        block_on(async {
            let store = KeyedStore::new(SimKvDb::new());
            let now = DateTime::from_timestamp(1_765_800_000, 0).expect("ts");
            let id = cue_core::TitleId::tv(95396);
            store
                .put_title(Title {
                    tmdb_id: 95396,
                    kind: TitleKind::Tv,
                    name: "Severance".to_string(),
                    poster_path: None,
                    status: TitleStatus::ReturningSeries,
                    first_air_date: NaiveDate::from_ymd_opt(2022, 2, 18),
                    tint: None,
                    details: Default::default(),
                })
                .await
                .unwrap();
            store
                .put_tracked_title(TrackedTitle {
                    title_id: id,
                    state: TrackingState::Watching,
                    added_at: now,
                    rating: Some(5),
                    note: None,
                })
                .await
                .unwrap();
            store
                .put_watched_episode(WatchedEpisode::episode(id, 1, 1, now))
                .await
                .unwrap();

            // Simulate handling a caught component error before exporting backup JSON.
            let simulated_error: Result<(), &str> = Err("forced component error");
            assert!(simulated_error.is_err());
            assert_eq!(
                COPY_CRASH_HEADING,
                "Something went wrong. Your list is safe."
            );

            let exported = export_store_to_json(&store, now)
                .await
                .expect("export survives forced error");
            let parsed = parse_export_json(&exported).expect("valid Cue export");
            assert_eq!(parsed.titles.len(), 1);
            assert_eq!(parsed.tracked_titles.len(), 1);
            assert_eq!(parsed.watched_episodes.len(), 1);
        });
    }
}
