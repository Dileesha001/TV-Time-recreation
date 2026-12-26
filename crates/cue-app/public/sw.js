const CACHE_VERSION = "cue-v1";
const SHELL_CACHE = `${CACHE_VERSION}-shell`;
const API_CACHE = `${CACHE_VERSION}-api`;
const IMG_CACHE = `${CACHE_VERSION}-images`;
const API_ORIGIN = "https://cue-api.cue-api.workers.dev";
const IMG_ORIGIN = "https://image.tmdb.org";
const MAX_CACHED_IMAGES = 250;

const CORE_SHELL_URLS = [
  "/",
  "/index.html",
  "/manifest.webmanifest",
  "/pwa.js",
  "/favicon.svg",
  "/icons/icon-192.png",
  "/icons/icon-512.png",
  "/icons/apple-touch-icon.png",
];

function extractHtmlAssetUrls(html) {
  const urls = new Set();
  const attrRe = /(?:src|href)=["']([^"']*\/assets\/[^"']+)["']/gi;
  let match;
  while ((match = attrRe.exec(html)) !== null) {
    let raw = match[1];
    if (raw.startsWith("/./")) {
      raw = "/" + raw.slice(3);
    }
    if (raw.startsWith("/")) {
      urls.add(raw);
    }
  }
  return Array.from(urls);
}

async function precacheShell() {
  const cache = await caches.open(SHELL_CACHE);
  const toCache = new Set(CORE_SHELL_URLS);

  try {
    const manifestResp = await fetch("/shell-assets.json", { cache: "no-store" });
    if (manifestResp.ok) {
      const data = await manifestResp.json();
      if (Array.isArray(data.assets)) {
        for (const assetUrl of data.assets) {
          if (typeof assetUrl === "string" && assetUrl.startsWith("/")) {
            toCache.add(assetUrl);
          }
        }
      }
    }
  } catch {
    // Optional generated manifest may not exist in dev server runs.
  }

  try {
    const indexResp = await fetch("/index.html", { cache: "no-store" });
    if (indexResp.ok) {
      const html = await indexResp.text();
      for (const assetUrl of extractHtmlAssetUrls(html)) {
        toCache.add(assetUrl);
      }
    }
  } catch {
    // Core shell URLs will still be precached.
  }

  await Promise.all(
    Array.from(toCache).map(async (url) => {
      try {
        await cache.add(new Request(url, { cache: "reload" }));
      } catch {
        // Ignore individual misses so offline install remains resilient.
      }
    })
  );
}

async function trimImageCache(cache) {
  const keys = await cache.keys();
  if (keys.length <= MAX_CACHED_IMAGES) {
    return;
  }
  const excess = keys.length - MAX_CACHED_IMAGES;
  for (let i = 0; i < excess; i += 1) {
    await cache.delete(keys[i]);
  }
}

async function handleNavigation(request) {
  const shellCache = await caches.open(SHELL_CACHE);
  try {
    const networkResp = await fetch(request);
    if (networkResp && networkResp.ok && new URL(request.url).pathname === "/") {
      shellCache.put("/index.html", networkResp.clone()).catch(() => {});
    }
    return networkResp;
  } catch {
    const cachedIndex = await shellCache.match("/index.html");
    if (cachedIndex) {
      return cachedIndex;
    }
    const cachedRoot = await shellCache.match("/");
    if (cachedRoot) {
      return cachedRoot;
    }
    return new Response("Cue is offline and no cached shell is available yet.", {
      status: 503,
      headers: { "Content-Type": "text/plain; charset=utf-8" },
    });
  }
}

async function handleShellAsset(request) {
  const cache = await caches.open(SHELL_CACHE);
  const url = new URL(request.url);
  const normalizedPath = url.pathname.replace(/^\/\.\//, "/");
  const cached = (await cache.match(request)) || (await cache.match(normalizedPath));
  if (cached) {
    return cached;
  }
  try {
    const resp = await fetch(request);
    if (resp && resp.ok) {
      cache.put(normalizedPath, resp.clone()).catch(() => {});
    }
    return resp;
  } catch {
    return Response.error();
  }
}

async function handleApiRequest(request, event) {
  const cache = await caches.open(API_CACHE);
  const cached = await cache.match(request);

  const networkPromise = fetch(request)
    .then((resp) => {
      if (resp && resp.ok) {
        cache.put(request, resp.clone()).catch(() => {});
      }
      return resp;
    })
    .catch(() => null);

  if (cached) {
    event.waitUntil(networkPromise);
    return cached;
  }

  const networkResp = await networkPromise;
  if (networkResp) {
    return networkResp;
  }

  return new Response(
    JSON.stringify({
      code: "offline",
      message: "You’re offline. Your list is available; reconnect to search or load new episodes.",
    }),
    {
      status: 503,
      headers: { "Content-Type": "application/json; charset=utf-8" },
    }
  );
}

async function handleImageRequest(request) {
  const cache = await caches.open(IMG_CACHE);
  const cached = await cache.match(request);
  if (cached) {
    return cached;
  }
  try {
    const resp = await fetch(request);
    if (resp && (resp.ok || resp.type === "opaque")) {
      cache
        .put(request, resp.clone())
        .then(() => trimImageCache(cache))
        .catch(() => {});
    }
    return resp;
  } catch {
    return Response.error();
  }
}

self.addEventListener("install", (event) => {
  event.waitUntil(precacheShell());
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    (async () => {
      const names = await caches.keys();
      await Promise.all(
        names
          .filter((name) => !name.startsWith(`${CACHE_VERSION}-`))
          .map((name) => caches.delete(name))
      );
      await self.clients.claim();
    })()
  );
});

self.addEventListener("message", (event) => {
  if (event.data && event.data.type === "SKIP_WAITING") {
    self.skipWaiting();
  }
});

self.addEventListener("fetch", (event) => {
  const { request } = event;
  if (request.method !== "GET") {
    return;
  }

  const url = new URL(request.url);

  if (request.mode === "navigate") {
    event.respondWith(handleNavigation(request));
    return;
  }

  if (url.origin === self.location.origin) {
    if (
      url.pathname.startsWith("/assets/") ||
      url.pathname.startsWith("/./assets/") ||
      url.pathname.startsWith("/icons/") ||
      url.pathname === "/manifest.webmanifest" ||
      url.pathname === "/pwa.js" ||
      url.pathname === "/favicon.svg" ||
      url.pathname === "/shell-assets.json"
    ) {
      event.respondWith(handleShellAsset(request));
    }
    return;
  }

  if (
    url.origin === API_ORIGIN &&
    url.pathname.startsWith("/api/") &&
    !url.pathname.startsWith("/api/sync/")
  ) {
    event.respondWith(handleApiRequest(request, event));
    return;
  }

  if (url.origin === IMG_ORIGIN) {
    event.respondWith(handleImageRequest(request));
  }
});
