//! Client-side encrypted sync storage (`localStorage`), QR code SVG rendering,
//! and outbox push / pull / decrypt / LWW merge loop.

use qrcode::QrCode;
use qrcode::render::svg;

use cue_core::{
    EncryptedSyncRecord, MAX_PULL_LIMIT, MAX_PUSH_BATCH, MergeSummary, Store, SyncCredentials,
    SyncRecordEnvelope, SyncState, decrypt_record, derive_record_key, diff_store_into_outbox,
    encrypt_record, merge_envelopes_into_store,
};

use crate::api::ApiClient;
use crate::clock::now_utc;

const KEY_SYNC_CREDS: &str = "cue_sync_credentials_v1";
const KEY_SYNC_STATE: &str = "cue_sync_state_v1";

#[cfg(target_arch = "wasm32")]
fn sync_ls_get(key: &str) -> Option<String> {
    web_sys::window()?
        .local_storage()
        .ok()??
        .get_item(key)
        .ok()?
}

#[cfg(not(target_arch = "wasm32"))]
fn sync_ls_get(_key: &str) -> Option<String> {
    None
}

#[cfg(target_arch = "wasm32")]
fn sync_ls_set(key: &str, val: &str) {
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.set_item(key, val);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn sync_ls_set(_key: &str, _val: &str) {}

#[cfg(target_arch = "wasm32")]
fn sync_ls_remove(key: &str) {
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.remove_item(key);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn sync_ls_remove(_key: &str) {}

pub fn bearer_for_creds(creds: &SyncCredentials) -> String {
    format!("{}.{}", creds.device_id, creds.device_token)
}

pub fn load_sync_credentials() -> Option<SyncCredentials> {
    sync_ls_get(KEY_SYNC_CREDS).and_then(|raw| serde_json::from_str(&raw).ok())
}

pub fn save_sync_credentials(creds: &SyncCredentials) {
    if let Ok(json) = serde_json::to_string(creds) {
        sync_ls_set(KEY_SYNC_CREDS, &json);
    }
}

pub fn clear_sync_credentials() {
    sync_ls_remove(KEY_SYNC_CREDS);
}

pub fn load_sync_state() -> SyncState {
    sync_ls_get(KEY_SYNC_STATE)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_sync_state(state: &SyncState) {
    if let Ok(json) = serde_json::to_string(state) {
        sync_ls_set(KEY_SYNC_STATE, &json);
    }
}

pub fn clear_sync_state() {
    sync_ls_remove(KEY_SYNC_STATE);
}

/// Renders a scannable high-contrast SVG QR code for a `cue-pair://v1?...` payload.
pub fn render_qr_svg(data: &str) -> Option<String> {
    let code = QrCode::new(data.as_bytes()).ok()?;
    Some(
        code.render::<svg::Color>()
            .min_dimensions(180, 180)
            .dark_color(svg::Color("#0E1A26"))
            .light_color(svg::Color("#FFFFFF"))
            .build(),
    )
}

/// Summary returned after one complete encrypted push + pull/merge cycle.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncCycleResult {
    pub pushed: usize,
    pub pulled: usize,
    pub merge: MergeSummary,
    pub skipped_decrypt: usize,
}

/// Diffs local store changes into outbox, encrypts & pushes pending blobs, then pulls, decrypts,
/// and LWW-merges any remote blobs since `sync_state.last_seq`.
pub async fn run_sync_cycle<S: Store>(
    store: &S,
    api: &ApiClient,
    creds: &SyncCredentials,
    sync_state: &mut SyncState,
) -> Result<SyncCycleResult, String> {
    let key = derive_record_key(&creds.group_root_secret_b64, &creds.sync_id)
        .map_err(|e| e.to_string())?;
    let wall_now_ms = now_utc().timestamp_millis();
    diff_store_into_outbox(store, sync_state, &creds.device_id, wall_now_ms)
        .await
        .map_err(|e| e.to_string())?;
    save_sync_state(sync_state);

    let bearer = bearer_for_creds(creds);
    let mut total_pushed = 0usize;

    loop {
        let batch = sync_state.outbox.take_batch(MAX_PUSH_BATCH);
        if batch.is_empty() {
            break;
        }
        let encrypted: Vec<EncryptedSyncRecord> = batch
            .iter()
            .map(|env| encrypt_record(&creds.sync_id, &key, env))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        api.sync_push(&bearer, &encrypted)
            .await
            .map_err(|e| e.user_message())?;
        total_pushed += batch.len();
        sync_state.outbox.acknowledge(&batch);
        save_sync_state(sync_state);
    }

    let mut total_pulled = 0usize;
    let mut skipped_decrypt = 0usize;
    let mut all_incoming: Vec<SyncRecordEnvelope> = Vec::new();

    loop {
        let pulled = api
            .sync_pull(&bearer, sync_state.last_seq, MAX_PULL_LIMIT)
            .await
            .map_err(|e| e.user_message())?;
        if pulled.records.is_empty() {
            sync_state.last_seq = sync_state.last_seq.max(pulled.next_seq.max(0) as u64);
            break;
        }
        let count = pulled.records.len();
        total_pulled += count;
        let max_batch_seq = pulled
            .records
            .iter()
            .map(|r| r.seq)
            .max()
            .unwrap_or(sync_state.last_seq);
        sync_state.last_seq = sync_state.last_seq.max(max_batch_seq);

        for enc in pulled.records {
            match decrypt_record(&creds.sync_id, &key, &enc) {
                Ok(env) => all_incoming.push(env),
                Err(_) => skipped_decrypt += 1,
            }
        }
        if (count as u32) < MAX_PULL_LIMIT {
            break;
        }
    }

    let merge = merge_envelopes_into_store(store, sync_state, &all_incoming)
        .await
        .map_err(|e| e.to_string())?;
    save_sync_state(sync_state);

    Ok(SyncCycleResult {
        pushed: total_pushed,
        pulled: total_pulled,
        merge,
        skipped_decrypt,
    })
}

#[cfg(test)]
mod tests {
    use cue_core::{PairingPayload, create_sync_credentials, generate_random_hex};

    use super::*;

    #[test]
    fn renders_valid_svg_qr_for_pair_uri() {
        let creds = create_sync_credentials("Test").unwrap();
        let payload = PairingPayload {
            sync_id: creds.sync_id,
            group_root_secret_b64: creds.group_root_secret_b64,
            bootstrap_token: generate_random_hex(16).unwrap(),
            grant_id: generate_random_hex(8).unwrap(),
        };
        let svg = render_qr_svg(&payload.to_pair_uri()).expect("svg qr");
        assert!(svg.contains("<svg"));
        assert!(svg.contains("</svg>"));
    }
}
