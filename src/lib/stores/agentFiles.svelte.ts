import { SvelteMap } from "svelte/reactivity";
import type { AgentFile } from "$lib/tauri/commands";

/** A pending change to a `.opencode/agent[s]/<name>.md` file. The `path`
 *  is the canonical key, since the same logical agent can move between
 *  the singular and plural directories. */
export type PendingAgentFileChange =
  | {
      action: "create" | "update";
      path: string;
      name: string;
      frontmatter: Record<string, unknown>;
      body: string;
      /** The revision we observed when we last loaded this file. `null`
       *  for create-from-scratch. */
      baseRevision: string | null;
      /** Original raw text (frontmatter + body) on disk, for diff
       *  rendering. Empty for `create`. */
      baseRaw: string;
    }
  | {
      action: "delete";
      path: string;
      name: string;
      baseRevision: string | null;
      baseRaw: string;
    };

function createAgentFilesStore() {
  let loaded = $state<AgentFile[]>([]);
  const pending = new SvelteMap<string, PendingAgentFileChange>();

  function setLoaded(next: AgentFile[]) {
    loaded = next;
    pending.clear();
  }

  function clear() {
    loaded = [];
    pending.clear();
  }

  function findLoaded(path: string): AgentFile | undefined {
    return loaded.find((agent) => agent.path === path);
  }

  function effectiveByPath(
    path: string,
  ):
    | { kind: "loaded"; agent: AgentFile }
    | { kind: "pending"; change: PendingAgentFileChange; loaded: AgentFile | undefined }
    | undefined {
    const change = pending.get(path);
    const base = findLoaded(path);
    if (change) return { kind: "pending", change, loaded: base };
    if (base) return { kind: "loaded", agent: base };
    return undefined;
  }

  function stage(change: PendingAgentFileChange) {
    pending.set(change.path, change);
  }

  function unstage(path: string) {
    pending.delete(path);
  }

  return {
    get loaded() {
      return loaded;
    },
    get pending() {
      return pending;
    },
    setLoaded,
    clear,
    findLoaded,
    effectiveByPath,
    stage,
    unstage,
  };
}

export const agentFiles = createAgentFilesStore();
