import { invoke } from "@tauri-apps/api/core";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import type { OpenCodeConfig } from "$lib/schema/opencode";

export type ConfigPaths = {
  global: string;
  global_exists: boolean;
  project: string | null;
  project_exists: boolean;
};

export type ConfigTarget = "global" | "project";

export type ManagedProject = {
  path: string;
  name: string;
  last_used: number;
  exists: boolean;
};

export type ReadResult = {
  path: string;
  exists: boolean;
  raw: string | null;
  value: OpenCodeConfig | null;
  revision: string | null;
  mtime_ms: number | null;
};

export type WriteResult = {
  path: string;
  revision: string;
  mtime_ms: number | null;
  backup_path: string | null;
};

/** On-disk format of an agent file. `md` is the canonical
 *  Markdown-with-YAML-frontmatter shape; `json` is the alternative JSON
 *  object form, where `prompt` is a frontmatter field rather than the
 *  Markdown body. */
export type AgentFileFormat = "md" | "json";

export type AgentFile = {
  path: string;
  name: string;
  /** Frontmatter encoded as JSON-equivalent values. For Markdown files
   *  this round-trips through serde_yml on the backend; for JSON files
   *  it is the entire file. Unknown keys are preserved. Always an
   *  object on read. */
  frontmatter: Record<string, unknown>;
  /** Markdown body that follows the frontmatter delimiter. For
   *  Markdown-format agent files this is the system prompt. For
   *  JSON-format agent files this is always the empty string —
   *  `prompt` lives inside `frontmatter` instead. */
  body: string;
  /** Original file contents, used for diff display. */
  raw: string;
  revision: string | null;
  mtime_ms: number | null;
  /** Discriminator so the editor can render the right affordances and
   *  the backend can re-emit the file in its original format on
   *  write. */
  format: AgentFileFormat;
};

/** A `.opencode/command[s]/<name>.md` file. Mirrors `AgentFile` shape so
 *  the merge/diff/save-modal machinery can treat both uniformly. The
 *  Markdown body becomes the `template` field of the command. */
export type CommandFile = {
  path: string;
  name: string;
  frontmatter: Record<string, unknown>;
  /** Markdown body that follows the frontmatter delimiter. For command
   *  files this maps to the `template` field of the command schema. */
  body: string;
  raw: string;
  revision: string | null;
  mtime_ms: number | null;
};

export function configPaths(cwd?: string): Promise<ConfigPaths> {
  return invoke<ConfigPaths>("config_paths", { cwd: cwd ?? null });
}

export function readConfig(target: ConfigTarget, cwd?: string): Promise<ReadResult> {
  return invoke<ReadResult>("read_config", { target, cwd: cwd ?? null });
}

export function writeConfig(
  target: ConfigTarget,
  value: OpenCodeConfig,
  expectedRevision: string | null,
  cwd?: string,
): Promise<WriteResult> {
  return invoke<WriteResult>("write_config", {
    target,
    cwd: cwd ?? null,
    value,
    expectedRevision,
  });
}

export function appVersion(): Promise<string> {
  return invoke<string>("app_version");
}

export function listProjects(): Promise<ManagedProject[]> {
  return invoke<ManagedProject[]>("list_projects");
}

export function addProject(path: string): Promise<ManagedProject> {
  return invoke<ManagedProject>("add_project", { path });
}

export function removeProject(path: string): Promise<void> {
  return invoke<void>("remove_project", { path });
}

export function touchProject(path: string): Promise<void> {
  return invoke<void>("touch_project", { path });
}

export async function pickProjectDir(): Promise<string | null> {
  const result = await openDialog({ directory: true, multiple: false });
  if (typeof result === "string") return result;
  return null;
}

export function listAgentFiles(target: ConfigTarget, cwd?: string): Promise<AgentFile[]> {
  return invoke<AgentFile[]>("list_agent_files", { target, cwd: cwd ?? null });
}

export function readAgentFile(path: string): Promise<AgentFile> {
  return invoke<AgentFile>("read_agent_file", { path });
}

export function writeAgentFile(
  path: string,
  frontmatter: Record<string, unknown>,
  body: string,
  expectedRevision: string | null,
): Promise<WriteResult> {
  return invoke<WriteResult>("write_agent_file", {
    path,
    frontmatter,
    body,
    expectedRevision,
  });
}

export function deleteAgentFile(path: string): Promise<void> {
  return invoke<void>("delete_agent_file", { path });
}

export function listCommandFiles(target: ConfigTarget, cwd?: string): Promise<CommandFile[]> {
  return invoke<CommandFile[]>("list_command_files", { target, cwd: cwd ?? null });
}

export function readCommandFile(path: string): Promise<CommandFile> {
  return invoke<CommandFile>("read_command_file", { path });
}

export function writeCommandFile(
  path: string,
  frontmatter: Record<string, unknown>,
  body: string,
  expectedRevision: string | null,
): Promise<WriteResult> {
  return invoke<WriteResult>("write_command_file", {
    path,
    frontmatter,
    body,
    expectedRevision,
  });
}

export function deleteCommandFile(path: string): Promise<void> {
  return invoke<void>("delete_command_file", { path });
}
