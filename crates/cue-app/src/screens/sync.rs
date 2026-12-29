//! Encrypted sync & multi-device pairing screen (Task 5.9): QR code, short pairing code,
//! device list with revocation, manual Sync Now, and Delete Remote Sync Data.

use dioxus::core::spawn_forever;
use dioxus::prelude::*;

use cue_core::{
    PairingPayload, SyncCredentials, SyncDeviceInfo, SyncState, collect_synced_title_ids,
    create_sync_credentials, generate_pairing_code, generate_random_hex, unwrap_pairing_payload,
    wrap_pairing_payload,
};

use crate::api::ApiClient;
use crate::app::Route;
use crate::components::status_banner::{ErrorBanner, OfflineBanner};
use crate::state::AppState;
use crate::sync_client::{
    bearer_for_creds, clear_sync_credentials, clear_sync_state, load_sync_credentials,
    load_sync_state, render_qr_svg, run_sync_cycle, save_sync_credentials,
};

#[derive(Clone, PartialEq)]
struct GeneratedPairingBundle {
    pair_uri: String,
    qr_svg: Option<String>,
    pairing_code: String,
    rendezvous_id: String,
}

fn short_id(raw: &str) -> String {
    if raw.len() <= 12 {
        raw.to_string()
    } else {
        format!("{}…{}", &raw[..6], &raw[raw.len() - 4..])
    }
}

async fn refresh_missing_titles(mut state: AppState) {
    let store = state.store.read().clone();
    if let Ok(ids) = collect_synced_title_ids(&store).await {
        let missing: Vec<_> = {
            let titles = state.titles.read();
            ids.into_iter()
                .filter(|id| !titles.contains_key(id))
                .collect()
        };
        for id in missing.into_iter().take(15) {
            let _ = state.refresh_title_from_api(id).await;
        }
    }
}

/// Encrypted multi-device sync & pairing management page (`/sync`).
#[component]
pub fn SyncScreen() -> Element {
    let mut state = use_context::<AppState>();
    let global_error = state.last_error.read().clone();

    let mut creds_sig = use_signal(load_sync_credentials);
    let mut sync_state_sig = use_signal(load_sync_state);
    let mut devices_sig = use_signal(Vec::<SyncDeviceInfo>::new);
    let mut pairing_bundle = use_signal(|| None::<GeneratedPairingBundle>);
    let mut busy = use_signal(|| false);
    let mut notice = use_signal(|| None::<String>);
    let mut sync_error = use_signal(|| None::<String>);
    let mut confirm_remote_wipe = use_signal(|| false);

    // Join inputs (either pasted cue-pair:// link or locator + XXXX-XXXX short code)
    let mut join_uri_input = use_signal(String::new);
    let mut join_locator_input = use_signal(String::new);
    let mut join_code_input = use_signal(String::new);
    let mut loaded_devices = use_signal(|| false);

    // Load devices automatically once on mount if paired and online.
    {
        let existing_creds = creds_sig.peek().clone();
        if !*loaded_devices.peek() {
            loaded_devices.set(true);
            if let Some(c) = existing_creds
                && !*state.is_offline.peek()
            {
                let api = ApiClient::default();
                let bearer = bearer_for_creds(&c);
                spawn_forever(async move {
                    if let Ok(list) = api.sync_list_devices(&bearer).await {
                        devices_sig.set(list);
                    }
                });
            }
        }
    }

    let on_enable_sync = move |_| {
        sync_error.set(None);
        notice.set(None);
        busy.set(true);
        let api = ApiClient::default();
        let store = state.store.read().clone();
        spawn_forever(async move {
            let creds = match create_sync_credentials("Browser") {
                Ok(c) => c,
                Err(err) => {
                    busy.set(false);
                    sync_error.set(Some(err.to_string()));
                    return;
                }
            };
            if let Err(err) = api
                .sync_create_group(&creds.sync_id, &creds.device_id, &creds.device_token)
                .await
            {
                busy.set(false);
                sync_error.set(Some(err.user_message()));
                return;
            }
            save_sync_credentials(&creds);
            creds_sig.set(Some(creds.clone()));
            let mut st_sync = SyncState::default();
            match run_sync_cycle(&store, &api, &creds, &mut st_sync).await {
                Ok(res) => {
                    let remaining = st_sync.outbox.len();
                    sync_state_sig.set(st_sync);
                    state.record_manual_sync_result(Ok(remaining));
                    notice.set(Some(format!(
                        "Encrypted sync enabled. Uploaded {} records.",
                        res.pushed
                    )));
                    if let Ok(list) = api.sync_list_devices(&bearer_for_creds(&creds)).await {
                        devices_sig.set(list);
                    }
                }
                Err(err) => {
                    state.record_manual_sync_result(Err(err.clone()));
                    sync_error.set(Some(err));
                }
            }
            busy.set(false);
        });
    };

    let on_sync_now = move |_| {
        let Some(creds) = creds_sig.peek().clone() else {
            return;
        };
        sync_error.set(None);
        notice.set(None);
        busy.set(true);
        let api = ApiClient::default();
        let store = state.store.read().clone();
        let mut st_sync = sync_state_sig.peek().clone();
        spawn_forever(async move {
            match run_sync_cycle(&store, &api, &creds, &mut st_sync).await {
                Ok(res) => {
                    let remaining = st_sync.outbox.len();
                    sync_state_sig.set(st_sync);
                    state.record_manual_sync_result(Ok(remaining));
                    state.reload_from_store().await;
                    refresh_missing_titles(state).await;
                    notice.set(Some(format!(
                        "Synced: {} pushed, {} pulled ({} updated, {} removed).",
                        res.pushed, res.pulled, res.merge.applied, res.merge.tombstoned
                    )));
                    if let Ok(list) = api.sync_list_devices(&bearer_for_creds(&creds)).await {
                        devices_sig.set(list);
                    }
                }
                Err(err) => {
                    state.record_manual_sync_result(Err(err.clone()));
                    sync_error.set(Some(err));
                }
            }
            busy.set(false);
        });
    };

    let on_generate_pair = move |_| {
        let Some(creds) = creds_sig.peek().clone() else {
            return;
        };
        sync_error.set(None);
        notice.set(None);
        busy.set(true);
        let api = ApiClient::default();
        let bearer = bearer_for_creds(&creds);
        spawn_forever(async move {
            let (Ok(grant_id), Ok(bootstrap_token), Ok(pairing_code)) = (
                generate_random_hex(12),
                generate_random_hex(16),
                generate_pairing_code(),
            ) else {
                busy.set(false);
                sync_error.set(Some("Random generator failed.".to_string()));
                return;
            };

            if let Err(err) = api
                .sync_pair_grant(&bearer, &grant_id, &bootstrap_token)
                .await
            {
                busy.set(false);
                sync_error.set(Some(err.user_message()));
                return;
            }

            let payload = PairingPayload {
                sync_id: creds.sync_id.clone(),
                group_root_secret_b64: creds.group_root_secret_b64.clone(),
                bootstrap_token,
                grant_id,
            };
            let pair_uri = payload.to_pair_uri();
            let qr_svg = render_qr_svg(&pair_uri);
            let wrapped = match wrap_pairing_payload(&pairing_code, &payload) {
                Ok(w) => w,
                Err(err) => {
                    busy.set(false);
                    sync_error.set(Some(err.to_string()));
                    return;
                }
            };
            if let Err(err) = api.sync_pair_create(&bearer, &wrapped).await {
                busy.set(false);
                sync_error.set(Some(err.user_message()));
                return;
            }

            pairing_bundle.set(Some(GeneratedPairingBundle {
                pair_uri,
                qr_svg,
                pairing_code,
                rendezvous_id: wrapped.rendezvous_id,
            }));
            notice.set(Some(
                "Pairing code ready (expires in 5 minutes, single use).".to_string(),
            ));
            busy.set(false);
        });
    };

    let on_join_with_link = move |_| {
        let raw = join_uri_input.peek().clone();
        sync_error.set(None);
        notice.set(None);
        let payload = match PairingPayload::from_pair_input(&raw) {
            Ok(p) => p,
            Err(err) => {
                sync_error.set(Some(err.to_string()));
                return;
            }
        };
        busy.set(true);
        let api = ApiClient::default();
        let store = state.store.read().clone();
        spawn_forever(async move {
            let (Ok(device_id), Ok(device_token)) =
                (generate_random_hex(16), generate_random_hex(32))
            else {
                busy.set(false);
                sync_error.set(Some("Random generator failed.".to_string()));
                return;
            };
            if let Err(err) = api
                .sync_pair_complete(
                    &payload.sync_id,
                    &payload.grant_id,
                    &payload.bootstrap_token,
                    &device_id,
                    &device_token,
                )
                .await
            {
                busy.set(false);
                sync_error.set(Some(err.user_message()));
                return;
            }

            let creds = SyncCredentials {
                sync_id: payload.sync_id,
                group_root_secret_b64: payload.group_root_secret_b64,
                device_id,
                device_token,
                device_label: "Paired device".to_string(),
            };
            save_sync_credentials(&creds);
            creds_sig.set(Some(creds.clone()));
            let mut st_sync = SyncState::default();
            match run_sync_cycle(&store, &api, &creds, &mut st_sync).await {
                Ok(res) => {
                    let remaining = st_sync.outbox.len();
                    sync_state_sig.set(st_sync);
                    state.record_manual_sync_result(Ok(remaining));
                    state.reload_from_store().await;
                    refresh_missing_titles(state).await;
                    join_uri_input.set(String::new());
                    notice.set(Some(format!(
                        "Device paired and synced ({} remote records merged).",
                        res.pulled
                    )));
                    if let Ok(list) = api.sync_list_devices(&bearer_for_creds(&creds)).await {
                        devices_sig.set(list);
                    }
                }
                Err(err) => {
                    state.record_manual_sync_result(Err(err.clone()));
                    sync_error.set(Some(err));
                }
            }
            busy.set(false);
        });
    };

    let on_join_with_code = move |_| {
        let locator = join_locator_input.peek().trim().to_string();
        let code = join_code_input.peek().trim().to_string();
        if locator.is_empty() || code.is_empty() {
            sync_error.set(Some(
                "Enter both the pairing locator ID and the 8-character code.".to_string(),
            ));
            return;
        }
        sync_error.set(None);
        notice.set(None);
        busy.set(true);
        let api = ApiClient::default();
        let store = state.store.read().clone();
        spawn_forever(async move {
            let wrapped = match api.sync_pair_fetch(&locator, false).await {
                Ok(w) => w,
                Err(err) => {
                    busy.set(false);
                    sync_error.set(Some(err.user_message()));
                    return;
                }
            };
            let payload = match unwrap_pairing_payload(&code, &wrapped) {
                Ok(p) => p,
                Err(_) => {
                    let _ = api.sync_pair_fetch(&locator, true).await;
                    busy.set(false);
                    sync_error.set(Some(
                        "Pairing code did not match (counts toward 3-attempt limit).".to_string(),
                    ));
                    return;
                }
            };
            let (Ok(device_id), Ok(device_token)) =
                (generate_random_hex(16), generate_random_hex(32))
            else {
                busy.set(false);
                sync_error.set(Some("Random generator failed.".to_string()));
                return;
            };
            if let Err(err) = api
                .sync_pair_complete(
                    &payload.sync_id,
                    &payload.grant_id,
                    &payload.bootstrap_token,
                    &device_id,
                    &device_token,
                )
                .await
            {
                busy.set(false);
                sync_error.set(Some(err.user_message()));
                return;
            }
            let creds = SyncCredentials {
                sync_id: payload.sync_id,
                group_root_secret_b64: payload.group_root_secret_b64,
                device_id,
                device_token,
                device_label: "Paired device".to_string(),
            };
            save_sync_credentials(&creds);
            creds_sig.set(Some(creds.clone()));
            let mut st_sync = SyncState::default();
            match run_sync_cycle(&store, &api, &creds, &mut st_sync).await {
                Ok(res) => {
                    let remaining = st_sync.outbox.len();
                    sync_state_sig.set(st_sync);
                    state.record_manual_sync_result(Ok(remaining));
                    state.reload_from_store().await;
                    refresh_missing_titles(state).await;
                    join_locator_input.set(String::new());
                    join_code_input.set(String::new());
                    notice.set(Some(format!(
                        "Paired via code! Synced {} records.",
                        res.pulled
                    )));
                    if let Ok(list) = api.sync_list_devices(&bearer_for_creds(&creds)).await {
                        devices_sig.set(list);
                    }
                }
                Err(err) => {
                    state.record_manual_sync_result(Err(err.clone()));
                    sync_error.set(Some(err));
                }
            }
            busy.set(false);
        });
    };

    let current_creds = creds_sig.read().clone();
    let current_sync_state = sync_state_sig.read().clone();
    let devices = devices_sig.read().clone();
    let is_busy = *busy.read();
    let status_label = state.sync_status.read().format_status_badge(
        crate::clock::now_utc().timestamp_millis(),
        *state.is_offline.read(),
        false,
    );

    rsx! {
        div { class: "cue-app-frame",
            header { class: "cue-top-bar",
                div {
                    h1 { class: "cue-page-title", "Encrypted sync" }
                    p { class: "cue-page-sub", "End-to-end encrypted cross-device sync with no accounts." }
                }
                Link { to: Route::You {}, class: "cue-text-link", "Back to You" }
            }

            OfflineBanner {}

            if let Some(err) = global_error {
                ErrorBanner {
                    message: err,
                    on_dismiss: move |_| state.clear_error(),
                }
            }

            if let Some(err) = sync_error.read().clone() {
                ErrorBanner {
                    message: err,
                    on_dismiss: move |_| sync_error.set(None),
                }
            }

            if let Some(msg) = notice.read().clone() {
                div { class: "cue-notice", role: "status", "{msg}" }
            }

            if let Some(creds) = current_creds {
                section { class: "cue-card-box", style: "margin-bottom: 18px;",
                    h2 { class: "cue-section-heading", "This device" }
                    p { class: "cue-page-sub cue-num", style: "margin-bottom: 10px;",
                        {format!(
                            "Group {} · Device {} · Sequence #{} · {} queued changes",
                            short_id(&creds.sync_id),
                            short_id(&creds.device_id),
                            current_sync_state.last_seq,
                            current_sync_state.outbox.len()
                        )}
                    }
                    if let Some(badge) = status_label.clone() {
                        p { class: "cue-page-sub", style: "margin-bottom: 10px;", role: "status",
                            "Auto-sync: {badge}"
                        }
                    }
                    div { style: "display: flex; gap: 8px; flex-wrap: wrap;",
                        button {
                            r#type: "button",
                            class: "cue-btn cue-btn-accent",
                            disabled: is_busy,
                            onclick: on_sync_now,
                            if is_busy { "Syncing…" } else { "Sync now" }
                        }
                        button {
                            r#type: "button",
                            class: "cue-btn",
                            disabled: is_busy,
                            onclick: on_generate_pair,
                            "Pair another device"
                        }
                        button {
                            r#type: "button",
                            class: "cue-btn cue-btn-ghost",
                            onclick: move |_| {
                                clear_sync_credentials();
                                clear_sync_state();
                                state.refresh_sync_enabled_status();
                                creds_sig.set(None);
                                devices_sig.set(Vec::new());
                                pairing_bundle.set(None);
                                notice.set(Some("Sync disconnected on this device. Your local library was kept.".to_string()));
                            },
                            "Turn off on this device"
                        }
                    }
                }

                if let Some(bundle) = pairing_bundle.read().clone() {
                    section { class: "cue-card-box", style: "margin-bottom: 18px;",
                        h2 { class: "cue-section-heading", "Pair a second device (valid 5 minutes)" }
                        p { class: "cue-page-sub", style: "margin-bottom: 12px;",
                            "Option A: Scan or copy the private pairing link. Option B: Enter the Locator ID + Code on the second device."
                        }
                        div { style: "display: flex; gap: 18px; flex-wrap: wrap; align-items: flex-start;",
                            if let Some(svg) = bundle.qr_svg {
                                div {
                                    style: "background: #fff; padding: 8px; border-radius: 8px; line-height: 0;",
                                    aria_label: "Pairing QR code",
                                    dangerous_inner_html: "{svg}"
                                }
                            }
                            div { style: "flex: 1; min-width: 220px; display: flex; flex-direction: column; gap: 8px;",
                                div {
                                    span { class: "cue-page-sub", "Locator ID: " }
                                    code { class: "cue-num", "{bundle.rendezvous_id}" }
                                }
                                div {
                                    span { class: "cue-page-sub", "Short code: " }
                                    strong { class: "cue-num", style: "font-size: var(--fs-20); color: var(--accent);", "{bundle.pairing_code}" }
                                }
                                div {
                                    label { class: "cue-page-sub", "Or copy pairing link:" }
                                    input {
                                        r#type: "text",
                                        readonly: true,
                                        class: "cue-input",
                                        value: "{bundle.pair_uri}",
                                    }
                                }
                            }
                        }
                    }
                }

                section { class: "cue-card-box", style: "margin-bottom: 18px;",
                    div { class: "cue-notice-row", style: "margin-bottom: 10px;",
                        h2 { class: "cue-section-heading", "Paired devices ({devices.len()})" }
                        button {
                            r#type: "button",
                            class: "cue-btn cue-btn-sm",
                            disabled: is_busy,
                            onclick: {
                                let c = creds.clone();
                                move |_| {
                                    let api = ApiClient::default();
                                    let bearer = bearer_for_creds(&c);
                                    spawn_forever(async move {
                                        match api.sync_list_devices(&bearer).await {
                                            Ok(list) => devices_sig.set(list),
                                            Err(err) => sync_error.set(Some(err.user_message())),
                                        }
                                    });
                                }
                            },
                            "Refresh list"
                        }
                    }

                    if devices.is_empty() {
                        p { class: "cue-page-sub", "No remote device list fetched yet." }
                    } else {
                        div { style: "display: flex; flex-direction: column; gap: 8px;",
                            for dev in devices {
                                {
                                    let did = dev.device_id.clone();
                                    let short_did = short_id(&did);
                                    let is_revoked = dev.revoked_at_ms.is_some();
                                    let c = creds.clone();
                                    rsx! {
                                        div { key: "{did}", class: "cue-notice-row", style: "border-top: 1px solid var(--hairline); padding-top: 8px;",
                                            div {
                                                strong { class: "cue-num", "{short_did}" }
                                                if dev.is_current {
                                                    span { class: "cue-release-pill", style: "margin-left: 8px;", "This device" }
                                                }
                                                if is_revoked {
                                                    span { class: "cue-page-sub", style: "margin-left: 8px; color: var(--danger);", "Revoked" }
                                                }
                                            }
                                            if !is_revoked {
                                                button {
                                                    r#type: "button",
                                                    class: "cue-btn cue-btn-danger cue-btn-sm",
                                                    disabled: is_busy,
                                                    onclick: move |_| {
                                                        let api = ApiClient::default();
                                                        let bearer = bearer_for_creds(&c);
                                                        let target = did.clone();
                                                        spawn_forever(async move {
                                                            match api.sync_revoke_device(&bearer, &target).await {
                                                                Ok(()) => {
                                                                    notice.set(Some("Device access revoked on server. If stolen, create a fresh group for remaining devices.".to_string()));
                                                                    if let Ok(list) = api.sync_list_devices(&bearer).await {
                                                                        devices_sig.set(list);
                                                                    }
                                                                }
                                                                Err(err) => sync_error.set(Some(err.user_message())),
                                                            }
                                                        });
                                                    },
                                                    "Revoke"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                section { class: "cue-card-box",
                    h2 { class: "cue-section-heading", "Delete remote sync data" }
                    p { class: "cue-page-sub", style: "margin-bottom: 10px;",
                        "Permanently wipes all encrypted sync blobs and paired device tokens from Cloudflare D1. Your local device data stays intact."
                    }
                    if !*confirm_remote_wipe.read() {
                        button {
                            r#type: "button",
                            class: "cue-btn cue-btn-danger",
                            onclick: move |_| confirm_remote_wipe.set(true),
                            "Delete remote sync group"
                        }
                    } else {
                        div { class: "cue-danger-box", role: "alertdialog",
                            p { class: "cue-page-sub", style: "margin-bottom: 10px;",
                                "Delete encrypted sync group on the server?"
                            }
                            div { style: "display: flex; gap: 8px; flex-wrap: wrap;",
                                button {
                                    r#type: "button",
                                    class: "cue-btn cue-btn-danger",
                                    disabled: is_busy,
                                    onclick: {
                                        let c = creds.clone();
                                        move |_| {
                                            busy.set(true);
                                            let api = ApiClient::default();
                                            let bearer = bearer_for_creds(&c);
                                            spawn_forever(async move {
                                                match api.sync_delete_group(&bearer).await {
                                                    Ok(()) => {
                                                        clear_sync_credentials();
                                                        clear_sync_state();
                                                        state.refresh_sync_enabled_status();
                                                        creds_sig.set(None);
                                                        devices_sig.set(Vec::new());
                                                        pairing_bundle.set(None);
                                                        confirm_remote_wipe.set(false);
                                                        notice.set(Some("All remote encrypted sync data deleted.".to_string()));
                                                    }
                                                    Err(err) => sync_error.set(Some(err.user_message())),
                                                }
                                                busy.set(false);
                                            });
                                        }
                                    },
                                    "Yes, wipe server sync data"
                                }
                                button {
                                    r#type: "button",
                                    class: "cue-btn",
                                    onclick: move |_| confirm_remote_wipe.set(false),
                                    "Cancel"
                                }
                            }
                        }
                    }
                }
            } else {
                section { class: "cue-card-box", style: "margin-bottom: 18px;",
                    h2 { class: "cue-section-heading", "Start a new encrypted sync group" }
                    p { class: "cue-page-sub", style: "margin-bottom: 12px;",
                        "Keys stay on your devices. Cloudflare D1 stores only encrypted blobs — no email or password."
                    }
                    button {
                        r#type: "button",
                        class: "cue-btn cue-btn-accent",
                        disabled: is_busy,
                        onclick: on_enable_sync,
                        if is_busy { "Setting up…" } else { "Enable encrypted sync" }
                    }
                }

                section { class: "cue-card-box", style: "margin-bottom: 18px;",
                    h2 { class: "cue-section-heading", "Join with QR link" }
                    p { class: "cue-page-sub", style: "margin-bottom: 10px;",
                        "Paste the cue-pair://v1?... link scanned or copied from your existing device."
                    }
                    div { class: "cue-library-tools",
                        input {
                            r#type: "text",
                            class: "cue-input",
                            aria_label: "Pairing link",
                            placeholder: "cue-pair://v1?g=...",
                            value: "{join_uri_input}",
                            oninput: move |evt| join_uri_input.set(evt.value()),
                        }
                        button {
                            r#type: "button",
                            class: "cue-btn cue-btn-accent",
                            disabled: is_busy || join_uri_input.read().trim().is_empty(),
                            onclick: on_join_with_link,
                            "Pair this device"
                        }
                    }
                }

                section { class: "cue-card-box",
                    h2 { class: "cue-section-heading", "Join with short code" }
                    p { class: "cue-page-sub", style: "margin-bottom: 10px;",
                        "Enter the Locator ID and 8-character pairing code shown on your other device."
                    }
                    div { style: "display: flex; flex-direction: column; gap: 8px; max-width: 420px;",
                        input {
                            r#type: "text",
                            class: "cue-input",
                            aria_label: "Locator ID",
                            placeholder: "Locator ID",
                            value: "{join_locator_input}",
                            oninput: move |evt| join_locator_input.set(evt.value()),
                        }
                        input {
                            r#type: "text",
                            class: "cue-input",
                            aria_label: "Short pairing code",
                            placeholder: "XXXX-XXXX",
                            value: "{join_code_input}",
                            oninput: move |evt| join_code_input.set(evt.value()),
                        }
                        button {
                            r#type: "button",
                            class: "cue-btn",
                            disabled: is_busy,
                            onclick: on_join_with_code,
                            "Connect with code"
                        }
                    }
                }
            }
        }
    }
}
