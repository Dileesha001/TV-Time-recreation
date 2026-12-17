//! Cloudflare D1 opaque-blob E2EE sync endpoints (Task 5.8).
//!
//! Server stores ONLY opaque base64 ciphertexts (`nonce_blob_b64`), hashed device tokens
//! (`SHA-256`), anonymous random IDs, and timestamps. Plaintext titles, notes, or watch
//! history are never decrypted or visible here.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64_STD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use worker::{D1Database, Env, Headers, Request, Response, d1::D1Type};

use crate::error::ApiError;
use crate::routes::ApiRoute;

pub const MAX_RECORD_BYTES: usize = 16 * 1024;
pub const MAX_GROUP_BYTES: i64 = 10 * 1024 * 1024;
pub const MAX_DEVICES_PER_GROUP: i64 = 16;
pub const MAX_PUSH_BATCH: usize = 100;
pub const CLOCK_SKEW_MS: i64 = 300_000;
pub const PAIR_TTL_MS: i64 = 300_000;
pub const MAX_PAIR_TRIES: i64 = 3;

const SYNC_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS sync_groups (
    sync_id        TEXT PRIMARY KEY,
    next_seq       INTEGER NOT NULL DEFAULT 0,
    total_bytes    INTEGER NOT NULL DEFAULT 0,
    created_at_ms  INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS sync_devices (
    device_id      TEXT PRIMARY KEY,
    sync_id        TEXT NOT NULL REFERENCES sync_groups(sync_id) ON DELETE CASCADE,
    token_hash     TEXT NOT NULL,
    last_seen_ms   INTEGER NOT NULL,
    revoked_at_ms  INTEGER
);
CREATE INDEX IF NOT EXISTS idx_sync_devices_group ON sync_devices (sync_id);
CREATE TABLE IF NOT EXISTS sync_records (
    sync_id         TEXT NOT NULL REFERENCES sync_groups(sync_id) ON DELETE CASCADE,
    record_id       TEXT NOT NULL,
    seq             INTEGER NOT NULL,
    updated_at_ms   INTEGER NOT NULL,
    device_id       TEXT NOT NULL,
    deleted         INTEGER NOT NULL,
    nonce_blob_b64  TEXT NOT NULL,
    byte_len        INTEGER NOT NULL,
    PRIMARY KEY (sync_id, record_id)
);
CREATE INDEX IF NOT EXISTS idx_sync_records_seq ON sync_records (sync_id, seq);
CREATE TABLE IF NOT EXISTS pairing_grants (
    grant_id       TEXT PRIMARY KEY,
    sync_id        TEXT NOT NULL REFERENCES sync_groups(sync_id) ON DELETE CASCADE,
    token_hash     TEXT NOT NULL,
    expires_at_ms  INTEGER NOT NULL,
    used_at_ms     INTEGER
);
CREATE TABLE IF NOT EXISTS pairing_rendezvous (
    rendezvous_id    TEXT PRIMARY KEY,
    salt_b64         TEXT NOT NULL,
    nonce_b64        TEXT NOT NULL,
    wrapped_blob_b64 TEXT NOT NULL,
    failed_tries     INTEGER NOT NULL DEFAULT 0,
    expires_at_ms    INTEGER NOT NULL
);
"#;

#[derive(Debug, Deserialize)]
pub struct CreateGroupBody {
    pub sync_id: String,
    pub device_id: String,
    pub device_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncBlobInput {
    pub record_id: String,
    pub updated_at_ms: i64,
    pub device_id: String,
    pub deleted: bool,
    pub nonce_blob_b64: String,
}

#[derive(Debug, Deserialize)]
pub struct PushBody {
    #[serde(default)]
    pub records: Vec<SyncBlobInput>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PullRecordOut {
    pub record_id: String,
    pub seq: i64,
    pub updated_at_ms: i64,
    pub device_id: String,
    pub deleted: bool,
    pub nonce_blob_b64: String,
}

#[derive(Debug, Serialize)]
pub struct PullResponseBody {
    pub next_seq: i64,
    pub records: Vec<PullRecordOut>,
}

#[derive(Debug, Serialize)]
pub struct PushResponseBody {
    pub accepted: usize,
    pub next_seq: i64,
    pub total_bytes: i64,
}

#[derive(Debug, Deserialize)]
pub struct RevokeDeviceBody {
    pub device_id: String,
}

#[derive(Debug, Deserialize)]
pub struct PairGrantBody {
    pub grant_id: String,
    pub bootstrap_token: String,
}

#[derive(Debug, Deserialize)]
pub struct PairCreateBody {
    pub rendezvous_id: String,
    pub salt_b64: String,
    pub nonce_b64: String,
    pub wrapped_blob_b64: String,
}

#[derive(Debug, Deserialize)]
pub struct PairFetchBody {
    pub rendezvous_id: String,
    #[serde(default)]
    pub mark_failed: bool,
}

#[derive(Debug, Serialize)]
pub struct PairFetchOut {
    pub rendezvous_id: String,
    pub salt_b64: String,
    pub nonce_b64: String,
    pub wrapped_blob_b64: String,
}

#[derive(Debug, Deserialize)]
pub struct PairCompleteBody {
    pub sync_id: String,
    pub grant_id: String,
    pub bootstrap_token: String,
    pub device_id: String,
    pub device_token: String,
}

#[derive(Debug, Serialize)]
pub struct SyncDeviceOut {
    pub device_id: String,
    pub last_seen_ms: i64,
    pub revoked_at_ms: Option<i64>,
    pub is_current: bool,
}

#[derive(Debug, Serialize)]
pub struct DevicesListOut {
    pub sync_id: String,
    pub devices: Vec<SyncDeviceOut>,
}

#[derive(Debug, Serialize)]
pub struct OkStatus {
    pub ok: bool,
}

/// Computes lowercase hex SHA-256 for tokens before storing or comparing in D1.
pub fn sha256_hex(raw: &str) -> String {
    let digest = Sha256::digest(raw.as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Extracts `(device_id, device_token)` from `Authorization: Bearer <device_id>.<device_token>`.
pub fn parse_bearer_token(header: Option<&str>) -> Option<(String, String)> {
    let raw = header?.trim();
    let bearer = raw
        .strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))?
        .trim();
    let (dev_id, token) = bearer.split_once('.')?;
    if !is_valid_token_part(dev_id) || !is_valid_token_part(token) {
        return None;
    }
    Some((dev_id.to_string(), token.to_string()))
}

fn is_valid_token_part(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 128
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Validates opaque ciphertext base64 length (`<= 16 KiB` decoded) and returns decoded byte length.
pub fn validate_sync_record_blob(nonce_blob_b64: &str) -> Result<usize, ApiError> {
    let trimmed = nonce_blob_b64.trim();
    if trimmed.is_empty() {
        return Err(ApiError::invalid_sync_payload());
    }
    let decoded = B64_STD
        .decode(trimmed)
        .map_err(|_| ApiError::invalid_sync_payload())?;
    if decoded.len() <= 24 {
        return Err(ApiError::invalid_sync_payload());
    }
    if decoded.len() > MAX_RECORD_BYTES {
        return Err(ApiError::payload_too_large());
    }
    Ok(decoded.len())
}

fn sync_json_response<T: Serialize>(status: u16, value: &T) -> Result<Response, ApiError> {
    let bytes = serde_json::to_vec(value).map_err(|_| ApiError::internal())?;
    let headers = Headers::new();
    headers
        .set("Content-Type", "application/json")
        .map_err(|_| ApiError::internal())?;
    headers
        .set("Cache-Control", "no-store")
        .map_err(|_| ApiError::internal())?;
    Response::from_bytes(bytes)
        .map(|r| r.with_status(status).with_headers(headers))
        .map_err(|_| ApiError::internal())
}

fn map_d1_err<T>(res: worker::Result<T>) -> Result<T, ApiError> {
    res.map_err(|err| {
        worker::console_error!("D1 sync error: {err}");
        ApiError::internal()
    })
}

async fn ensure_schema(db: &D1Database) -> Result<(), ApiError> {
    for stmt in SYNC_SCHEMA_SQL.split(';') {
        let trimmed = stmt.trim();
        if trimmed.is_empty() {
            continue;
        }
        map_d1_err(db.prepare(trimmed).run().await)?;
    }
    Ok(())
}

#[derive(Deserialize)]
struct AuthRow {
    sync_id: String,
    token_hash: String,
    revoked_at_ms: Option<f64>,
}

async fn authenticate_device(
    req: &Request,
    db: &D1Database,
    now_ms: i64,
) -> Result<(String, String), ApiError> {
    let auth_header = req.headers().get("Authorization").ok().flatten();
    let (device_id, token) =
        parse_bearer_token(auth_header.as_deref()).ok_or_else(ApiError::unauthorized)?;

    let stmt = map_d1_err(
        db.prepare(
            "SELECT sync_id, token_hash, revoked_at_ms FROM sync_devices WHERE device_id = ?1 LIMIT 1",
        )
        .bind_refs([&D1Type::Text(&device_id)]),
    )?;
    let row: Option<AuthRow> = map_d1_err(stmt.first(None).await)?;
    let Some(auth) = row else {
        return Err(ApiError::unauthorized());
    };
    if auth.revoked_at_ms.is_some() {
        return Err(ApiError::unauthorized());
    }
    let expected_hash = sha256_hex(&token);
    if auth.token_hash != expected_hash {
        return Err(ApiError::unauthorized());
    }

    let update_seen = map_d1_err(
        db.prepare("UPDATE sync_devices SET last_seen_ms = ?1 WHERE device_id = ?2")
            .bind_refs([&D1Type::Real(now_ms as f64), &D1Type::Text(&device_id)]),
    )?;
    let _ = map_d1_err(update_seen.run().await)?;
    Ok((auth.sync_id, device_id))
}

async fn read_json_body<T: for<'de> Deserialize<'de>>(mut req: Request) -> Result<T, ApiError> {
    let text = req
        .text()
        .await
        .map_err(|_| ApiError::invalid_sync_payload())?;
    if text.len() > 2 * 1024 * 1024 {
        return Err(ApiError::payload_too_large());
    }
    serde_json::from_str::<T>(&text).map_err(|_| ApiError::invalid_sync_payload())
}

#[derive(Deserialize)]
struct GroupTotalsRow {
    next_seq: f64,
    total_bytes: f64,
}

#[derive(Deserialize)]
struct ExistingRecordRow {
    updated_at_ms: f64,
    device_id: String,
    deleted: f64,
    byte_len: f64,
}

#[derive(Deserialize)]
struct PullDbRow {
    record_id: String,
    seq: f64,
    updated_at_ms: f64,
    device_id: String,
    deleted: f64,
    nonce_blob_b64: String,
}

#[derive(Deserialize)]
struct DeviceDbRow {
    device_id: String,
    last_seen_ms: f64,
    revoked_at_ms: Option<f64>,
}

#[derive(Deserialize)]
struct CountRow {
    cnt: f64,
}

#[derive(Deserialize)]
struct GrantRow {
    sync_id: String,
    token_hash: String,
    expires_at_ms: f64,
    used_at_ms: Option<f64>,
}

#[derive(Deserialize)]
struct RendezvousRow {
    salt_b64: String,
    nonce_b64: String,
    wrapped_blob_b64: String,
    failed_tries: f64,
    expires_at_ms: f64,
}

/// Handles all `/api/sync/*` endpoints backed by Cloudflare D1 (`SYNC_DB`).
pub async fn handle_sync_request(
    req: Request,
    route: ApiRoute,
    env: &Env,
    now_ms: u64,
) -> Result<Response, ApiError> {
    let db = env
        .d1("SYNC_DB")
        .map_err(|_| ApiError::sync_not_configured())?;
    ensure_schema(&db).await?;
    let now_i64 = now_ms as i64;

    match route {
        ApiRoute::SyncCreateGroup => {
            let body: CreateGroupBody = read_json_body(req).await?;
            if !is_valid_token_part(&body.sync_id)
                || !is_valid_token_part(&body.device_id)
                || !is_valid_token_part(&body.device_token)
            {
                return Err(ApiError::invalid_sync_payload());
            }
            let token_hash = sha256_hex(&body.device_token);

            let insert_group = map_d1_err(
                db.prepare(
                    "INSERT INTO sync_groups (sync_id, next_seq, total_bytes, created_at_ms) VALUES (?1, 0, 0, ?2)",
                )
                .bind_refs([
                    &D1Type::Text(&body.sync_id),
                    &D1Type::Real(now_i64 as f64),
                ]),
            )?;
            map_d1_err(insert_group.run().await)?;

            let insert_dev = map_d1_err(
                db.prepare(
                    "INSERT INTO sync_devices (device_id, sync_id, token_hash, last_seen_ms, revoked_at_ms) VALUES (?1, ?2, ?3, ?4, NULL)",
                )
                .bind_refs([
                    &D1Type::Text(&body.device_id),
                    &D1Type::Text(&body.sync_id),
                    &D1Type::Text(&token_hash),
                    &D1Type::Real(now_i64 as f64),
                ]),
            )?;
            map_d1_err(insert_dev.run().await)?;
            sync_json_response(201, &OkStatus { ok: true })
        }

        ApiRoute::SyncDeleteGroup => {
            let (sync_id, _) = authenticate_device(&req, &db, now_i64).await?;
            for sql in [
                "DELETE FROM sync_records WHERE sync_id = ?1",
                "DELETE FROM pairing_grants WHERE sync_id = ?1",
                "DELETE FROM sync_devices WHERE sync_id = ?1",
                "DELETE FROM sync_groups WHERE sync_id = ?1",
            ] {
                let stmt = map_d1_err(db.prepare(sql).bind_refs([&D1Type::Text(&sync_id)]))?;
                map_d1_err(stmt.run().await)?;
            }
            sync_json_response(200, &OkStatus { ok: true })
        }

        ApiRoute::SyncPush => {
            let (sync_id, auth_device_id) = authenticate_device(&req, &db, now_i64).await?;
            let body: PushBody = read_json_body(req).await?;
            if body.records.len() > MAX_PUSH_BATCH {
                return Err(ApiError::invalid_sync_payload());
            }

            let group_stmt = map_d1_err(
                db.prepare("SELECT next_seq, total_bytes FROM sync_groups WHERE sync_id = ?1")
                    .bind_refs([&D1Type::Text(&sync_id)]),
            )?;
            let group: GroupTotalsRow =
                map_d1_err(group_stmt.first(None).await)?.ok_or_else(ApiError::unauthorized)?;
            let mut next_seq = group.next_seq as i64;
            let mut total_bytes = group.total_bytes as i64;
            let mut accepted = 0usize;

            for rec in body.records {
                if rec.record_id.trim().is_empty()
                    || rec.record_id.len() > 200
                    || !is_valid_token_part(&rec.device_id)
                {
                    return Err(ApiError::invalid_sync_payload());
                }
                let byte_len = validate_sync_record_blob(&rec.nonce_blob_b64)? as i64;
                let clamped_ts = rec.updated_at_ms.min(now_i64.saturating_add(CLOCK_SKEW_MS));
                let del_flag = i32::from(rec.deleted);

                let existing_stmt = map_d1_err(
                    db.prepare(
                        "SELECT updated_at_ms, device_id, deleted, byte_len FROM sync_records WHERE sync_id = ?1 AND record_id = ?2 LIMIT 1",
                    )
                    .bind_refs([&D1Type::Text(&sync_id), &D1Type::Text(&rec.record_id)]),
                )?;
                let existing: Option<ExistingRecordRow> =
                    map_d1_err(existing_stmt.first(None).await)?;

                let old_bytes = existing.as_ref().map(|e| e.byte_len as i64).unwrap_or(0);
                if let Some(prev) = existing {
                    let prev_key = (
                        prev.updated_at_ms as i64,
                        prev.device_id,
                        (prev.deleted as i64) != 0,
                    );
                    let inc_key = (clamped_ts, rec.device_id.clone(), rec.deleted);
                    if inc_key <= prev_key {
                        continue;
                    }
                }

                let projected_bytes = total_bytes - old_bytes + byte_len;
                if projected_bytes > MAX_GROUP_BYTES {
                    return Err(ApiError::quota_exceeded());
                }

                next_seq += 1;
                total_bytes = projected_bytes;
                accepted += 1;

                let upsert_stmt = map_d1_err(
                    db.prepare(
                        "INSERT INTO sync_records (sync_id, record_id, seq, updated_at_ms, device_id, deleted, nonce_blob_b64, byte_len)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                         ON CONFLICT(sync_id, record_id) DO UPDATE SET
                             seq = excluded.seq,
                             updated_at_ms = excluded.updated_at_ms,
                             device_id = excluded.device_id,
                             deleted = excluded.deleted,
                             nonce_blob_b64 = excluded.nonce_blob_b64,
                             byte_len = excluded.byte_len",
                    )
                    .bind_refs([
                        &D1Type::Text(&sync_id),
                        &D1Type::Text(&rec.record_id),
                        &D1Type::Real(next_seq as f64),
                        &D1Type::Real(clamped_ts as f64),
                        &D1Type::Text(&rec.device_id),
                        &D1Type::Integer(del_flag),
                        &D1Type::Text(&rec.nonce_blob_b64),
                        &D1Type::Real(byte_len as f64),
                    ]),
                )?;
                map_d1_err(upsert_stmt.run().await)?;
            }

            if accepted > 0 {
                let upd_group = map_d1_err(
                    db.prepare(
                        "UPDATE sync_groups SET next_seq = ?1, total_bytes = ?2 WHERE sync_id = ?3",
                    )
                    .bind_refs([
                        &D1Type::Real(next_seq as f64),
                        &D1Type::Real(total_bytes as f64),
                        &D1Type::Text(&sync_id),
                    ]),
                )?;
                map_d1_err(upd_group.run().await)?;
            }

            let _ = auth_device_id;
            sync_json_response(
                200,
                &PushResponseBody {
                    accepted,
                    next_seq,
                    total_bytes,
                },
            )
        }

        ApiRoute::SyncPull { since, limit } => {
            let (sync_id, _) = authenticate_device(&req, &db, now_i64).await?;
            let group_stmt = map_d1_err(
                db.prepare("SELECT next_seq, total_bytes FROM sync_groups WHERE sync_id = ?1")
                    .bind_refs([&D1Type::Text(&sync_id)]),
            )?;
            let group: GroupTotalsRow =
                map_d1_err(group_stmt.first(None).await)?.ok_or_else(ApiError::unauthorized)?;

            let pull_stmt = map_d1_err(
                db.prepare(
                    "SELECT record_id, seq, updated_at_ms, device_id, deleted, nonce_blob_b64
                     FROM sync_records WHERE sync_id = ?1 AND seq > ?2
                     ORDER BY seq ASC LIMIT ?3",
                )
                .bind_refs([
                    &D1Type::Text(&sync_id),
                    &D1Type::Real(since as f64),
                    &D1Type::Integer(limit as i32),
                ]),
            )?;
            let res = map_d1_err(pull_stmt.all().await)?;
            let rows: Vec<PullDbRow> = map_d1_err(res.results())?;
            let records: Vec<PullRecordOut> = rows
                .into_iter()
                .map(|r| PullRecordOut {
                    record_id: r.record_id,
                    seq: r.seq as i64,
                    updated_at_ms: r.updated_at_ms as i64,
                    device_id: r.device_id,
                    deleted: (r.deleted as i64) != 0,
                    nonce_blob_b64: r.nonce_blob_b64,
                })
                .collect();

            let next_seq = records
                .last()
                .map(|r| r.seq)
                .unwrap_or(group.next_seq as i64);

            sync_json_response(200, &PullResponseBody { next_seq, records })
        }

        ApiRoute::SyncListDevices => {
            let (sync_id, current_device_id) = authenticate_device(&req, &db, now_i64).await?;
            let stmt = map_d1_err(
                db.prepare(
                    "SELECT device_id, last_seen_ms, revoked_at_ms FROM sync_devices WHERE sync_id = ?1 ORDER BY last_seen_ms DESC",
                )
                .bind_refs([&D1Type::Text(&sync_id)]),
            )?;
            let res = map_d1_err(stmt.all().await)?;
            let rows: Vec<DeviceDbRow> = map_d1_err(res.results())?;
            let devices = rows
                .into_iter()
                .map(|d| SyncDeviceOut {
                    is_current: d.device_id == current_device_id,
                    device_id: d.device_id,
                    last_seen_ms: d.last_seen_ms as i64,
                    revoked_at_ms: d.revoked_at_ms.map(|v| v as i64),
                })
                .collect();
            sync_json_response(200, &DevicesListOut { sync_id, devices })
        }

        ApiRoute::SyncRevokeDevice => {
            let (sync_id, _) = authenticate_device(&req, &db, now_i64).await?;
            let body: RevokeDeviceBody = read_json_body(req).await?;
            if !is_valid_token_part(&body.device_id) {
                return Err(ApiError::invalid_sync_payload());
            }
            let stmt = map_d1_err(
                db.prepare(
                    "UPDATE sync_devices SET revoked_at_ms = ?1 WHERE sync_id = ?2 AND device_id = ?3",
                )
                .bind_refs([
                    &D1Type::Real(now_i64 as f64),
                    &D1Type::Text(&sync_id),
                    &D1Type::Text(&body.device_id),
                ]),
            )?;
            map_d1_err(stmt.run().await)?;
            sync_json_response(200, &OkStatus { ok: true })
        }

        ApiRoute::SyncPairGrant => {
            let (sync_id, _) = authenticate_device(&req, &db, now_i64).await?;
            let body: PairGrantBody = read_json_body(req).await?;
            if !is_valid_token_part(&body.grant_id) || !is_valid_token_part(&body.bootstrap_token) {
                return Err(ApiError::invalid_sync_payload());
            }
            let expires_at = now_i64.saturating_add(PAIR_TTL_MS);
            let token_hash = sha256_hex(&body.bootstrap_token);
            let stmt = map_d1_err(
                db.prepare(
                    "INSERT INTO pairing_grants (grant_id, sync_id, token_hash, expires_at_ms, used_at_ms) VALUES (?1, ?2, ?3, ?4, NULL)",
                )
                .bind_refs([
                    &D1Type::Text(&body.grant_id),
                    &D1Type::Text(&sync_id),
                    &D1Type::Text(&token_hash),
                    &D1Type::Real(expires_at as f64),
                ]),
            )?;
            map_d1_err(stmt.run().await)?;
            sync_json_response(201, &OkStatus { ok: true })
        }

        ApiRoute::SyncPairCreate => {
            let (_sync_id, _) = authenticate_device(&req, &db, now_i64).await?;
            let body: PairCreateBody = read_json_body(req).await?;
            if !is_valid_token_part(&body.rendezvous_id)
                || body.salt_b64.len() > 256
                || body.nonce_b64.len() > 256
                || body.wrapped_blob_b64.len() > 4096
            {
                return Err(ApiError::invalid_sync_payload());
            }
            let expires_at = now_i64.saturating_add(PAIR_TTL_MS);
            let stmt = map_d1_err(
                db.prepare(
                    "INSERT INTO pairing_rendezvous (rendezvous_id, salt_b64, nonce_b64, wrapped_blob_b64, failed_tries, expires_at_ms)
                     VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                )
                .bind_refs([
                    &D1Type::Text(&body.rendezvous_id),
                    &D1Type::Text(&body.salt_b64),
                    &D1Type::Text(&body.nonce_b64),
                    &D1Type::Text(&body.wrapped_blob_b64),
                    &D1Type::Real(expires_at as f64),
                ]),
            )?;
            map_d1_err(stmt.run().await)?;
            sync_json_response(201, &OkStatus { ok: true })
        }

        ApiRoute::SyncPairFetch => {
            let body: PairFetchBody = read_json_body(req).await?;
            if !is_valid_token_part(&body.rendezvous_id) {
                return Err(ApiError::pairing_expired());
            }
            let stmt = map_d1_err(
                db.prepare(
                    "SELECT salt_b64, nonce_b64, wrapped_blob_b64, failed_tries, expires_at_ms FROM pairing_rendezvous WHERE rendezvous_id = ?1 LIMIT 1",
                )
                .bind_refs([&D1Type::Text(&body.rendezvous_id)]),
            )?;
            let row: Option<RendezvousRow> = map_d1_err(stmt.first(None).await)?;
            let Some(found) = row else {
                return Err(ApiError::pairing_expired());
            };
            if (found.expires_at_ms as i64) < now_i64
                || (found.failed_tries as i64) >= MAX_PAIR_TRIES
            {
                let del = map_d1_err(
                    db.prepare("DELETE FROM pairing_rendezvous WHERE rendezvous_id = ?1")
                        .bind_refs([&D1Type::Text(&body.rendezvous_id)]),
                )?;
                let _ = map_d1_err(del.run().await)?;
                return Err(ApiError::pairing_expired());
            }
            if body.mark_failed {
                let next_tries = (found.failed_tries as i64) + 1;
                if next_tries >= MAX_PAIR_TRIES {
                    let del = map_d1_err(
                        db.prepare("DELETE FROM pairing_rendezvous WHERE rendezvous_id = ?1")
                            .bind_refs([&D1Type::Text(&body.rendezvous_id)]),
                    )?;
                    let _ = map_d1_err(del.run().await)?;
                } else {
                    let upd = map_d1_err(
                        db.prepare("UPDATE pairing_rendezvous SET failed_tries = ?1 WHERE rendezvous_id = ?2")
                            .bind_refs([
                                &D1Type::Real(next_tries as f64),
                                &D1Type::Text(&body.rendezvous_id),
                            ]),
                    )?;
                    let _ = map_d1_err(upd.run().await)?;
                }
                return Err(ApiError::pairing_expired());
            }

            sync_json_response(
                200,
                &PairFetchOut {
                    rendezvous_id: body.rendezvous_id,
                    salt_b64: found.salt_b64,
                    nonce_b64: found.nonce_b64,
                    wrapped_blob_b64: found.wrapped_blob_b64,
                },
            )
        }

        ApiRoute::SyncPairComplete => {
            let body: PairCompleteBody = read_json_body(req).await?;
            if !is_valid_token_part(&body.sync_id)
                || !is_valid_token_part(&body.grant_id)
                || !is_valid_token_part(&body.bootstrap_token)
                || !is_valid_token_part(&body.device_id)
                || !is_valid_token_part(&body.device_token)
            {
                return Err(ApiError::invalid_sync_payload());
            }

            let stmt = map_d1_err(
                db.prepare(
                    "SELECT sync_id, token_hash, expires_at_ms, used_at_ms FROM pairing_grants WHERE grant_id = ?1 LIMIT 1",
                )
                .bind_refs([&D1Type::Text(&body.grant_id)]),
            )?;
            let grant: GrantRow =
                map_d1_err(stmt.first(None).await)?.ok_or_else(ApiError::pairing_expired)?;

            let token_hash = sha256_hex(&body.bootstrap_token);
            if grant.sync_id != body.sync_id
                || grant.token_hash != token_hash
                || grant.used_at_ms.is_some()
                || (grant.expires_at_ms as i64) < now_i64
            {
                return Err(ApiError::pairing_expired());
            }

            let cnt_stmt = map_d1_err(
                db.prepare(
                    "SELECT COUNT(*) AS cnt FROM sync_devices WHERE sync_id = ?1 AND revoked_at_ms IS NULL",
                )
                .bind_refs([&D1Type::Text(&body.sync_id)]),
            )?;
            let cnt_row: CountRow =
                map_d1_err(cnt_stmt.first(None).await)?.unwrap_or(CountRow { cnt: 0.0 });
            if (cnt_row.cnt as i64) >= MAX_DEVICES_PER_GROUP {
                return Err(ApiError::forbidden());
            }

            let mark_used = map_d1_err(
                db.prepare("UPDATE pairing_grants SET used_at_ms = ?1 WHERE grant_id = ?2")
                    .bind_refs([&D1Type::Real(now_i64 as f64), &D1Type::Text(&body.grant_id)]),
            )?;
            map_d1_err(mark_used.run().await)?;

            let dev_hash = sha256_hex(&body.device_token);
            let ins_dev = map_d1_err(
                db.prepare(
                    "INSERT INTO sync_devices (device_id, sync_id, token_hash, last_seen_ms, revoked_at_ms) VALUES (?1, ?2, ?3, ?4, NULL)",
                )
                .bind_refs([
                    &D1Type::Text(&body.device_id),
                    &D1Type::Text(&body.sync_id),
                    &D1Type::Text(&dev_hash),
                    &D1Type::Real(now_i64 as f64),
                ]),
            )?;
            map_d1_err(ins_dev.run().await)?;
            sync_json_response(201, &OkStatus { ok: true })
        }

        _ => Err(ApiError::not_found()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bearer_tokens_strictly() {
        assert_eq!(
            parse_bearer_token(Some("Bearer dev_1.tok_abc")),
            Some(("dev_1".to_string(), "tok_abc".to_string()))
        );
        assert_eq!(parse_bearer_token(Some("Bearer no-dot")), None);
        assert_eq!(parse_bearer_token(Some("Basic abc.def")), None);
        assert_eq!(parse_bearer_token(None), None);
    }

    #[test]
    fn enforces_16_kib_opaque_blob_size_limit() {
        let valid_blob = B64_STD.encode(vec![42u8; 128]);
        assert_eq!(validate_sync_record_blob(&valid_blob), Ok(128));

        let too_short = B64_STD.encode(vec![1u8; 10]);
        assert_eq!(
            validate_sync_record_blob(&too_short).unwrap_err().code,
            "invalid_sync_payload"
        );

        let too_large = B64_STD.encode(vec![7u8; MAX_RECORD_BYTES + 1]);
        assert_eq!(
            validate_sync_record_blob(&too_large).unwrap_err().code,
            "payload_too_large"
        );
    }
}
