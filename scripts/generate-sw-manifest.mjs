import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

const publicDir = path.resolve(
  process.argv[2] || "target/dx/cue-app/release/web/public"
);
const assetsDir = path.join(publicDir, "assets");
const outFile = path.join(publicDir, "shell-assets.json");
const swFile = path.join(publicDir, "sw.js");
const indexFile = path.join(publicDir, "index.html");

if (!fs.existsSync(publicDir)) {
  console.error(`Public build directory not found: ${publicDir}`);
  process.exit(1);
}

const assets = [];
const hasher = crypto.createHash("sha256");

if (fs.existsSync(assetsDir)) {
  for (const entry of fs.readdirSync(assetsDir, { withFileTypes: true })) {
    if (entry.isFile()) {
      assets.push(`/assets/${entry.name}`);
      hasher.update(entry.name);
      hasher.update(fs.readFileSync(path.join(assetsDir, entry.name)));
    }
  }
}

if (fs.existsSync(indexFile)) {
  hasher.update(fs.readFileSync(indexFile));
}

assets.sort();
fs.writeFileSync(outFile, JSON.stringify({ assets }, null, 2) + "\n", "utf8");
console.log(`Wrote ${assets.length} asset URLs to ${outFile}`);

if (fs.existsSync(swFile)) {
  const buildId = hasher.digest("hex").slice(0, 10);
  const swSrc = fs.readFileSync(swFile, "utf8");
  const stamped = swSrc.replace(
    /const CACHE_VERSION = "[^"]+";/,
    `const CACHE_VERSION = "cue-${buildId}";`
  );
  fs.writeFileSync(swFile, stamped, "utf8");
  console.log(`Stamped service worker cache version cue-${buildId} in ${swFile}`);
}
