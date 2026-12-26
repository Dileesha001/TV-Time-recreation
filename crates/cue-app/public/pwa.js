(() => {
  "use strict";

  const DB_NAME = "cue-db";
  let deferredInstallPrompt = null;
  let updateReady = false;
  let swRegistration = null;
  let crashShown = false;

  function emitPwaChange() {
    window.dispatchEvent(new CustomEvent("cue-pwa-change"));
  }

  function isStandaloneMode() {
    try {
      return (
        window.matchMedia("(display-mode: standalone)").matches ||
        Boolean(window.navigator.standalone)
      );
    } catch {
      return false;
    }
  }

  function isIosBrowser() {
    const ua = window.navigator.userAgent || "";
    const touchMac =
      /Macintosh/i.test(ua) && Number(window.navigator.maxTouchPoints || 0) > 1;
    return /iPhone|iPad|iPod/i.test(ua) || touchMac;
  }

  function canPromptInstall() {
    return !isStandaloneMode() && deferredInstallPrompt !== null;
  }

  function shouldShowIosInstallHint() {
    return !isStandaloneMode() && deferredInstallPrompt === null && isIosBrowser();
  }

  async function triggerInstallPrompt() {
    if (!deferredInstallPrompt) {
      return false;
    }
    const promptEvent = deferredInstallPrompt;
    deferredInstallPrompt = null;
    try {
      await promptEvent.prompt();
      await promptEvent.userChoice;
    } catch {
      // Prompt dismissed or failed cleanly.
    }
    emitPwaChange();
    return true;
  }

  function applyServiceWorkerUpdate() {
    if (swRegistration && swRegistration.waiting) {
      swRegistration.waiting.postMessage({ type: "SKIP_WAITING" });
      return true;
    }
    window.location.reload();
    return true;
  }

  function openCueDb() {
    return new Promise((resolve, reject) => {
      if (!("indexedDB" in window)) {
        reject(new Error("IndexedDB unavailable"));
        return;
      }
      const req = window.indexedDB.open(DB_NAME);
      req.onerror = () => reject(req.error || new Error("Could not open Cue database"));
      req.onsuccess = () => resolve(req.result);
    });
  }

  function readAllFromStore(db, storeName) {
    return new Promise((resolve) => {
      if (!db.objectStoreNames.contains(storeName)) {
        resolve([]);
        return;
      }
      const tx = db.transaction(storeName, "readonly");
      const store = tx.objectStore(storeName);
      const req = store.getAll();
      req.onerror = () => resolve([]);
      req.onsuccess = () => {
        const items = Array.isArray(req.result) ? req.result : [];
        const parsed = [];
        for (const item of items) {
          if (typeof item === "string") {
            try {
              parsed.push(JSON.parse(item));
            } catch {
              // Skip unreadable entry rather than losing rest of export.
            }
          } else if (item && typeof item === "object") {
            parsed.push(item);
          }
        }
        resolve(parsed);
      };
    });
  }

  function readSettingRecord(db) {
    return new Promise((resolve) => {
      if (!db.objectStoreNames.contains("settings")) {
        resolve(undefined);
        return;
      }
      const tx = db.transaction("settings", "readonly");
      const store = tx.objectStore("settings");
      const req = store.get("current");
      req.onerror = () => resolve(undefined);
      req.onsuccess = () => {
        const raw = req.result;
        if (typeof raw === "string") {
          try {
            resolve(JSON.parse(raw));
          } catch {
            resolve(undefined);
          }
        } else if (raw && typeof raw === "object") {
          resolve(raw);
        } else {
          resolve(undefined);
        }
      };
    });
  }

  async function exportFromIndexedDb() {
    const db = await openCueDb();
    try {
      const [
        titles,
        episodes,
        trackedTitles,
        watchedEpisodes,
        episodeFeedback,
        seasonFeedback,
        customLists,
        settings,
      ] = await Promise.all([
        readAllFromStore(db, "titles"),
        readAllFromStore(db, "episodes"),
        readAllFromStore(db, "tracked_titles"),
        readAllFromStore(db, "watched_episodes"),
        readAllFromStore(db, "episode_feedback"),
        readAllFromStore(db, "season_feedback"),
        readAllFromStore(db, "custom_lists"),
        readSettingRecord(db),
      ]);

      const now = new Date();
      const payload = {
        format: "cue-export",
        version: 1,
        exported_at: now.toISOString(),
        titles,
        episodes,
        tracked_titles: trackedTitles,
        watched_episodes: watchedEpisodes,
        episode_feedback: episodeFeedback,
        season_feedback: seasonFeedback,
        custom_lists: customLists,
        settings: settings || {
          theme: "system",
          region: "US",
          quiet_mode: false,
          units: "minutes",
        },
      };

      const json = JSON.stringify(payload, null, 2);
      const day = now.toISOString().slice(0, 10);
      const filename = `cue-backup-${day}.json`;
      const blob = new Blob([json], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = filename;
      document.body.appendChild(link);
      link.click();
      document.body.removeChild(link);
      window.setTimeout(() => URL.revokeObjectURL(url), 1500);
      return filename;
    } finally {
      db.close();
    }
  }

  function resolveLightTheme() {
    const attr = document.documentElement.dataset.theme;
    if (attr === "light") {
      return true;
    }
    if (attr === "dark") {
      return false;
    }
    return window.matchMedia && window.matchMedia("(prefers-color-scheme: light)").matches;
  }

  function showCrashOverlay(detail) {
    if (crashShown) {
      return;
    }
    crashShown = true;

    const light = resolveLightTheme();
    const bg = light ? "#F3F6F9" : "#13273D";
    const surface = light ? "#FFFFFF" : "#1D3A57";
    const text = light ? "#13273D" : "#E8EEF4";
    const muted = light ? "#455C73" : "#9CB3CA";
    const accent = light ? "#8A5200" : "#FFB224";
    const accentInk = light ? "#FFFFFF" : "#13273D";
    const border = light ? "rgba(19, 39, 61, 0.2)" : "rgba(143, 166, 189, 0.28)";

    const host = document.createElement("div");
    host.id = "cue-crash-overlay";
    host.setAttribute("role", "alertdialog");
    host.setAttribute("aria-modal", "true");
    host.setAttribute("aria-labelledby", "cue-crash-heading");
    host.style.cssText = [
      "position:fixed",
      "inset:0",
      `background:${bg}`,
      `color:${text}`,
      "z-index:99999",
      "display:flex",
      "align-items:center",
      "justify-content:center",
      "padding:24px",
      "font-family:system-ui,-apple-system,sans-serif",
    ].join(";");

    const card = document.createElement("div");
    card.style.cssText = [
      "max-width:460px",
      "width:100%",
      `background:${surface}`,
      `border:1px solid ${border}`,
      "border-radius:12px",
      "padding:24px",
      "box-sizing:border-box",
    ].join(";");

    const heading = document.createElement("h1");
    heading.id = "cue-crash-heading";
    heading.textContent = "Something went wrong. Your list is safe.";
    heading.style.cssText = "margin:0 0 10px;font-size:1.35rem;line-height:1.25;";

    const desc = document.createElement("p");
    desc.textContent =
      "Your watch list and history are stored on this device. Export a JSON backup now or reload Cue.";
    desc.style.cssText = `margin:0 0 16px;font-size:0.95rem;line-height:1.5;color:${muted};`;

    const status = document.createElement("p");
    status.setAttribute("role", "status");
    status.style.cssText = `margin:0 0 14px;font-size:0.875rem;color:${muted};`;
    if (detail) {
      status.textContent = String(detail).slice(0, 220);
    }

    const actions = document.createElement("div");
    actions.style.cssText = "display:flex;gap:10px;flex-wrap:wrap;";

    const exportBtn = document.createElement("button");
    exportBtn.type = "button";
    exportBtn.textContent = "Export JSON";
    exportBtn.style.cssText = [
      "min-height:44px",
      "padding:8px 16px",
      "border-radius:8px",
      "border:none",
      `background:${accent}`,
      `color:${accentInk}`,
      "font-weight:700",
      "font-size:0.95rem",
      "cursor:pointer",
    ].join(";");
    exportBtn.addEventListener("click", async () => {
      try {
        const filename = await exportFromIndexedDb();
        status.textContent = `Saved ${filename}.`;
      } catch (err) {
        status.textContent = `Couldn’t export JSON (${err && err.message ? err.message : "storage error"}).`;
      }
    });

    const reloadBtn = document.createElement("button");
    reloadBtn.type = "button";
    reloadBtn.textContent = "Reload";
    reloadBtn.style.cssText = [
      "min-height:44px",
      "padding:8px 16px",
      "border-radius:8px",
      `border:1px solid ${border}`,
      "background:transparent",
      `color:${text}`,
      "font-weight:600",
      "font-size:0.95rem",
      "cursor:pointer",
    ].join(";");
    reloadBtn.addEventListener("click", () => {
      window.location.reload();
    });

    actions.appendChild(exportBtn);
    actions.appendChild(reloadBtn);
    card.appendChild(heading);
    card.appendChild(desc);
    card.appendChild(status);
    card.appendChild(actions);
    host.appendChild(card);
    document.body.appendChild(host);
  }

  window.addEventListener("beforeinstallprompt", (event) => {
    event.preventDefault();
    deferredInstallPrompt = event;
    emitPwaChange();
  });

  window.addEventListener("appinstalled", () => {
    deferredInstallPrompt = null;
    emitPwaChange();
  });

  window.addEventListener("error", (event) => {
    const msg = event && event.message ? event.message : "";
    const err = event && event.error ? String(event.error) : "";
    const combined = `${msg} ${err}`;
    if (/RuntimeError|unreachable|panicked/i.test(combined)) {
      showCrashOverlay(combined);
    }
  });

  window.addEventListener("unhandledrejection", (event) => {
    const reason = event && event.reason ? String(event.reason) : "";
    if (/RuntimeError|unreachable|panicked/i.test(reason)) {
      showCrashOverlay(reason);
    }
  });

  if ("serviceWorker" in navigator) {
    window.addEventListener("load", () => {
      let reloading = false;
      navigator.serviceWorker.addEventListener("controllerchange", () => {
        if (!reloading) {
          reloading = true;
          window.location.reload();
        }
      });

      navigator.serviceWorker
        .register("/sw.js")
        .then((reg) => {
          swRegistration = reg;
          if (reg.waiting && navigator.serviceWorker.controller) {
            updateReady = true;
            emitPwaChange();
          }

          reg.addEventListener("updatefound", () => {
            const installing = reg.installing;
            if (!installing) {
              return;
            }
            installing.addEventListener("statechange", () => {
              if (
                installing.state === "installed" &&
                navigator.serviceWorker.controller
              ) {
                updateReady = true;
                emitPwaChange();
              }
            });
          });
        })
        .catch(() => {
          // Offline first-load or restricted context; app remains usable.
        });
    });
  }

  window.__cuePwa = {
    canInstall: canPromptInstall,
    isStandalone: isStandaloneMode,
    isIosHint: shouldShowIosInstallHint,
    promptInstall: triggerInstallPrompt,
    hasUpdate: () => updateReady,
    applyUpdate: applyServiceWorkerUpdate,
    exportFromIndexedDb,
    showCrashOverlay,
  };
})();
