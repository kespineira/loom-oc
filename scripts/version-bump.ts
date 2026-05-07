/**
 * Atomically bumps the project version across all three sources of truth:
 *
 *   - package.json
 *   - src-tauri/Cargo.toml           (top-level [package] version only)
 *   - src-tauri/tauri.conf.json
 *
 * Usage: pnpm version:bump <version>
 *
 * Does NOT commit, tag, or push — that stays a manual step so the maintainer
 * can review the diff before a release tag triggers the Release workflow.
 *
 * Files are edited via targeted regex replacement (not JSON round-trip) so
 * unrelated formatting (e.g. one-line arrays in tauri.conf.json) is preserved.
 */
import { readFile, writeFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "..");

const packageJsonPath = resolve(repoRoot, "package.json");
const cargoTomlPath = resolve(repoRoot, "src-tauri/Cargo.toml");
const tauriConfPath = resolve(repoRoot, "src-tauri/tauri.conf.json");

const SEMVER_RE = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/;

const arg = process.argv[2];
if (!arg) {
  console.error("usage: pnpm version:bump <version>");
  process.exit(1);
}
const next = arg.startsWith("v") ? arg.slice(1) : arg;
if (!SEMVER_RE.test(next)) {
  console.error(`[version] invalid semver: ${arg}`);
  process.exit(1);
}

// Top-level "version": "..." entry — anchored to the start of a line at the
// 2-space indent both JSON files use, so nested package versions are skipped.
const JSON_VERSION_RE = /^( {2}"version":\s*")([^"]+)(")/m;
// Top-level [package] version line in Cargo.toml. Using ^ in multiline mode
// avoids matching `version = "X"` inside dependency tables.
const CARGO_VERSION_RE = /^(version\s*=\s*")([^"]+)(")/m;

async function bumpJsonVersion(path: string, label: string): Promise<string> {
  const raw = await readFile(path, "utf8");
  const match = raw.match(JSON_VERSION_RE);
  if (!match) {
    throw new Error(`${label}: top-level "version" not found`);
  }
  const prev = match[2];
  await writeFile(path, raw.replace(JSON_VERSION_RE, `$1${next}$3`));
  return prev;
}

async function bumpCargoVersion(): Promise<string> {
  const raw = await readFile(cargoTomlPath, "utf8");
  const match = raw.match(CARGO_VERSION_RE);
  if (!match) {
    throw new Error(`Cargo.toml: top-level package.version not found`);
  }
  const prev = match[2];
  await writeFile(cargoTomlPath, raw.replace(CARGO_VERSION_RE, `$1${next}$3`));
  return prev;
}

const [pkgPrev, tauriPrev, cargoPrev] = await Promise.all([
  bumpJsonVersion(packageJsonPath, "package.json"),
  bumpJsonVersion(tauriConfPath, "src-tauri/tauri.conf.json"),
  bumpCargoVersion(),
]);

console.log(`[version] bumped to ${next}`);
console.log(`  package.json:                ${pkgPrev} -> ${next}`);
console.log(`  src-tauri/tauri.conf.json:   ${tauriPrev} -> ${next}`);
console.log(`  src-tauri/Cargo.toml:        ${cargoPrev} -> ${next}`);
console.log(`\nNext: review the diff, commit, then \`git tag v${next} && git push origin main v${next}\`.`);
