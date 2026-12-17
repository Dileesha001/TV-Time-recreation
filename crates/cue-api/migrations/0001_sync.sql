-- Cloudflare D1 schema for account-free end-to-end encrypted sync (Task 5.8).
-- Stores ONLY opaque ciphertext blobs (`nonce_blob_b64`), SHA-256 token hashes, and metadata.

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
    rendezvous_id   TEXT PRIMARY KEY,
    salt_b64        TEXT NOT NULL,
    nonce_b64       TEXT NOT NULL,
    wrapped_blob_b64 TEXT NOT NULL,
    failed_tries    INTEGER NOT NULL DEFAULT 0,
    expires_at_ms   INTEGER NOT NULL
);
