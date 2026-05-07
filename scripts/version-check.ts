/**
 * Verifies that the project version is consistent across:
 *
 *   - package.json
 *   - src-tauri/Cargo.toml          (top-level [package] version)
 *   - src-tauri/tauri.conf.json
 *
 * Exits non-zero on mismatch. Wired into CI to catch drift before tagging
 * a release, since git tags trigger the Release workflow and any of these
 * three files being out of sync produces a broken installer.
 */
import { readFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "..");

const packageJsonPath = resolve(repoRoot, "package.json");
const cargoTomlPath = resolve(repoRoot, "src-tauri/Cargo.toml");
const tauriConfPath = resolve(repoRoot, "src-tauri/tauri.conf.json");

async function readPackageVersion(): Promise<string> {
  const raw = await readFile(packageJsonPath, "utf8");
  const parsed = JSON.parse(raw) as { version?: unknown };
  if (typeof parsed.version !== "string") {
    throw new Error(`package.json: missing string "version"`);
  }
  return parsed.version;
}

async function readTauriConfVersion(): Promise<string> {
  const raw = await readFile(tauriConfPath, "utf8");
  const parsed = JSON.parse(raw) as { version?: unknown };
  if (typeof parsed.version !== "string") {
    throw new Error(`tauri.conf.json: missing string "version"`);
  }
  return parsed.version;
}

async function readCargoVersion(): Promise<string> {
  const raw = await readFile(cargoTomlPath, "utf8");
  const match = raw.match(/^version\s*=\s*"([^"]+)"\s*$/m);
  if (!match) {
    throw new Error(`Cargo.toml: top-level package.version not found`);
  }
  return match[1];
}

const [pkg, tauri, cargo] = await Promise.all([readPackageVersion(), readTauriConfVersion(), readCargoVersion()]);

const versions = { "package.json": pkg, "src-tauri/tauri.conf.json": tauri, "src-tauri/Cargo.toml": cargo };
const unique = new Set(Object.values(versions));

if (unique.size === 1) {
  console.log(`[version] ok — ${pkg}`);
  process.exit(0);
}

console.error("[version] mismatch:");
for (const [file, v] of Object.entries(versions)) {
  console.error(`  ${file}: ${v}`);
}
console.error(`Run \`pnpm version:bump <version>\` to align all three.`);
process.exit(1);
