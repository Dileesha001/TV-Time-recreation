//! Account-free end-to-end encrypted sync client (`XChaCha20-Poly1305`, `HKDF-SHA256`, `Argon2id`)
//! with deterministic per-record Last-Write-Wins merge, delete tombstones, and outbox tracking.
//!
//! Designed per `docs/decisions/0004-sync.md`. All cryptographic operations happen client-side.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD as B64_STD, URL_SAFE_NO_PAD as B64_URL};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use chrono::{DateTime, Utc};
use hkdf::Hkdf;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::model::{
    CustomList, EpisodeFeedback, EpisodeKey, SeasonFeedback, SeasonKey, Settings, TitleId,
    TitleKind, TrackedTitle, WatchedEpisode,
};
use crate::store::{Store, StoreError, StoreResult};

pub const SYNC_PROTOCOL_VERSION: u32 = 1;
pub const MAX_SYNC_RECORD_BYTES: usize = 16 * 1024;
pub const MAX_SYNC_GROUP_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_SYNC_DEVICES: usize = 16;
pub const MAX_PUSH_BATCH: usize = 100;
pub const MAX_PULL_LIMIT: u32 = 200;
pub const TOMBSTONE_RETENTION_MS: i64 = 90 * 86_400_000;

pub const DEFAULT_SYNC_DEBOUNCE_MS: i64 = 15_000;
pub const DEFAULT_SYNC_MIN_FOCUS_INTERVAL_MS: i64 = 30_000;
pub const DEFAULT_SYNC_RETRY_BASE_MS: i64 = 15_000;
pub const DEFAULT_SYNC_RETRY_MAX_MS: i64 = 300_000;

/// Timing configuration for automatic debounced background E2EE sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncScheduleConfig {
    pub debounce_ms: i64,
    pub min_focus_interval_ms: i64,
    pub retry_base_ms: i64,
    pub retry_max_ms: i64,
}

impl Default for SyncScheduleConfig {
    fn default() -> Self {
        Self {
            debounce_ms: DEFAULT_SYNC_DEBOUNCE_MS,
            min_focus_interval_ms: DEFAULT_SYNC_MIN_FOCUS_INTERVAL_MS,
            retry_base_ms: DEFAULT_SYNC_RETRY_BASE_MS,
            retry_max_ms: DEFAULT_SYNC_RETRY_MAX_MS,
        }
    }
}

/// Pure state machine tracking automatic background E2EE sync scheduling, backoff, and UI status.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncSchedulerState {
    pub enabled: bool,
    pub in_flight: bool,
    pub dirty: bool,
    pub pending_count: usize,
    pub consecutive_failures: u32,
    pub next_allowed_at_ms: Option<i64>,
    pub last_synced_at_ms: Option<i64>,
    pub last_error: Option<String>,
}

impl SyncSchedulerState {
    pub fn new(enabled: bool, pending_count: usize) -> Self {
        Self {
            enabled,
            dirty: pending_count > 0,
            pending_count,
            ..Self::default()
        }
    }

    pub fn set_enabled(&mut self, enabled: bool, pending_count: usize) {
        self.enabled = enabled;
        self.pending_count = pending_count;
        self.dirty = enabled && (self.dirty || pending_count > 0);
        if !enabled {
            self.in_flight = false;
            self.dirty = false;
            self.consecutive_failures = 0;
            self.next_allowed_at_ms = None;
            self.last_error = None;
        }
    }

    /// Marks local state dirty and returns the debounce delay in milliseconds if sync is enabled.
    pub fn mark_local_change(&mut self, now_ms: i64, cfg: SyncScheduleConfig) -> Option<i64> {
        if !self.enabled {
            return None;
        }
        self.dirty = true;
        let delay = cfg.debounce_ms.max(0);
        self.next_allowed_at_ms = Some(now_ms.saturating_add(delay));
        Some(delay)
    }

    /// Returns `true` when a sync cycle may start right now.
    pub fn should_sync_on_trigger(
        &self,
        now_ms: i64,
        is_offline: bool,
        force: bool,
        cfg: SyncScheduleConfig,
    ) -> bool {
        if !self.enabled || self.in_flight || is_offline {
            return false;
        }
        if force {
            return true;
        }
        if let Some(next_allowed) = self.next_allowed_at_ms
            && now_ms < next_allowed
        {
            return false;
        }
        if !self.dirty
            && let Some(last_synced) = self.last_synced_at_ms
            && now_ms.saturating_sub(last_synced) < cfg.min_focus_interval_ms.max(0)
        {
            return false;
        }
        true
    }

    pub fn begin_sync(&mut self) {
        self.in_flight = true;
        self.last_error = None;
    }

    pub fn record_success(&mut self, now_ms: i64, remaining_queued: usize) {
        self.in_flight = false;
        self.pending_count = remaining_queued;
        self.dirty = remaining_queued > 0;
        self.consecutive_failures = 0;
        self.next_allowed_at_ms = None;
        self.last_synced_at_ms = Some(now_ms);
        self.last_error = None;
    }

    /// Records a failed sync cycle and returns the exponential backoff delay in milliseconds.
    pub fn record_failure(
        &mut self,
        now_ms: i64,
        error: String,
        remaining_queued: usize,
        cfg: SyncScheduleConfig,
    ) -> i64 {
        self.in_flight = false;
        self.dirty = true;
        self.pending_count = remaining_queued;
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        let shift = self.consecutive_failures.saturating_sub(1).min(5);
        let multiplier = 1_i64 << shift;
        let base = cfg.retry_base_ms.max(0);
        let cap = cfg.retry_max_ms.max(base);
        let backoff = base.saturating_mul(multiplier).min(cap);
        self.next_allowed_at_ms = Some(now_ms.saturating_add(backoff));
        self.last_error = Some(error);
        backoff
    }

    /// Formats a quiet, concise sync status label (hidden in `quiet_mode` when idle).
    pub fn format_status_badge(
        &self,
        now_ms: i64,
        is_offline: bool,
        quiet_mode: bool,
    ) -> Option<String> {
        if !self.enabled {
            return None;
        }
        let is_idle = !self.in_flight
            && !self.dirty
            && self.pending_count == 0
            && self.last_error.is_none()
            && !is_offline;
        if quiet_mode && is_idle {
            return None;
        }
        if self.in_flight {
            return Some("Syncing…".to_string());
        }
        if is_offline {
            return if self.pending_count > 0 {
                Some(format!("Offline · {} queued", self.pending_count))
            } else {
                Some("Sync paused · Offline".to_string())
            };
        }
        if self.last_error.is_some() {
            return Some("Sync retry pending".to_string());
        }
        if self.dirty {
            return if self.pending_count > 0 {
                Some(format!("{} queued", self.pending_count))
            } else {
                Some("Changes queued".to_string())
            };
        }
        let Some(last_ms) = self.last_synced_at_ms else {
            return Some("Sync ready".to_string());
        };
        let age_secs = now_ms.saturating_sub(last_ms).max(0) / 1_000;
        let label = if age_secs < 60 {
            "Synced just now".to_string()
        } else if age_secs < 3_600 {
            format!("Synced {}m ago", age_secs / 60)
        } else if age_secs < 86_400 {
            format!("Synced {}h ago", age_secs / 3_600)
        } else {
            format!("Synced {}d ago", age_secs / 86_400)
        };
        Some(label)
    }
}

const HKDF_AEAD_INFO: &[u8] = b"cue-sync-aead-v1";
const NONCE_LEN: usize = 24;
const CROCKFORD_B32: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Errors produced during local encryption, key derivation, pairing, or sync merging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncError {
    Crypto(String),
    InvalidFormat(String),
    InvalidKey(String),
    RandomFailed,
    Store(StoreError),
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Crypto(msg) => write!(f, "sync crypto error: {msg}"),
            Self::InvalidFormat(msg) => write!(f, "invalid sync payload: {msg}"),
            Self::InvalidKey(msg) => write!(f, "invalid sync key: {msg}"),
            Self::RandomFailed => write!(f, "system random generator failed"),
            Self::Store(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for SyncError {}

impl From<StoreError> for SyncError {
    fn from(err: StoreError) -> Self {
        Self::Store(err)
    }
}

/// Local device sync identity and shared group secret stored only on this device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncCredentials {
    pub sync_id: String,
    pub group_root_secret_b64: String,
    pub device_id: String,
    pub device_token: String,
    #[serde(default)]
    pub device_label: String,
}

/// Strict total ordering key for LWW per-record conflict resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordVersion {
    pub updated_at_ms: i64,
    pub device_id: String,
    pub deleted: bool,
}

impl RecordVersion {
    /// Returns `true` when `self` deterministically supersedes `other`.
    pub fn is_strictly_newer_than(&self, other: &Self) -> bool {
        (self.updated_at_ms, &self.device_id, self.deleted)
            > (other.updated_at_ms, &other.device_id, other.deleted)
    }
}

/// User-owned entity serialized inside an encrypted sync blob.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum SyncPayload {
    Tracked(TrackedTitle),
    Watched(WatchedEpisode),
    EpisodeFeedback(EpisodeFeedback),
    SeasonFeedback(SeasonFeedback),
    CustomList(CustomList),
    Settings(Settings),
    Tombstone,
}

/// Unencrypted per-record sync envelope exchanged after local AEAD verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncRecordEnvelope {
    pub record_id: String,
    pub updated_at_ms: i64,
    pub device_id: String,
    pub deleted: bool,
    pub payload: SyncPayload,
}

impl SyncRecordEnvelope {
    /// Extracts the deterministic LWW [`RecordVersion`] for this envelope.
    pub fn version(&self) -> RecordVersion {
        RecordVersion {
            updated_at_ms: self.updated_at_ms,
            device_id: self.device_id.clone(),
            deleted: self.deleted,
        }
    }
}

/// Wire format stored verbatim in Cloudflare D1 (`cue-api` sees only ciphertext blobs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedSyncRecord {
    pub record_id: String,
    #[serde(default)]
    pub seq: u64,
    pub updated_at_ms: i64,
    pub device_id: String,
    pub deleted: bool,
    pub nonce_blob_b64: String,
}

/// Direct QR pairing payload encoded in `cue-pair://v1?...`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingPayload {
    pub sync_id: String,
    pub group_root_secret_b64: String,
    pub bootstrap_token: String,
    pub grant_id: String,
}

impl PairingPayload {
    /// Encodes this pairing payload into a scannable `cue-pair://v1?...` URI.
    pub fn to_pair_uri(&self) -> String {
        format!(
            "cue-pair://v1?g={}&k={}&t={}&p={}",
            self.sync_id, self.group_root_secret_b64, self.bootstrap_token, self.grant_id
        )
    }

    /// Parses a `cue-pair://v1?...` URI (or raw JSON payload).
    pub fn from_pair_input(raw: &str) -> Result<Self, SyncError> {
        let trimmed = raw.trim();
        if trimmed.starts_with('{') {
            return serde_json::from_str(trimmed)
                .map_err(|err| SyncError::InvalidFormat(format!("invalid pairing JSON: {err}")));
        }
        let query = trimmed
            .strip_prefix("cue-pair://v1?")
            .ok_or_else(|| SyncError::InvalidFormat("expected cue-pair://v1?... link".into()))?;
        let mut g = None;
        let mut k = None;
        let mut t = None;
        let mut p = None;
        for pair in query.split('&') {
            let Some((key, val)) = pair.split_once('=') else {
                continue;
            };
            match key {
                "g" => g = Some(val.to_string()),
                "k" => k = Some(val.to_string()),
                "t" => t = Some(val.to_string()),
                "p" => p = Some(val.to_string()),
                _ => {}
            }
        }
        let (Some(sync_id), Some(group_root_secret_b64), Some(bootstrap_token), Some(grant_id)) =
            (g, k, t, p)
        else {
            return Err(SyncError::InvalidFormat(
                "missing pairing parameters in link".into(),
            ));
        };
        if sync_id.is_empty() || group_root_secret_b64.is_empty() || grant_id.is_empty() {
            return Err(SyncError::InvalidFormat("empty pairing parameters".into()));
        }
        Ok(Self {
            sync_id,
            group_root_secret_b64,
            bootstrap_token,
            grant_id,
        })
    }
}

/// Password-wrapped pairing rendezvous uploaded to D1 for manual short-code entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrappedPairingRendezvous {
    pub rendezvous_id: String,
    pub salt_b64: String,
    pub nonce_b64: String,
    pub wrapped_blob_b64: String,
}

/// Device metadata returned by `GET /api/sync/devices`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncDeviceInfo {
    pub device_id: String,
    pub last_seen_ms: i64,
    #[serde(default)]
    pub revoked_at_ms: Option<i64>,
    #[serde(default)]
    pub is_current: bool,
}

/// Pending local mutations queued for upload without blocking user interactions.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SyncOutbox {
    #[serde(default)]
    pub pending: BTreeMap<String, SyncRecordEnvelope>,
}

impl SyncOutbox {
    /// Queues or replaces a pending mutation for `env.record_id` if newer than any queued version.
    pub fn enqueue(&mut self, env: SyncRecordEnvelope) {
        if let Some(existing) = self.pending.get(&env.record_id)
            && existing.version().is_strictly_newer_than(&env.version())
        {
            return;
        }
        self.pending.insert(env.record_id.clone(), env);
    }

    /// Returns up to `max_count` envelopes in deterministic order for pushing.
    pub fn take_batch(&self, max_count: usize) -> Vec<SyncRecordEnvelope> {
        self.pending
            .values()
            .take(max_count.max(1))
            .cloned()
            .collect()
    }

    /// Clears acknowledged record IDs whose pushed version matches or is older than `pushed`.
    pub fn acknowledge(&mut self, pushed: &[SyncRecordEnvelope]) {
        for item in pushed {
            if let Some(curr) = self.pending.get(&item.record_id)
                && !curr.version().is_strictly_newer_than(&item.version())
            {
                self.pending.remove(&item.record_id);
            }
        }
    }

    pub fn len(&self) -> usize {
        self.pending.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

/// Persisted per-device sync progress and version watermark map.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SyncState {
    #[serde(default)]
    pub last_seq: u64,
    #[serde(default)]
    pub max_seen_ts_ms: i64,
    #[serde(default)]
    pub record_versions: BTreeMap<String, RecordVersion>,
    #[serde(default)]
    pub last_payload_hashes: BTreeMap<String, String>,
    #[serde(default)]
    pub outbox: SyncOutbox,
}

impl SyncState {
    /// Returns a strictly monotonic local write timestamp in milliseconds.
    pub fn next_timestamp(&mut self, wall_now_ms: i64) -> i64 {
        let next = wall_now_ms.max(self.max_seen_ts_ms.saturating_add(1));
        self.max_seen_ts_ms = next;
        next
    }
}

/// Counts returned after merging incoming remote envelopes into a local [`Store`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MergeSummary {
    pub applied: usize,
    pub tombstoned: usize,
    pub ignored_stale: usize,
}

fn fill_random(buf: &mut [u8]) -> Result<(), SyncError> {
    getrandom::getrandom(buf).map_err(|_| SyncError::RandomFailed)
}

/// Generates `byte_len` cryptographic random bytes encoded as lowercase hex.
pub fn generate_random_hex(byte_len: usize) -> Result<String, SyncError> {
    let mut bytes = vec![0u8; byte_len];
    fill_random(&mut bytes)?;
    let mut out = String::with_capacity(byte_len * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    Ok(out)
}

/// Generates an 8-character Crockford Base32 pairing code (`XXXX-XXXX`, 40 bits entropy).
pub fn generate_pairing_code() -> Result<String, SyncError> {
    let mut bytes = [0u8; 8];
    fill_random(&mut bytes)?;
    let mut out = String::with_capacity(9);
    for (idx, b) in bytes.iter().enumerate() {
        if idx == 4 {
            out.push('-');
        }
        out.push(CROCKFORD_B32[(b & 0x1F) as usize] as char);
    }
    Ok(out)
}

/// Computes lowercase hex SHA-256 of a bearer token or payload string.
pub fn hash_token_hex(raw: &str) -> String {
    let digest = Sha256::digest(raw.as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Creates fresh account-free sync credentials for the first device in a new group.
pub fn create_sync_credentials(device_label: &str) -> Result<SyncCredentials, SyncError> {
    let mut secret = [0u8; 32];
    fill_random(&mut secret)?;
    Ok(SyncCredentials {
        sync_id: generate_random_hex(16)?,
        group_root_secret_b64: B64_URL.encode(secret),
        device_id: generate_random_hex(16)?,
        device_token: generate_random_hex(32)?,
        device_label: device_label.trim().to_string(),
    })
}

/// Derives the 256-bit `XChaCha20-Poly1305` record key via `HKDF-SHA256`.
pub fn derive_record_key(
    group_root_secret_b64: &str,
    sync_id: &str,
) -> Result<[u8; 32], SyncError> {
    let secret = B64_URL
        .decode(group_root_secret_b64.trim())
        .map_err(|_| SyncError::InvalidKey("invalid base64 group secret".into()))?;
    if secret.len() != 32 {
        return Err(SyncError::InvalidKey(
            "group secret must be 32 bytes".into(),
        ));
    }
    let hk = Hkdf::<Sha256>::new(Some(sync_id.as_bytes()), &secret);
    let mut key = [0u8; 32];
    hk.expand(HKDF_AEAD_INFO, &mut key)
        .map_err(|_| SyncError::InvalidKey("HKDF expand failed".into()))?;
    Ok(key)
}

/// Builds canonical AEAD Associated Authenticated Data binding record metadata to ciphertext.
pub fn build_record_aad(
    sync_id: &str,
    record_id: &str,
    updated_at_ms: i64,
    device_id: &str,
    deleted: bool,
) -> Vec<u8> {
    format!(
        "cue-sync-v1|{}|{}|{}|{}|{}",
        sync_id,
        record_id,
        updated_at_ms,
        device_id,
        if deleted { 1 } else { 0 }
    )
    .into_bytes()
}

/// Encrypts a [`SyncRecordEnvelope`] locally using `XChaCha20-Poly1305` and random 192-bit nonce.
pub fn encrypt_record(
    sync_id: &str,
    key: &[u8; 32],
    env: &SyncRecordEnvelope,
) -> Result<EncryptedSyncRecord, SyncError> {
    let plaintext = serde_json::to_vec(&env.payload)
        .map_err(|err| SyncError::InvalidFormat(format!("serialize payload: {err}")))?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    fill_random(&mut nonce_bytes)?;
    let cipher = XChaCha20Poly1305::new(key.into());
    let aad = build_record_aad(
        sync_id,
        &env.record_id,
        env.updated_at_ms,
        &env.device_id,
        env.deleted,
    );
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce_bytes),
            Payload {
                msg: &plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| SyncError::Crypto("encryption failed".into()))?;

    let mut combined = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ciphertext);

    if combined.len() > MAX_SYNC_RECORD_BYTES {
        return Err(SyncError::InvalidFormat(format!(
            "record {} exceeds 16 KiB limit",
            env.record_id
        )));
    }

    Ok(EncryptedSyncRecord {
        record_id: env.record_id.clone(),
        seq: 0,
        updated_at_ms: env.updated_at_ms,
        device_id: env.device_id.clone(),
        deleted: env.deleted,
        nonce_blob_b64: B64_STD.encode(&combined),
    })
}

/// Decrypts and verifies AAD + authentication tag of an [`EncryptedSyncRecord`].
pub fn decrypt_record(
    sync_id: &str,
    key: &[u8; 32],
    enc: &EncryptedSyncRecord,
) -> Result<SyncRecordEnvelope, SyncError> {
    let combined = B64_STD
        .decode(enc.nonce_blob_b64.trim())
        .map_err(|_| SyncError::InvalidFormat("invalid ciphertext base64".into()))?;
    if combined.len() <= NONCE_LEN {
        return Err(SyncError::InvalidFormat("ciphertext too short".into()));
    }
    let (nonce_bytes, ciphertext) = combined.split_at(NONCE_LEN);
    let cipher = XChaCha20Poly1305::new(key.into());
    let aad = build_record_aad(
        sync_id,
        &enc.record_id,
        enc.updated_at_ms,
        &enc.device_id,
        enc.deleted,
    );
    let plaintext = cipher
        .decrypt(
            XNonce::from_slice(nonce_bytes),
            Payload {
                msg: ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| SyncError::Crypto("authentication failed".into()))?;

    let payload: SyncPayload = serde_json::from_slice(&plaintext)
        .map_err(|err| SyncError::InvalidFormat(format!("invalid decrypted payload: {err}")))?;

    Ok(SyncRecordEnvelope {
        record_id: enc.record_id.clone(),
        updated_at_ms: enc.updated_at_ms,
        device_id: enc.device_id.clone(),
        deleted: enc.deleted,
        payload,
    })
}

fn normalize_pairing_code(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn derive_pairing_wrap_key(pairing_code: &str, salt: &[u8]) -> Result<[u8; 32], SyncError> {
    let normalized = normalize_pairing_code(pairing_code);
    if normalized.is_empty() {
        return Err(SyncError::InvalidKey("pairing code cannot be empty".into()));
    }
    // 4 MiB, 2 iterations, 1 lane stays fast inside browser WASM while slowing brute-force.
    let params = Params::new(4096, 2, 1, Some(32))
        .map_err(|_| SyncError::Crypto("invalid Argon2 params".into()))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; 32];
    argon2
        .hash_password_into(normalized.as_bytes(), salt, &mut key)
        .map_err(|_| SyncError::Crypto("Argon2 key derivation failed".into()))?;
    Ok(key)
}

/// Encrypts a [`PairingPayload`] locally with `Argon2id` + `XChaCha20-Poly1305` for short-code transfer.
pub fn wrap_pairing_payload(
    pairing_code: &str,
    payload: &PairingPayload,
) -> Result<WrappedPairingRendezvous, SyncError> {
    let rendezvous_id = generate_random_hex(12)?;
    let mut salt = [0u8; 16];
    fill_random(&mut salt)?;
    let mut nonce = [0u8; NONCE_LEN];
    fill_random(&mut nonce)?;

    let key = derive_pairing_wrap_key(pairing_code, &salt)?;
    let plaintext = serde_json::to_vec(payload)
        .map_err(|err| SyncError::InvalidFormat(format!("serialize pairing payload: {err}")))?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &plaintext,
                aad: rendezvous_id.as_bytes(),
            },
        )
        .map_err(|_| SyncError::Crypto("pairing wrap failed".into()))?;

    Ok(WrappedPairingRendezvous {
        rendezvous_id,
        salt_b64: B64_STD.encode(salt),
        nonce_b64: B64_STD.encode(nonce),
        wrapped_blob_b64: B64_STD.encode(ciphertext),
    })
}

/// Decrypts a [`WrappedPairingRendezvous`] using the user-entered `pairing_code`.
pub fn unwrap_pairing_payload(
    pairing_code: &str,
    wrapped: &WrappedPairingRendezvous,
) -> Result<PairingPayload, SyncError> {
    let salt = B64_STD
        .decode(wrapped.salt_b64.trim())
        .map_err(|_| SyncError::InvalidFormat("invalid salt base64".into()))?;
    let nonce = B64_STD
        .decode(wrapped.nonce_b64.trim())
        .map_err(|_| SyncError::InvalidFormat("invalid nonce base64".into()))?;
    if nonce.len() != NONCE_LEN {
        return Err(SyncError::InvalidFormat("invalid nonce length".into()));
    }
    let ciphertext = B64_STD
        .decode(wrapped.wrapped_blob_b64.trim())
        .map_err(|_| SyncError::InvalidFormat("invalid wrapped payload".into()))?;

    let key = derive_pairing_wrap_key(pairing_code, &salt)?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    let plaintext = cipher
        .decrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &ciphertext,
                aad: wrapped.rendezvous_id.as_bytes(),
            },
        )
        .map_err(|_| SyncError::Crypto("wrong pairing code or tampered payload".into()))?;

    serde_json::from_slice(&plaintext)
        .map_err(|err| SyncError::InvalidFormat(format!("invalid pairing payload: {err}")))
}

fn kind_prefix(kind: TitleKind) -> &'static str {
    match kind {
        TitleKind::Tv => "tv",
        TitleKind::Movie => "movie",
    }
}

fn parse_kind_prefix(raw: &str) -> Option<TitleKind> {
    match raw {
        "tv" => Some(TitleKind::Tv),
        "movie" => Some(TitleKind::Movie),
        _ => None,
    }
}

pub fn tracked_record_id(id: TitleId) -> String {
    format!("tracked:{}:{}", kind_prefix(id.kind), id.tmdb_id)
}

pub fn watched_record_id(w: &WatchedEpisode) -> String {
    format!(
        "watched:{}:{}:s{}:e{}:{}",
        kind_prefix(w.title_id.kind),
        w.title_id.tmdb_id,
        w.season,
        w.number,
        w.watched_at.timestamp_millis()
    )
}

pub fn episode_feedback_record_id(key: EpisodeKey) -> String {
    format!(
        "ep_fb:{}:{}:s{}:e{}",
        kind_prefix(key.title_id.kind),
        key.title_id.tmdb_id,
        key.season,
        key.number
    )
}

pub fn season_feedback_record_id(key: SeasonKey) -> String {
    format!(
        "season_fb:{}:{}:s{}",
        kind_prefix(key.title_id.kind),
        key.title_id.tmdb_id,
        key.season
    )
}

pub fn custom_list_record_id(list_id: &str) -> String {
    format!("list:{list_id}")
}

pub fn settings_record_id() -> &'static str {
    "settings:global"
}

enum DeleteTarget {
    Tracked(TitleId),
    Watched(EpisodeKey, DateTime<Utc>),
    EpisodeFeedback(EpisodeKey),
    SeasonFeedback(SeasonKey),
    CustomList(String),
    None,
}

fn parse_record_id_target(record_id: &str) -> DeleteTarget {
    let parts: Vec<&str> = record_id.split(':').collect();
    match parts.as_slice() {
        ["tracked", kind, id_s] => {
            if let (Some(k), Ok(id)) = (parse_kind_prefix(kind), id_s.parse::<u64>()) {
                DeleteTarget::Tracked(TitleId::new(k, id))
            } else {
                DeleteTarget::None
            }
        }
        ["watched", kind, id_s, s_part, e_part, ts_ms_s] => {
            if let (Some(k), Ok(id), Some(s_s), Some(e_s), Ok(ts_ms)) = (
                parse_kind_prefix(kind),
                id_s.parse::<u64>(),
                s_part.strip_prefix('s'),
                e_part.strip_prefix('e'),
                ts_ms_s.parse::<i64>(),
            ) && let (Ok(season), Ok(number), Some(dt)) = (
                s_s.parse::<u32>(),
                e_s.parse::<u32>(),
                DateTime::from_timestamp_millis(ts_ms),
            ) {
                DeleteTarget::Watched(
                    EpisodeKey {
                        title_id: TitleId::new(k, id),
                        season,
                        number,
                    },
                    dt,
                )
            } else {
                DeleteTarget::None
            }
        }
        ["ep_fb", kind, id_s, s_part, e_part] => {
            if let (Some(k), Ok(id), Some(s_s), Some(e_s)) = (
                parse_kind_prefix(kind),
                id_s.parse::<u64>(),
                s_part.strip_prefix('s'),
                e_part.strip_prefix('e'),
            ) && let (Ok(season), Ok(number)) = (s_s.parse::<u32>(), e_s.parse::<u32>())
            {
                DeleteTarget::EpisodeFeedback(EpisodeKey {
                    title_id: TitleId::new(k, id),
                    season,
                    number,
                })
            } else {
                DeleteTarget::None
            }
        }
        ["season_fb", kind, id_s, s_part] => {
            if let (Some(k), Ok(id), Some(s_s)) = (
                parse_kind_prefix(kind),
                id_s.parse::<u64>(),
                s_part.strip_prefix('s'),
            ) && let Ok(season) = s_s.parse::<u32>()
            {
                DeleteTarget::SeasonFeedback(SeasonKey {
                    title_id: TitleId::new(k, id),
                    season,
                })
            } else {
                DeleteTarget::None
            }
        }
        ["list", ..] => record_id
            .strip_prefix("list:")
            .filter(|id| !id.is_empty())
            .map(|id| DeleteTarget::CustomList(id.to_string()))
            .unwrap_or(DeleteTarget::None),
        _ => DeleteTarget::None,
    }
}

fn payload_hash(payload: &SyncPayload) -> String {
    let bytes = serde_json::to_vec(payload).unwrap_or_default();
    let digest = Sha256::digest(&bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Collects all current user-owned records from `store` into deterministic `record_id -> SyncPayload`.
pub async fn collect_store_payloads<S: Store>(
    store: &S,
) -> StoreResult<BTreeMap<String, SyncPayload>> {
    let mut map = BTreeMap::new();
    for t in store.list_tracked_titles().await? {
        map.insert(tracked_record_id(t.title_id), SyncPayload::Tracked(t));
    }
    for w in store.list_watched_episodes(None).await? {
        map.insert(watched_record_id(&w), SyncPayload::Watched(w));
    }
    for fb in store.list_episode_feedback(None).await? {
        map.insert(
            episode_feedback_record_id(fb.episode_key()),
            SyncPayload::EpisodeFeedback(fb),
        );
    }
    for sfb in store.list_season_feedback(None).await? {
        map.insert(
            season_feedback_record_id(sfb.season_key()),
            SyncPayload::SeasonFeedback(sfb),
        );
    }
    for list in store.list_custom_lists().await? {
        map.insert(
            custom_list_record_id(&list.id),
            SyncPayload::CustomList(list),
        );
    }
    let settings = store.get_settings().await?;
    map.insert(
        settings_record_id().to_string(),
        SyncPayload::Settings(settings),
    );
    Ok(map)
}

/// Diffs live `store` contents against `state.last_payload_hashes` and enqueues new/updated/deleted
/// records into `state.outbox`, returning how many mutations were queued.
pub async fn diff_store_into_outbox<S: Store>(
    store: &S,
    state: &mut SyncState,
    device_id: &str,
    wall_now_ms: i64,
) -> StoreResult<usize> {
    let current = collect_store_payloads(store).await?;
    let mut queued = 0usize;

    for (record_id, payload) in &current {
        let hash = payload_hash(payload);
        if state.last_payload_hashes.get(record_id) == Some(&hash) {
            continue;
        }
        let ts_ms = state.next_timestamp(wall_now_ms);
        let env = SyncRecordEnvelope {
            record_id: record_id.clone(),
            updated_at_ms: ts_ms,
            device_id: device_id.to_string(),
            deleted: false,
            payload: payload.clone(),
        };
        state
            .record_versions
            .insert(record_id.clone(), env.version());
        state.last_payload_hashes.insert(record_id.clone(), hash);
        state.outbox.enqueue(env);
        queued += 1;
    }

    let removed_ids: Vec<String> = state
        .last_payload_hashes
        .keys()
        .filter(|id| !current.contains_key(*id))
        .cloned()
        .collect();
    for record_id in removed_ids {
        let ts_ms = state.next_timestamp(wall_now_ms);
        let env = SyncRecordEnvelope {
            record_id: record_id.clone(),
            updated_at_ms: ts_ms,
            device_id: device_id.to_string(),
            deleted: true,
            payload: SyncPayload::Tombstone,
        };
        state
            .record_versions
            .insert(record_id.clone(), env.version());
        state.last_payload_hashes.remove(&record_id);
        state.outbox.enqueue(env);
        queued += 1;
    }

    Ok(queued)
}

/// Applies incoming decrypted [`SyncRecordEnvelope`] deltas to `store` using strict deterministic
/// LWW ordering (`(updated_at_ms, device_id, deleted)`).
pub async fn merge_envelopes_into_store<S: Store>(
    store: &S,
    state: &mut SyncState,
    incoming: &[SyncRecordEnvelope],
) -> StoreResult<MergeSummary> {
    let mut summary = MergeSummary::default();

    for env in incoming {
        state.max_seen_ts_ms = state.max_seen_ts_ms.max(env.updated_at_ms);
        let incoming_ver = env.version();
        if let Some(existing_ver) = state.record_versions.get(&env.record_id)
            && !incoming_ver.is_strictly_newer_than(existing_ver)
        {
            summary.ignored_stale += 1;
            continue;
        }

        if env.deleted {
            match parse_record_id_target(&env.record_id) {
                DeleteTarget::Tracked(id) => {
                    let _ = store.delete_tracked_title(id).await?;
                }
                DeleteTarget::Watched(key, dt) => {
                    let _ = store.delete_watched_episode(key, dt).await?;
                }
                DeleteTarget::EpisodeFeedback(key) => {
                    let _ = store.delete_episode_feedback(key).await?;
                }
                DeleteTarget::SeasonFeedback(key) => {
                    let _ = store.delete_season_feedback(key).await?;
                }
                DeleteTarget::CustomList(id) => {
                    let _ = store.delete_custom_list(&id).await?;
                }
                DeleteTarget::None => {}
            }
            state.last_payload_hashes.remove(&env.record_id);
            summary.tombstoned += 1;
        } else {
            match &env.payload {
                SyncPayload::Tracked(t) => store.put_tracked_title(t.clone()).await?,
                SyncPayload::Watched(w) => store.put_watched_episode(w.clone()).await?,
                SyncPayload::EpisodeFeedback(fb) => store.put_episode_feedback(fb.clone()).await?,
                SyncPayload::SeasonFeedback(sfb) => store.put_season_feedback(sfb.clone()).await?,
                SyncPayload::CustomList(list) => store.put_custom_list(list.clone()).await?,
                SyncPayload::Settings(s) => store.put_settings(s.clone()).await?,
                SyncPayload::Tombstone => {}
            }
            state
                .last_payload_hashes
                .insert(env.record_id.clone(), payload_hash(&env.payload));
            summary.applied += 1;
        }

        state
            .record_versions
            .insert(env.record_id.clone(), incoming_ver.clone());
        if let Some(pending) = state.outbox.pending.get(&env.record_id)
            && !pending.version().is_strictly_newer_than(&incoming_ver)
        {
            state.outbox.pending.remove(&env.record_id);
        }
    }

    Ok(summary)
}

/// Returns the sorted set of `TitleId`s referenced by synced records so a newly paired device
/// knows which TMDB catalog titles to hydrate in the background.
pub async fn collect_synced_title_ids<S: Store>(store: &S) -> StoreResult<BTreeSet<TitleId>> {
    let mut ids = BTreeSet::new();
    for t in store.list_tracked_titles().await? {
        ids.insert(t.title_id);
    }
    for w in store.list_watched_episodes(None).await? {
        ids.insert(w.title_id);
    }
    for l in store.list_custom_lists().await? {
        for id in l.items {
            ids.insert(id);
        }
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use futures_executor::block_on;

    use crate::model::{TitleId, TrackingState};
    use crate::store::MemoryStore;

    use super::*;

    #[test]
    fn xchacha20_round_trip_and_aad_tamper_detection() {
        let creds = create_sync_credentials("Phone").expect("creds");
        let key = derive_record_key(&creds.group_root_secret_b64, &creds.sync_id).expect("key");
        let ts = DateTime::from_timestamp(1_750_000_000, 0).unwrap();
        let tracked = TrackedTitle {
            title_id: TitleId::tv(95396),
            state: TrackingState::Watching,
            added_at: ts,
            rating: Some(5),
            note: Some("Great season".to_string()),
        };
        let env = SyncRecordEnvelope {
            record_id: tracked_record_id(TitleId::tv(95396)),
            updated_at_ms: 1_750_000_000_000,
            device_id: creds.device_id.clone(),
            deleted: false,
            payload: SyncPayload::Tracked(tracked.clone()),
        };

        let mut enc = encrypt_record(&creds.sync_id, &key, &env).expect("encrypt");
        // Verify wire payload does not contain plaintext.
        assert!(!enc.nonce_blob_b64.contains("Great season"));

        let dec = decrypt_record(&creds.sync_id, &key, &enc).expect("decrypt");
        assert_eq!(dec, env);

        // Tampering with unencrypted AAD metadata must fail AEAD authentication.
        enc.updated_at_ms += 1;
        assert!(decrypt_record(&creds.sync_id, &key, &enc).is_err());

        enc.updated_at_ms -= 1;
        enc.deleted = true;
        assert!(decrypt_record(&creds.sync_id, &key, &enc).is_err());
    }

    #[test]
    fn pairing_uri_and_argon2id_code_wrap_round_trip() {
        let creds = create_sync_credentials("Laptop").expect("creds");
        let payload = PairingPayload {
            sync_id: creds.sync_id,
            group_root_secret_b64: creds.group_root_secret_b64,
            bootstrap_token: generate_random_hex(16).unwrap(),
            grant_id: generate_random_hex(8).unwrap(),
        };

        let uri = payload.to_pair_uri();
        assert_eq!(PairingPayload::from_pair_input(&uri).unwrap(), payload);

        let code = generate_pairing_code().expect("code");
        let wrapped = wrap_pairing_payload(&code, &payload).expect("wrap");
        assert!(!wrapped.wrapped_blob_b64.contains(&payload.sync_id));

        let normalized_no_dash = code.replace('-', "").to_ascii_lowercase();
        let unwrapped = unwrap_pairing_payload(&normalized_no_dash, &wrapped).expect("unwrap");
        assert_eq!(unwrapped, payload);

        assert!(unwrap_pairing_payload("ZZZZ-9999", &wrapped).is_err());
    }

    #[test]
    fn outbox_diff_and_tombstone_propagation_between_devices() {
        block_on(async {
            let store_a = MemoryStore::new();
            let store_b = MemoryStore::new();
            let mut state_a = SyncState::default();
            let mut state_b = SyncState::default();

            let ts = DateTime::from_timestamp(1_750_000_000, 0).unwrap();
            let id = TitleId::tv(1396);
            store_a
                .put_tracked_title(TrackedTitle {
                    title_id: id,
                    state: TrackingState::Watching,
                    added_at: ts,
                    rating: None,
                    note: None,
                })
                .await
                .unwrap();

            let queued1 = diff_store_into_outbox(&store_a, &mut state_a, "dev_a", 1_000)
                .await
                .unwrap();
            assert!(queued1 >= 1);
            let batch1 = state_a.outbox.take_batch(100);
            state_a.outbox.acknowledge(&batch1);
            assert!(state_a.outbox.is_empty());

            merge_envelopes_into_store(&store_b, &mut state_b, &batch1)
                .await
                .unwrap();
            assert!(store_b.get_tracked_title(id).await.unwrap().is_some());

            // Delete tracked title on Device A -> emits tombstone -> removes from Device B.
            store_a.delete_tracked_title(id).await.unwrap();
            let queued2 = diff_store_into_outbox(&store_a, &mut state_a, "dev_a", 2_000)
                .await
                .unwrap();
            assert_eq!(queued2, 1);
            let batch2 = state_a.outbox.take_batch(100);
            assert!(batch2[0].deleted);

            let res = merge_envelopes_into_store(&store_b, &mut state_b, &batch2)
                .await
                .unwrap();
            assert_eq!(res.tombstoned, 1);
            assert!(store_b.get_tracked_title(id).await.unwrap().is_none());
        });
    }

    #[test]
    fn sync_scheduler_debounces_throttles_focus_and_backs_off() {
        let cfg = SyncScheduleConfig {
            debounce_ms: 15_000,
            min_focus_interval_ms: 30_000,
            retry_base_ms: 15_000,
            retry_max_ms: 120_000,
        };
        let mut sched = SyncSchedulerState::new(false, 0);
        assert_eq!(sched.mark_local_change(1_000, cfg), None);
        assert!(!sched.should_sync_on_trigger(1_000, false, false, cfg));
        assert_eq!(sched.format_status_badge(1_000, false, false), None);

        sched.set_enabled(true, 0);
        assert_eq!(
            sched.format_status_badge(1_000, false, false).as_deref(),
            Some("Sync ready")
        );
        assert_eq!(
            sched.format_status_badge(1_000, false, true),
            None,
            "quiet mode hides idle sync badge"
        );

        // Local change debounces until now + 15s (unless forced).
        assert_eq!(sched.mark_local_change(10_000, cfg), Some(15_000));
        assert!(!sched.should_sync_on_trigger(20_000, false, false, cfg));
        assert!(sched.should_sync_on_trigger(25_000, false, false, cfg));
        assert!(sched.should_sync_on_trigger(12_000, false, true, cfg));
        assert!(!sched.should_sync_on_trigger(25_000, true, true, cfg));
        assert_eq!(
            sched.format_status_badge(15_000, false, true).as_deref(),
            Some("Changes queued")
        );

        // In-flight guard and success reset.
        sched.begin_sync();
        assert!(!sched.should_sync_on_trigger(30_000, false, true, cfg));
        assert_eq!(
            sched.format_status_badge(26_000, false, true).as_deref(),
            Some("Syncing…")
        );
        sched.record_success(30_000, 0);
        assert!(!sched.should_sync_on_trigger(45_000, false, false, cfg));
        assert!(sched.should_sync_on_trigger(60_000, false, false, cfg));
        assert_eq!(
            sched.format_status_badge(45_000, false, false).as_deref(),
            Some("Synced just now")
        );
        assert_eq!(
            sched.format_status_badge(45_000, false, true),
            None,
            "quiet mode hides synced idle badge"
        );
        assert_eq!(
            sched.format_status_badge(150_000, false, false).as_deref(),
            Some("Synced 2m ago")
        );

        // Exponential backoff capped at retry_max_ms, partial queue preserved, reset on success.
        assert_eq!(
            sched.record_failure(100_000, "net".to_string(), 3, cfg),
            15_000
        );
        assert_eq!(
            sched.format_status_badge(105_000, false, true).as_deref(),
            Some("Sync retry pending")
        );
        assert_eq!(
            sched.format_status_badge(105_000, true, true).as_deref(),
            Some("Offline · 3 queued")
        );
        assert_eq!(
            sched.record_failure(115_000, "net".to_string(), 3, cfg),
            30_000
        );
        assert_eq!(
            sched.record_failure(145_000, "net".to_string(), 3, cfg),
            60_000
        );
        assert_eq!(
            sched.record_failure(205_000, "net".to_string(), 3, cfg),
            120_000
        );
        assert_eq!(
            sched.record_failure(325_000, "net".to_string(), 3, cfg),
            120_000
        );
        assert!(!sched.should_sync_on_trigger(400_000, false, false, cfg));
        assert!(sched.should_sync_on_trigger(445_000, false, false, cfg));

        sched.record_success(450_000, 0);
        assert_eq!(sched.consecutive_failures, 0);
        assert_eq!(sched.last_error, None);
    }
}
