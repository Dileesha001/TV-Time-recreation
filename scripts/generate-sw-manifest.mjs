import fs from "node:fs";
import path from "node:path";

const publicDir = path.resolve(
  process.argv[2] || "target/dx/cue-app/release/web/public"
);
const assetsDir = path.join(publicDir, "assets");
const outFile = path.join(publicDir, "shell-assets.json");

if (!fs.existsSync(publicDir)) {
  console.error(`Public build directory not found: ${publicDir}`);
  process.exit(1);
}

const assets = [];
if (fs.existsSync(assetsDir)) {
  for (const entry of fs.readdirSync(assetsDir, { withFileTypes: true })) {
    if (entry.isFile()) {
      assets.push(`/assets/${entry.name}`);
    }
  }
}

assets.sort();
fs.writeFileSync(outFile, JSON.stringify({ assets }, null, 2) + "\n", "utf8");
console.log(`Wrote ${assets.length} asset URLs to ${outFile}`);
