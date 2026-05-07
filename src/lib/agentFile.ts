/**
 * Shared utilities for serializing/inspecting `.opencode/agent[s]/<name>.md`
 * files in the frontend. Used by the multi-file save flow and the diff
 * viewer to show what will be written before we actually call the backend.
 *
 * The backend (definitions.rs) is the source of truth for the bytes that
 * land on disk; this module is a best-effort approximation purely for
 * preview purposes — it MUST NOT be used to generate the final file
 * payload, since YAML round-trips through serde_yml on the backend.
 */

/** Escape a YAML scalar safely enough for preview rendering of strings
 *  that may contain colons, hashes, or other special characters. We
 *  conservatively prefer double-quoted scalars when in doubt. */
function dumpScalar(value: unknown): string {
  if (value === null || value === undefined) return "null";
  if (typeof value === "boolean") return value ? "true" : "false";
  if (typeof value === "number") return Number.isFinite(value) ? String(value) : "null";
  if (typeof value === "string") {
    // Prefer plain scalars only for clearly-safe strings; otherwise quote.
    if (/^[A-Za-z0-9_./-]+$/.test(value) && !/^(true|false|null|yes|no|on|off|~)$/i.test(value)) return value;
    return JSON.stringify(value);
  }
  return JSON.stringify(value);
}

function dumpYaml(value: unknown, indent = 0): string {
  const pad = "  ".repeat(indent);
  if (value === null || value === undefined) return `${pad}null\n`;
  if (Array.isArray(value)) {
    if (value.length === 0) return `${pad}[]\n`;
    return value
      .map((item) => {
        if (item !== null && typeof item === "object" && !Array.isArray(item)) {
          const lines = dumpYaml(item, indent + 1)
            .trimEnd()
            .split("\n");
          if (lines.length === 0) return `${pad}- {}\n`;
          const [first, ...rest] = lines;
          return `${pad}- ${first.trimStart()}\n${rest.map((l) => `${pad}  ${l.trimStart()}`).join("\n")}\n`;
        }
        return `${pad}- ${dumpScalar(item)}\n`;
      })
      .join("");
  }
  if (typeof value === "object") {
    const entries = Object.entries(value as Record<string, unknown>);
    if (entries.length === 0) return `${pad}{}\n`;
    return entries
      .map(([key, val]) => {
        if (val !== null && typeof val === "object") {
          if (Array.isArray(val) && val.length === 0) return `${pad}${key}: []\n`;
          if (!Array.isArray(val) && Object.keys(val as object).length === 0) return `${pad}${key}: {}\n`;
          return `${pad}${key}:\n${dumpYaml(val, indent + 1)}`;
        }
        return `${pad}${key}: ${dumpScalar(val)}\n`;
      })
      .join("");
  }
  return `${pad}${dumpScalar(value)}\n`;
}

/** Render an agent file (frontmatter + body) for diff preview. The shape
 *  is intentionally close to what the Rust backend writes, but minor
 *  whitespace/quoting differences are expected. The diff still surfaces
 *  every meaningful key change. */
export function previewAgentFileText(frontmatter: Record<string, unknown>, body: string): string {
  const yaml = dumpYaml(frontmatter).replace(/\n+$/, "\n");
  let out = "---\n";
  out += yaml;
  out += "---\n";
  if (body.length > 0) {
    out += body.startsWith("\n") ? body : `\n${body}`;
    if (!out.endsWith("\n")) out += "\n";
  }
  return out;
}

/** Render a JSON-format agent file for diff preview. The backend uses
 *  pretty-printed JSON with a trailing newline; we mirror that here so
 *  the diff stays close to what actually lands on disk. */
export function previewAgentJsonFileText(frontmatter: Record<string, unknown>): string {
  return `${JSON.stringify(frontmatter, null, 2)}\n`;
}
