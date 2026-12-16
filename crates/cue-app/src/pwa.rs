//! Bridge to browser PWA install prompt, Service Worker update lifecycle, and `<meta theme-color>`.

use cue_core::ThemePreference;
use dioxus::prelude::Signal;

/// Availability of installing Cue to the user's home screen or desktop.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InstallStatus {
    Available,
    IosHint,
    Installed,
    #[default]
    Unavailable,
}

/// Live PWA installation and Service Worker update state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PwaStatus {
    pub install: InstallStatus,
    pub update_ready: bool,
}

/// Reads current install and Service Worker update readiness from `window.__cuePwa`.
pub fn read_pwa_status() -> PwaStatus {
    #[cfg(target_arch = "wasm32")]
    {
        wasm_impl::read_pwa_status()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        PwaStatus::default()
    }
}

/// Subscribes to `cue-pwa-change` browser events to keep `signal` synchronized.
pub fn install_pwa_listener(signal: Signal<PwaStatus>) {
    #[cfg(target_arch = "wasm32")]
    {
        wasm_impl::install_pwa_listener(signal);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = signal;
    }
}

/// Opens the browser's deferred install prompt when available.
pub fn trigger_install_prompt() {
    #[cfg(target_arch = "wasm32")]
    wasm_impl::call_pwa_bool_fn("promptInstall");
}

/// Activates a waiting Service Worker and reloads the page cleanly.
pub fn trigger_sw_update() {
    #[cfg(target_arch = "wasm32")]
    wasm_impl::call_pwa_bool_fn("applyUpdate");
}

/// Synchronizes `data-theme` on `<html>` and updates `<meta name="theme-color">` for dark/light parity.
pub fn sync_document_theme(pref: ThemePreference) {
    #[cfg(target_arch = "wasm32")]
    {
        wasm_impl::sync_document_theme(pref);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = pref;
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm_impl {
    use dioxus::prelude::*;
    use wasm_bindgen::JsCast;
    use wasm_bindgen::JsValue;
    use wasm_bindgen::closure::Closure;

    use cue_core::ThemePreference;

    use super::{InstallStatus, PwaStatus};

    fn cue_pwa_obj() -> Option<JsValue> {
        let window = web_sys::window()?;
        let val = js_sys::Reflect::get(window.as_ref(), &JsValue::from_str("__cuePwa")).ok()?;
        if val.is_undefined() || val.is_null() {
            None
        } else {
            Some(val)
        }
    }

    pub fn call_pwa_bool_fn(name: &str) -> bool {
        let Some(obj) = cue_pwa_obj() else {
            return false;
        };
        let Ok(fn_val) = js_sys::Reflect::get(&obj, &JsValue::from_str(name)) else {
            return false;
        };
        let Ok(func) = fn_val.dyn_into::<js_sys::Function>() else {
            return false;
        };
        func.call0(&obj)
            .ok()
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    pub fn read_pwa_status() -> PwaStatus {
        let install = if call_pwa_bool_fn("isStandalone") {
            InstallStatus::Installed
        } else if call_pwa_bool_fn("canInstall") {
            InstallStatus::Available
        } else if call_pwa_bool_fn("isIosHint") {
            InstallStatus::IosHint
        } else {
            InstallStatus::Unavailable
        };
        let update_ready = call_pwa_bool_fn("hasUpdate");
        PwaStatus {
            install,
            update_ready,
        }
    }

    pub fn install_pwa_listener(mut signal: Signal<PwaStatus>) {
        let Some(window) = web_sys::window() else {
            return;
        };
        signal.set(read_pwa_status());
        let cb = Closure::wrap(Box::new(move || {
            signal.set(read_pwa_status());
        }) as Box<dyn FnMut()>);
        let _ =
            window.add_event_listener_with_callback("cue-pwa-change", cb.as_ref().unchecked_ref());
        cb.forget();
    }

    pub fn sync_document_theme(pref: ThemePreference) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let Some(document) = window.document() else {
            return;
        };
        let attr = match pref {
            ThemePreference::System => "system",
            ThemePreference::Dark => "dark",
            ThemePreference::Light => "light",
        };
        if let Some(root) = document.document_element() {
            let _ = root.set_attribute("data-theme", attr);
        }

        let effective_light = match pref {
            ThemePreference::Light => true,
            ThemePreference::Dark => false,
            ThemePreference::System => window
                .match_media("(prefers-color-scheme: light)")
                .ok()
                .flatten()
                .is_some_and(|mql| mql.matches()),
        };

        let color = if effective_light {
            "#F3F6F9"
        } else {
            "#13273D"
        };
        if let Ok(Some(meta)) = document.query_selector(r#"meta[name="theme-color"]"#) {
            let _ = meta.set_attribute("content", color);
        }
    }
}
