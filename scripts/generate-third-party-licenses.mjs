import { execSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import process from "node:process";

const ROOT = process.cwd();
const OUT_FILE = path.join(ROOT, "THIRD_PARTY_LICENSES");

const ALLOWED_LICENSES = new Set([
  "MIT",
  "Apache-2.0",
  "Apache-2.0 WITH LLVM-exception",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "BSL-1.0",
  "CC0-1.0",
  "CDLA-Permissive-2.0",
  "ISC",
  "MIT-0",
  "Unicode-3.0",
  "Unlicense",
  "0BSD",
  "Zlib",
]);

function readText(relPath) {
  return fs.readFileSync(path.join(ROOT, relPath), "utf8").trimEnd();
}

function loadCargoMetadata() {
  try {
    return JSON.parse(
      execSync("cargo metadata --offline --format-version 1", {
        cwd: ROOT,
        encoding: "utf8",
        maxBuffer: 64 * 1024 * 1024,
      }),
    );
  } catch {
    return JSON.parse(
      execSync("cargo metadata --format-version 1", {
        cwd: ROOT,
        encoding: "utf8",
        maxBuffer: 64 * 1024 * 1024,
      }),
    );
  }
}

function normalizeLicenseTokens(expr) {
  return expr
    .split(/\s+OR\s+|\s+AND\s+|\/|[()]/i)
    .map((s) => s.trim())
    .filter(Boolean);
}

function isAllowedExpression(expr) {
  if (!expr) {
    return false;
  }
  const tokens = normalizeLicenseTokens(expr);
  return tokens.length > 0 && tokens.some((token) => ALLOWED_LICENSES.has(token));
}

function main() {
  const metadata = loadCargoMetadata();
  const seen = new Set();
  const crates = [];
  const licenseCounts = new Map();
  const flagged = [];

  for (const pkg of metadata.packages) {
    if (!pkg.source) {
      continue;
    }
    const key = `${pkg.name}@${pkg.version}`;
    if (seen.has(key)) {
      continue;
    }
    seen.add(key);

    const license = (pkg.license || "NONE").trim();
    crates.push({
      name: pkg.name,
      version: pkg.version,
      license,
      repository: pkg.repository || "",
    });
    licenseCounts.set(license, (licenseCounts.get(license) || 0) + 1);
    if (!isAllowedExpression(license)) {
      flagged.push(`${key}: ${license}`);
    }
  }

  crates.sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));
  const sortedCounts = Array.from(licenseCounts.entries()).sort(
    (a, b) => b[1] - a[1] || a[0].localeCompare(b[0]),
  );

  const cueLicense = readText("LICENSE");
  const oflBricolage = readText("assets/fonts/OFL-Bricolage-Grotesque.txt");
  const oflAtkinson = readText("assets/fonts/OFL-Atkinson-Hyperlegible-Next.txt");

  const lines = [
    "THIRD-PARTY LICENSES AND ATTRIBUTIONS",
    "=====================================",
    "",
    "This file lists the license for Cue, third-party data and brand attributions,",
    "self-hosted font licenses, and all resolved external Rust crate dependencies",
    "reported by `cargo metadata`.",
    "",
    "Regenerate with: node scripts/generate-third-party-licenses.mjs",
    "",
    "------------------------------------------------------------------------",
    "1. Cue License",
    "------------------------------------------------------------------------",
    "",
    cueLicense,
    "",
    "------------------------------------------------------------------------",
    "2. Data & Brand Attributions",
    "------------------------------------------------------------------------",
    "",
    "- The Movie Database (TMDB): https://www.themoviedb.org/",
    "  Asset: assets/tmdb-logo.svg and crates/cue-app/assets/tmdb-logo.svg",
    '  Notice: "This product uses TMDB and the TMDB APIs but is not endorsed,',
    '           certified, or otherwise approved by TMDB."',
    "  Terms: https://www.themoviedb.org/api-terms-of-use",
    "",
    "- JustWatch: https://www.justwatch.com/",
    "  Streaming and purchase watch provider data is sourced from JustWatch",
    "  via the TMDB API and attributed in both title detail pages and /about.",
    "",
    "- OMDb API: https://www.omdbapi.com/",
    "  Optional IMDb ratings are fetched via the OMDb API and attributed in /about.",
    "",
    "------------------------------------------------------------------------",
    "3. Self-Hosted Fonts (SIL Open Font License 1.1)",
    "------------------------------------------------------------------------",
    "",
    "Bundled in crates/cue-app/assets/fonts/:",
    "- Bricolage Grotesque (600, 700)",
    "- Atkinson Hyperlegible Next (400, 600, 700)",
    "",
    "--- OFL-Bricolage-Grotesque.txt ---",
    "",
    oflBricolage,
    "",
    "--- OFL-Atkinson-Hyperlegible-Next.txt ---",
    "",
    oflAtkinson,
    "",
    "------------------------------------------------------------------------",
    `4. Third-Party Rust Crates (${crates.length} resolved packages)`,
    "------------------------------------------------------------------------",
    "",
    "License expression summary:",
    ...sortedCounts.map(([lic, count]) => `- ${lic}: ${count}`),
    "",
    "Packages:",
    ...crates.map((c) => {
      const repo = c.repository ? ` (${c.repository})` : "";
      return `- ${c.name} ${c.version} — ${c.license}${repo}`;
    }),
    "",
  ];

  fs.writeFileSync(OUT_FILE, `${lines.join("\n")}\n`, "utf8");
  console.log(`Wrote ${crates.length} crates to ${OUT_FILE}`);
  if (flagged.length > 0) {
    console.error("Flagged license expressions:");
    for (const item of flagged) {
      console.error(`  - ${item}`);
    }
    process.exit(1);
  }
}

main();
