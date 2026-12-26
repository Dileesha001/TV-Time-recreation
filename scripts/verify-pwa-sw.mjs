import fs from "node:fs";
import path from "node:path";
import process from "node:process";

const ROOT = process.cwd();

function readText(relPath) {
  return fs.readFileSync(path.join(ROOT, relPath), "utf8");
}

function assert(condition, message) {
  if (!condition) {
    throw new Error(`PWA/SW verification failed: ${message}`);
  }
}

function main() {
  const sw = readText("crates/cue-app/public/sw.js");
  assert(
    sw.includes('!url.pathname.startsWith("/api/sync/")'),
    "sw.js must bypass caching for /api/sync/ routes",
  );
  assert(
    /async function handleShellAsset[\s\S]*?try\s*\{[\s\S]*?await fetch\(request\)[\s\S]*?\}\s*catch\s*\{\s*return Response\.error\(\);/.test(
      sw,
    ),
    "sw.js handleShellAsset must catch offline fetch errors and return Response.error()",
  );

  const pwa = readText("crates/cue-app/public/pwa.js");
  assert(
    pwa.includes("window.setTimeout(() => URL.revokeObjectURL(url), 1500)"),
    "pwa.js must defer URL.revokeObjectURL for Safari/iOS/Firefox downloads",
  );

  const html = readText("crates/cue-app/index.html");
  assert(
    html.includes("viewport-fit=cover"),
    "index.html viewport meta tag must include viewport-fit=cover",
  );
  assert(
    html.includes('name="apple-mobile-web-app-capable" content="yes"'),
    "index.html must include apple-mobile-web-app-capable",
  );
  assert(
    html.includes('name="mobile-web-app-capable" content="yes"'),
    "index.html must include mobile-web-app-capable",
  );

  const manifestRaw = readText("crates/cue-app/public/manifest.webmanifest");
  const manifest = JSON.parse(manifestRaw);
  assert(typeof manifest.name === "string" && manifest.name.length > 0, "manifest missing name");
  assert(
    typeof manifest.short_name === "string" && manifest.short_name.length > 0,
    "manifest missing short_name",
  );
  assert(manifest.display === "standalone", "manifest display should be standalone");
  assert(Array.isArray(manifest.icons), "manifest missing icons array");

  const requiredIcons = [
    ["192x192", "any"],
    ["512x512", "any"],
    ["192x192", "maskable"],
    ["512x512", "maskable"],
  ];
  for (const [sizes, purpose] of requiredIcons) {
    const icon = manifest.icons.find((i) => i.sizes === sizes && i.purpose === purpose);
    assert(icon, `manifest missing ${sizes} (${purpose}) icon`);
    const iconPath = path.join(ROOT, "crates/cue-app/public", icon.src.replace(/^\//, ""));
    assert(fs.existsSync(iconPath), `manifest icon file does not exist: ${icon.src}`);
  }

  console.log("PWA/SW verification passed (sw.js, pwa.js, index.html, manifest.webmanifest).");
}

main();
