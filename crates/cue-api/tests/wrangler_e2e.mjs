// End-to-end tests for `cue-api` running inside `wrangler dev` against a local mock TMDB server.
// Uses only Node.js built-in modules and the hand-written fixtures in `crates/cue-tmdb/tests/fixtures`.

import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const API_CRATE_DIR = path.resolve(__dirname, "..");
const FIXTURES_DIR = path.resolve(API_CRATE_DIR, "../cue-tmdb/tests/fixtures");

const ALLOWED_ORIGIN = "https://cue-app-d2i.pages.dev";
const DISALLOWED_ORIGIN = "https://evil.example";
const FALLBACK_TEST_TOKEN = "test-secret-never-leak";

function readFixture(name) {
  return fs.readFileSync(path.join(FIXTURES_DIR, name), "utf8");
}

function getFreePort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.unref();
    srv.on("error", reject);
    srv.listen(0, "127.0.0.1", () => {
      const address = srv.address();
      if (!address || typeof address === "string") {
        srv.close(() => reject(new Error("Could not determine free port")));
        return;
      }
      const { port } = address;
      srv.close((err) => (err ? reject(err) : resolve(port)));
    });
  });
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function startMockTmdbServer() {
  const fixtures = {
    "/search/multi": readFixture("search_multi.json"),
    "/tv/1001": readFixture("tv_details.json"),
    "/tv/1001/watch/providers": readFixture("watch_providers.json"),
    "/movie/2001": readFixture("movie_details.json"),
    "/movie/2001/watch/providers": readFixture("watch_providers.json"),
    "/tv/1001/season/1": readFixture("season_details.json"),
    "/trending/all/week": readFixture("trending.json"),
    "/find/tt1234567": readFixture("find_external.json"),
    "/find/81189": readFixture("find_external.json"),
  };

  const counts = new Map();
  const faults = new Map();
  const observedTokens = new Set();

  const server = http.createServer((req, res) => {
    const reqUrl = new URL(req.url || "/", "http://127.0.0.1");
    const pathname = reqUrl.pathname;

    const authHeader = req.headers.authorization || "";
    assert.ok(
      authHeader.startsWith("Bearer ") && authHeader.length > "Bearer ".length,
      `Expected Bearer authorization header on ${pathname}, got "${authHeader}"`,
    );
    observedTokens.add(authHeader.slice("Bearer ".length));

    counts.set(pathname, (counts.get(pathname) || 0) + 1);

    if (faults.has(pathname)) {
      const fault = faults.get(pathname);
      res.writeHead(fault.status, { "Content-Type": "application/json" });
      res.end(fault.body);
      return;
    }

    if (Object.hasOwn(fixtures, pathname)) {
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(fixtures[pathname]);
      return;
    }

    res.writeHead(404, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ status_code: 34, status_message: "Not found" }));
  });

  return new Promise((resolve, reject) => {
    server.on("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const address = server.address();
      resolve({
        port: address.port,
        counts,
        faults,
        observedTokens,
        totalCalls() {
          let total = 0;
          for (const count of counts.values()) {
            total += count;
          }
          return total;
        },
        close() {
          server.closeAllConnections?.();
          return new Promise((res) => server.close(() => res()));
        },
      });
    });
  });
}

async function killProcessTree(child) {
  if (!child) {
    return;
  }
  try {
    child.stdout?.destroy();
    child.stderr?.destroy();
  } catch {
    // Ignore stream teardown errors.
  }
  if (child.exitCode !== null) {
    return;
  }
  if (process.platform === "win32") {
    spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], {
      stdio: "ignore",
    });
  } else {
    try {
      process.kill(-child.pid, "SIGTERM");
    } catch {
      // Process group may already be gone.
    }
    await sleep(200);
    try {
      process.kill(-child.pid, "SIGKILL");
    } catch {
      // Process group exited cleanly on SIGTERM.
    }
  }
}

async function startWranglerDev({ mockPort, persistDir, extraVars = {}, configPath = null }) {
  const port = await getFreePort();
  const inspectorPort = await getFreePort();
  const baseUrl = `http://127.0.0.1:${port}`;

  const vars = {
    TMDB_BASE_URL: `http://127.0.0.1:${mockPort}`,
    TMDB_READ_ACCESS_TOKEN: FALLBACK_TEST_TOKEN,
    ALLOWED_ORIGINS: ALLOWED_ORIGIN,
    CACHE_ONLY: "false",
    RATE_LIMIT_PER_MIN: "30",
    MISS_RATE_LIMIT_PER_MIN: "25",
    DAILY_UPSTREAM_CAP: "5000",
    ...extraVars,
  };

  const wranglerArgs = ["dev"];
  if (configPath) {
    wranglerArgs.push("-c", configPath);
  }
  wranglerArgs.push(
    "--ip",
    "127.0.0.1",
    "--port",
    String(port),
    "--inspector-port",
    String(inspectorPort),
    "--persist-to",
    persistDir,
    "--local-protocol",
    "http",
    "--log-level",
    "warn",
  );
  for (const [k, v] of Object.entries(vars)) {
    wranglerArgs.push("--var", `${k}:${v}`);
  }

  let child;
  const logs = [];
  const detached = process.platform !== "win32";
  if (process.env.WRANGLER_BIN) {
    child = spawn(process.env.WRANGLER_BIN, wranglerArgs, {
      cwd: API_CRATE_DIR,
      detached,
      stdio: ["ignore", "pipe", "pipe"],
    });
  } else if (process.platform === "win32") {
    child = spawn("cmd.exe", ["/c", "wrangler.cmd", ...wranglerArgs], {
      cwd: API_CRATE_DIR,
      stdio: ["ignore", "pipe", "pipe"],
    });
  } else {
    child = spawn("npx", ["--yes", "wrangler@4", ...wranglerArgs], {
      cwd: API_CRATE_DIR,
      detached: true,
      stdio: ["ignore", "pipe", "pipe"],
    });
  }

  child.stdout.on("data", (chunk) => logs.push(chunk.toString()));
  child.stderr.on("data", (chunk) => logs.push(chunk.toString()));

  const deadline = Date.now() + 90_000;
  while (Date.now() < deadline) {
    if (child.exitCode !== null) {
      throw new Error(
        `wrangler dev exited early (${child.exitCode}):\n${logs.join("")}`,
      );
    }
    try {
      const resp = await fetch(`${baseUrl}/api/health`);
      if (resp.status === 200) {
        const body = await resp.json();
        if (body && body.ok === true) {
          return {
            baseUrl,
            stop: async () => {
              await killProcessTree(child);
              await sleep(250);
            },
          };
        }
      }
    } catch {
      // Server still starting up.
    }
    await sleep(300);
  }

  await killProcessTree(child);
  throw new Error(
    `Timed out waiting for wrangler dev at ${baseUrl}:\n${logs.join("")}`,
  );
}

function assertNoSecretLeak(text, headers, observedTokens) {
  for (const token of [FALLBACK_TEST_TOKEN, ...observedTokens]) {
    if (!token) continue;
    assert.ok(!text.includes(token), "Secret token leaked in response body");
    for (const [k, v] of headers.entries()) {
      assert.ok(
        !v.includes(token),
        `Secret token leaked in response header ${k}`,
      );
    }
  }
}

function assertErrorShape(body, expectedCode) {
  assert.deepEqual(Object.keys(body).sort(), ["code", "message"]);
  assert.equal(body.code, expectedCode);
  assert.equal(typeof body.message, "string");
  assert.ok(body.message.length > 0);
}

async function runSuite() {
  const mock = await startMockTmdbServer();
  const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), "cue-api-e2e-"));

  try {
    // Pass 1: Routes, caching, stale-on-error, validation, error shape, CORS, flood limit.
    const persist1 = path.join(tempRoot, "persist-1");
    const worker1 = await startWranglerDev({
      mockPort: mock.port,
      persistDir: persist1,
      extraVars: {
        CACHE_TTL_OVERRIDE_SECS: "2",
        RATE_LIMIT_PER_MIN: "35",
        MISS_RATE_LIMIT_PER_MIN: "25",
      },
    });

    try {
      const getJson = async (urlPath, headers = {}) => {
        const resp = await fetch(`${worker1.baseUrl}${urlPath}`, { headers });
        const text = await resp.text();
        assertNoSecretLeak(text, resp.headers, mock.observedTokens);
        const json = text ? JSON.parse(text) : null;
        return { status: resp.status, headers: resp.headers, json };
      };

      // 1. Health check
      {
        const res = await getJson("/api/health");
        assert.equal(res.status, 200);
        assert.deepEqual(res.json, { ok: true });
      }

      // 2. All four routes: MISS on first request, HIT-* on second with zero extra TMDB calls.
      const routesToTest = [
        {
          path: "/api/search?q=Harbor",
          mockPath: "/search/multi",
          check: (data) => {
            assert.equal(data.results.length, 2);
            assert.ok(
              data.results.every(
                (item) =>
                  item.media_type === "tv" || item.media_type === "movie",
              ),
            );
          },
        },
        {
          path: "/api/title/tv/1001",
          mockPath: "/tv/1001",
          check: (data) => {
            assert.equal(data.id, 1001);
            assert.equal(data.name, "Harbor Light");
          },
        },
        {
          path: "/api/title/movie/2001",
          mockPath: "/movie/2001",
          check: (data) => {
            assert.equal(data.id, 2001);
            assert.equal(data.title, "Midnight Signal");
          },
        },
        {
          path: "/api/season/1001/1",
          mockPath: "/tv/1001/season/1",
          check: (data) => {
            assert.equal(data.season_number, 1);
            assert.equal(data.episodes.length, 3);
          },
        },
        {
          path: "/api/providers/tv/1001",
          mockPath: "/tv/1001/watch/providers",
          check: (data) => {
            assert.ok(data.results && data.results.US);
            assert.equal(data.results.US.flatrate[0].provider_name, "Harbor+");
          },
        },
        {
          path: "/api/trending",
          mockPath: "/trending/all/week",
          check: (data) => {
            assert.equal(data.results.length, 2);
          },
        },
        {
          path: "/api/find/imdb_id/tt1234567",
          mockPath: "/find/tt1234567",
          check: (data) => {
            assert.equal(data.tv_results.length, 1);
            assert.equal(data.tv_results[0].id, 1001);
          },
        },
      ];

      for (const route of routesToTest) {
        const first = await getJson(route.path);
        assert.equal(first.status, 200, `${route.path} first call status`);
        assert.equal(first.headers.get("X-Cue-Cache"), "MISS");
        route.check(first.json);
        assert.equal(mock.counts.get(route.mockPath), 1);

        // Allow wait_until cache write to settle.
        await sleep(250);

        const second = await getJson(route.path);
        assert.equal(second.status, 200, `${route.path} second call status`);
        const cacheHeader = second.headers.get("X-Cue-Cache") || "";
        assert.ok(
          cacheHeader.startsWith("HIT-"),
          `Expected HIT-* for ${route.path}, got ${cacheHeader}`,
        );
        route.check(second.json);
        assert.equal(
          mock.counts.get(route.mockPath),
          1,
          `Cache hit on ${route.path} should not call TMDB again`,
        );
      }

      // 3b. Batched /api/resolve shares cache with /api/find and fetches only uncached entries.
      {
        const batchRes = await getJson("/api/resolve?ids=imdb:tt1234567,tvdb:81189");
        assert.equal(batchRes.status, 200);
        assert.equal(batchRes.headers.get("X-Cue-Cache"), "PARTIAL");
        assert.equal(batchRes.json.results.length, 2);
        assert.equal(batchRes.json.results[0].cached, true);
        assert.equal(batchRes.json.results[1].cached, false);
        assert.equal(batchRes.json.results[1].tv_results[0].id, 1001);
        assert.equal(mock.counts.get("/find/tt1234567"), 1);
        assert.equal(mock.counts.get("/find/81189"), 1);

        await sleep(250);
        const batchCached = await getJson("/api/resolve?ids=imdb:tt1234567,tvdb:81189");
        assert.equal(batchCached.status, 200);
        assert.equal(batchCached.headers.get("X-Cue-Cache"), "HIT-ALL");
        assert.equal(mock.counts.get("/find/81189"), 1);
      }

      // 3. Serve stale on TMDB upstream error after fresh TTL expires (CACHE_TTL_OVERRIDE_SECS=2).
      await sleep(2_300);
      mock.faults.set("/tv/1001", {
        status: 503,
        body: JSON.stringify({ status_message: "Service Unavailable" }),
      });
      {
        const stale = await getJson("/api/title/tv/1001");
        assert.equal(stale.status, 200);
        assert.equal(stale.headers.get("X-Cue-Cache"), "STALE");
        assert.equal(stale.json.id, 1001);
        assert.equal(stale.json.name, "Harbor Light");
      }
      mock.faults.delete("/tv/1001");

      // 4. Input validation & uniform { code, message } errors.
      const invalidCases = [
        { path: "/api/search", status: 400, code: "missing_query" },
        {
          path: `/api/search?q=${"a".repeat(101)}`,
          status: 400,
          code: "query_too_long",
        },
        {
          path: `/api/search?q=${"b".repeat(520)}`,
          status: 400,
          code: "request_too_large",
        },
        { path: "/api/title/book/1001", status: 400, code: "invalid_kind" },
        { path: "/api/title/tv/notanumber", status: 400, code: "invalid_id" },
        { path: "/api/title/tv/0", status: 400, code: "invalid_id" },
        {
          path: "/api/season/1001/abc",
          status: 400,
          code: "invalid_season",
        },
        {
          path: "/api/find/bogus/tt123",
          status: 400,
          code: "invalid_external_source",
        },
        {
          path: "/api/find/tvdb_id/0",
          status: 400,
          code: "invalid_external_id",
        },
        {
          path: "/api/resolve?ids=badtoken",
          status: 400,
          code: "invalid_batch_ids",
        },
        { path: "/api/unknown", status: 404, code: "not_found" },
      ];
      for (const tc of invalidCases) {
        const res = await getJson(tc.path);
        assert.equal(res.status, tc.status, `Expected ${tc.status} on ${tc.path}`);
        assertErrorShape(res.json, tc.code);
      }

      // Method not allowed
      {
        const resp = await fetch(`${worker1.baseUrl}/api/trending`, {
          method: "POST",
        });
        assert.equal(resp.status, 405);
        assertErrorShape(await resp.json(), "method_not_allowed");
      }

      // Uncached upstream 404, 500, and invalid JSON
      {
        const notFound = await getJson("/api/title/tv/999999");
        assert.equal(notFound.status, 404);
        assertErrorShape(notFound.json, "not_found");

        mock.faults.set("/tv/888888", {
          status: 500,
          body: JSON.stringify({ status_message: "Internal error" }),
        });
        const upstreamErr = await getJson("/api/title/tv/888888");
        assert.equal(upstreamErr.status, 502);
        assertErrorShape(upstreamErr.json, "upstream_error");

        mock.faults.set("/movie/777777", {
          status: 200,
          body: "{not-valid-json",
        });
        const badJson = await getJson("/api/title/movie/777777");
        assert.equal(badJson.status, 502);
        assertErrorShape(badJson.json, "upstream_invalid_json");
      }

      // 5. CORS origin checks
      {
        const preflightOk = await fetch(`${worker1.baseUrl}/api/trending`, {
          method: "OPTIONS",
          headers: { Origin: ALLOWED_ORIGIN },
        });
        assert.equal(preflightOk.status, 204);
        assert.equal(
          preflightOk.headers.get("Access-Control-Allow-Origin"),
          ALLOWED_ORIGIN,
        );

        const preflightBad = await fetch(`${worker1.baseUrl}/api/trending`, {
          method: "OPTIONS",
          headers: { Origin: DISALLOWED_ORIGIN },
        });
        assert.equal(preflightBad.status, 403);
        assert.equal(
          preflightBad.headers.get("Access-Control-Allow-Origin"),
          null,
        );
        assertErrorShape(await preflightBad.json(), "origin_not_allowed");

        const getOk = await getJson("/api/health", { Origin: ALLOWED_ORIGIN });
        assert.equal(
          getOk.headers.get("Access-Control-Allow-Origin"),
          ALLOWED_ORIGIN,
        );

        const getBad = await getJson("/api/health", {
          Origin: DISALLOWED_ORIGIN,
        });
        assert.equal(getBad.headers.get("Access-Control-Allow-Origin"), null);
      }

      // 6. Flood protection test: 35 req/min cap for a single client IP
      {
        const floodIp = "203.0.113.99";
        let hitRateLimit = false;
        for (let i = 0; i < 40; i++) {
          const res = await getJson("/api/health", {
            "CF-Connecting-IP": floodIp,
          });
          if (res.status === 429) {
            assertErrorShape(res.json, "rate_limited");
            assert.ok(res.headers.get("Retry-After"));
            hitRateLimit = true;
            break;
          }
          assert.equal(res.status, 200);
        }
        assert.ok(hitRateLimit, "Expected flood test to trigger 429 rate_limited");
      }
    } finally {
      await worker1.stop();
    }

    // Pass 2: CACHE_ONLY kill switch blocks uncached TMDB fetches completely.
    const callsBeforeKillSwitch = mock.totalCalls();
    const persist2 = path.join(tempRoot, "persist-2");
    const worker2 = await startWranglerDev({
      mockPort: mock.port,
      persistDir: persist2,
      extraVars: {
        CACHE_ONLY: "true",
      },
    });

    try {
      const resp = await fetch(`${worker2.baseUrl}/api/trending`);
      assert.equal(resp.status, 503);
      assertErrorShape(await resp.json(), "cache_only");
      assert.equal(
        mock.totalCalls(),
        callsBeforeKillSwitch,
        "CACHE_ONLY=true must not call TMDB",
      );
    } finally {
      await worker2.stop();
    }

    // Pass 3: Account-free E2EE sync endpoints with local D1 + raw persistence inspection.
    const persist3 = path.join(tempRoot, "persist-3");
    const syncConfigPath = path.join(tempRoot, "wrangler.sync.toml");
    const shimPath = path.join(API_CRATE_DIR, "build/worker/shim.mjs").replaceAll("\\", "/");
    fs.writeFileSync(
      syncConfigPath,
      [
        'name = "cue-api"',
        `main = "${shimPath}"`,
        'compatibility_date = "2026-11-27"',
        "",
        "[[d1_databases]]",
        'binding = "SYNC_DB"',
        'database_name = "cue-sync-e2e"',
        'database_id = "00000000-0000-0000-0000-000000000001"',
        "",
      ].join("\n"),
      "utf8",
    );

    const worker3 = await startWranglerDev({
      mockPort: mock.port,
      persistDir: persist3,
      configPath: syncConfigPath,
    });

    try {
      const apiJson = async (urlPath, method, body, bearer) => {
        const headers = { Origin: ALLOWED_ORIGIN };
        if (body !== undefined) headers["Content-Type"] = "application/json";
        if (bearer) headers.Authorization = `Bearer ${bearer}`;
        const resp = await fetch(`${worker3.baseUrl}${urlPath}`, {
          method,
          headers,
          body: body !== undefined ? JSON.stringify(body) : undefined,
        });
        return { status: resp.status, json: await resp.json() };
      };

      const syncId = "grp_0123456789abcdef";
      const authA = "dev_aaaa.tok_aaaaaaaaaaaaaaaaaaaa";
      const authB = "dev_bbbb.tok_bbbbbbbbbbbbbbbbbbbb";

      const created = await apiJson("/api/sync/group", "POST", {
        sync_id: syncId,
        device_id: "dev_aaaa",
        device_token: "tok_aaaaaaaaaaaaaaaaaaaa",
      });
      assert.equal(created.status, 201);

      const opaqueBlob = Buffer.alloc(64, 0xab).toString("base64");
      const pushed = await apiJson(
        "/api/sync/push",
        "POST",
        {
          records: [
            {
              record_id: "tracked:tv:95396",
              updated_at_ms: 1750000000000,
              device_id: "dev_aaaa",
              deleted: false,
              nonce_blob_b64: opaqueBlob,
            },
          ],
        },
        authA,
      );
      assert.equal(pushed.status, 200);
      assert.equal(pushed.json.accepted, 1);
      assert.equal(pushed.json.next_seq, 1);

      const oversizedBlob = Buffer.alloc(16 * 1024 + 1, 0xcd).toString("base64");
      const tooLarge = await apiJson(
        "/api/sync/push",
        "POST",
        {
          records: [
            {
              record_id: "tracked:tv:999",
              updated_at_ms: 1750000000100,
              device_id: "dev_aaaa",
              deleted: false,
              nonce_blob_b64: oversizedBlob,
            },
          ],
        },
        authA,
      );
      assert.equal(tooLarge.status, 413);
      assertErrorShape(tooLarge.json, "payload_too_large");

      const grant = await apiJson(
        "/api/sync/pair/grant",
        "POST",
        { grant_id: "grant_1", bootstrap_token: "boot_tok_1" },
        authA,
      );
      assert.equal(grant.status, 201);

      const paired = await apiJson("/api/sync/pair/complete", "POST", {
        sync_id: syncId,
        grant_id: "grant_1",
        bootstrap_token: "boot_tok_1",
        device_id: "dev_bbbb",
        device_token: "tok_bbbbbbbbbbbbbbbbbbbb",
      });
      assert.equal(paired.status, 201);

      // Reusing single-use pairing grant must fail cleanly.
      const reuse = await apiJson("/api/sync/pair/complete", "POST", {
        sync_id: syncId,
        grant_id: "grant_1",
        bootstrap_token: "boot_tok_1",
        device_id: "dev_cccc",
        device_token: "tok_cccccccccccccccccccc",
      });
      assert.equal(reuse.status, 410);
      assertErrorShape(reuse.json, "pairing_expired");

      const pulled = await apiJson("/api/sync/pull?since=0&limit=200", "GET", undefined, authB);
      assert.equal(pulled.status, 200);
      assert.equal(pulled.json.records.length, 1);
      assert.equal(pulled.json.records[0].nonce_blob_b64, opaqueBlob);

      // Inspect raw persisted SQLite D1 files on disk: opaque ciphertext is stored, zero tokens or plaintext.
      const collectStrings = (dir) => {
        let chunks = [];
        for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
          const full = path.join(dir, entry.name);
          if (entry.isDirectory()) chunks = chunks.concat(collectStrings(full));
          else chunks.push(fs.readFileSync(full));
        }
        return chunks;
      };
      const allDbBuf = Buffer.concat(collectStrings(persist3));
      assert.ok(allDbBuf.includes("tracked:tv:95396"), "Expected synced record row in local D1 store");
      assert.ok(!allDbBuf.includes("tok_aaaaaaaaaaaaaaaaaaaa"), "Raw bearer token must never be stored in D1");

      const devices = await apiJson("/api/sync/devices", "GET", undefined, authA);
      assert.equal(devices.status, 200);
      assert.equal(devices.json.devices.length, 2);

      const revoked = await apiJson(
        "/api/sync/devices/revoke",
        "POST",
        { device_id: "dev_bbbb" },
        authA,
      );
      assert.equal(revoked.status, 200);

      const pulledAfterRevoke = await apiJson("/api/sync/pull?since=0", "GET", undefined, authB);
      assert.equal(pulledAfterRevoke.status, 401);
      assertErrorShape(pulledAfterRevoke.json, "unauthorized");

      const deleted = await apiJson("/api/sync/group", "DELETE", undefined, authA);
      assert.equal(deleted.status, 200);

      const afterDelete = await apiJson("/api/sync/pull?since=0", "GET", undefined, authA);
      assert.equal(afterDelete.status, 401);
    } finally {
      await worker3.stop();
    }

    console.log("All cue-api wrangler dev E2E tests passed.");
  } finally {
    await mock.close();
    fs.rmSync(tempRoot, { recursive: true, force: true });
  }
}

runSuite()
  .then(() => {
    process.exit(0);
  })
  .catch((err) => {
    console.error(err);
    process.exit(1);
  });
