import crypto from "node:crypto";
import process from "node:process";

const BASE_URL = (process.env.CUE_API_URL || "https://cue-api.cue-api.workers.dev").replace(
  /\/+$/,
  "",
);

const CANARY_PLAINTEXT = "CUE_LIVE_SYNC_CANARY_TITLE_DO_NOT_LEAK";

function randHex(bytes) {
  return crypto.randomBytes(bytes).toString("hex");
}

function assert(condition, message) {
  if (!condition) {
    throw new Error(`Live sync verification failed: ${message}`);
  }
}

function encryptCanary(key, plaintext) {
  const iv = crypto.randomBytes(12);
  const cipher = crypto.createCipheriv("aes-256-gcm", key, iv);
  const enc = Buffer.concat([cipher.update(plaintext, "utf8"), cipher.final()]);
  const tag = cipher.getAuthTag();
  // Prefix with 24-byte nonce-sized header so it matches Worker blob validation (>24 bytes).
  const padded = Buffer.concat([crypto.randomBytes(12), iv, tag, enc]);
  return padded.toString("base64");
}

async function reqJson(method, path, { bearer, body } = {}) {
  const headers = { Accept: "application/json" };
  if (bearer) {
    headers.Authorization = `Bearer ${bearer}`;
  }
  if (body !== undefined) {
    headers["Content-Type"] = "application/json";
  }
  const resp = await fetch(`${BASE_URL}${path}`, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await resp.text();
  let json = null;
  try {
    json = text ? JSON.parse(text) : null;
  } catch {
    json = null;
  }
  return { status: resp.status, text, json };
}

async function main() {
  const syncId = `livecheck_${randHex(12)}`;
  const devAId = `deva_${randHex(10)}`;
  const devAToken = randHex(24);
  const devABearer = `${devAId}.${devAToken}`;

  const devBId = `devb_${randHex(10)}`;
  const devBToken = randHex(24);
  const devBBearer = `${devBId}.${devBToken}`;

  const grantId = `gr_${randHex(10)}`;
  const bootstrapToken = randHex(16);
  const rendezvousId = `rz_${randHex(12)}`;
  const key = crypto.randomBytes(32);

  let groupCreated = false;

  try {
    // 1. Device A creates a sync group.
    const createRes = await reqJson("POST", "/api/sync/group", {
      body: { sync_id: syncId, device_id: devAId, device_token: devAToken },
    });
    assert(
      createRes.status === 201 || createRes.status === 200,
      `POST /api/sync/group expected 200/201, got ${createRes.status}: ${createRes.text}`,
    );
    groupCreated = true;

    // 2. Device A encrypts a canary payload and pushes the opaque blob.
    const recordId = `watched:canary:${randHex(6)}`;
    const blobB64 = encryptCanary(key, CANARY_PLAINTEXT);
    assert(!blobB64.includes(CANARY_PLAINTEXT), "ciphertext must not contain plaintext canary");

    const pushRes = await reqJson("POST", "/api/sync/push", {
      bearer: devABearer,
      body: {
        records: [
          {
            record_id: recordId,
            updated_at_ms: Date.now(),
            device_id: devAId,
            deleted: false,
            nonce_blob_b64: blobB64,
          },
        ],
      },
    });
    assert(
      pushRes.status === 200 && pushRes.json?.accepted === 1,
      `POST /api/sync/push expected accepted=1, got ${pushRes.status}: ${pushRes.text}`,
    );

    // 3. Device A creates a one-time pairing grant + rendezvous blob.
    const grantRes = await reqJson("POST", "/api/sync/pair/grant", {
      bearer: devABearer,
      body: { grant_id: grantId, bootstrap_token: bootstrapToken },
    });
    assert(
      grantRes.status === 201 || grantRes.status === 200,
      `POST /api/sync/pair/grant failed: ${grantRes.status}: ${grantRes.text}`,
    );

    const wrappedBlob = encryptCanary(key, JSON.stringify({ sync_id: syncId, grant_id: grantId }));
    const pairCreateRes = await reqJson("POST", "/api/sync/pair/create", {
      bearer: devABearer,
      body: {
        rendezvous_id: rendezvousId,
        salt_b64: crypto.randomBytes(16).toString("base64"),
        nonce_b64: crypto.randomBytes(24).toString("base64"),
        wrapped_blob_b64: wrappedBlob,
      },
    });
    assert(
      pairCreateRes.status === 201 || pairCreateRes.status === 200,
      `POST /api/sync/pair/create failed: ${pairCreateRes.status}: ${pairCreateRes.text}`,
    );

    // 4. Device B fetches the rendezvous blob and completes pairing.
    const fetchRes = await reqJson("POST", "/api/sync/pair/fetch", {
      body: { rendezvous_id: rendezvousId, mark_failed: false },
    });
    assert(
      fetchRes.status === 200 && fetchRes.json?.wrapped_blob_b64 === wrappedBlob,
      `POST /api/sync/pair/fetch mismatch: ${fetchRes.status}: ${fetchRes.text}`,
    );

    const completeRes = await reqJson("POST", "/api/sync/pair/complete", {
      body: {
        sync_id: syncId,
        grant_id: grantId,
        bootstrap_token: bootstrapToken,
        device_id: devBId,
        device_token: devBToken,
      },
    });
    assert(
      completeRes.status === 201 || completeRes.status === 200,
      `POST /api/sync/pair/complete failed: ${completeRes.status}: ${completeRes.text}`,
    );

    // 5. Device B lists devices (expects 2 active devices) and pulls the exact encrypted blob.
    const listRes = await reqJson("GET", "/api/sync/devices", { bearer: devBBearer });
    assert(listRes.status === 200, `GET /api/sync/devices failed: ${listRes.status}: ${listRes.text}`);
    const activeDevices = (listRes.json?.devices || []).filter((d) => d.revoked_at_ms === null);
    assert(activeDevices.length === 2, `expected 2 active devices, got ${activeDevices.length}`);

    const pullRes = await reqJson("GET", "/api/sync/pull?since=0&limit=50", { bearer: devBBearer });
    assert(pullRes.status === 200, `GET /api/sync/pull failed: ${pullRes.status}: ${pullRes.text}`);
    assert(!pullRes.text.includes(CANARY_PLAINTEXT), "server response leaked plaintext canary");
    const rec = (pullRes.json?.records || []).find((r) => r.record_id === recordId);
    assert(rec && rec.nonce_blob_b64 === blobB64, "Device B did not pull matching opaque blob");

    // 6. Device A revokes Device B -> Device B is immediately blocked with HTTP 401.
    const revokeRes = await reqJson("POST", "/api/sync/devices/revoke", {
      bearer: devABearer,
      body: { device_id: devBId },
    });
    assert(
      revokeRes.status === 200,
      `POST /api/sync/devices/revoke failed: ${revokeRes.status}: ${revokeRes.text}`,
    );

    const revokedPull = await reqJson("GET", "/api/sync/pull?since=0&limit=50", {
      bearer: devBBearer,
    });
    assert(
      revokedPull.status === 401,
      `revoked Device B expected 401, got ${revokedPull.status}: ${revokedPull.text}`,
    );

    console.log(
      "Live E2EE sync verification passed: group create, opaque push, pairing, pull, device list, and revoke (401).",
    );
  } finally {
    if (groupCreated) {
      const delRes = await reqJson("DELETE", "/api/sync/group", { bearer: devABearer });
      assert(
        delRes.status === 200,
        `DELETE /api/sync/group cleanup failed: ${delRes.status}: ${delRes.text}`,
      );
      const afterDel = await reqJson("GET", "/api/sync/devices", { bearer: devABearer });
      assert(
        afterDel.status === 401,
        `deleted group expected 401, got ${afterDel.status}: ${afterDel.text}`,
      );
      console.log("Live sync cleanup passed: DELETE /api/sync/group returned 200 and invalidated tokens (401).");
    }
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
