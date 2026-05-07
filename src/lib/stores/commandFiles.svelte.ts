import { SvelteMap } from "svelte/reactivity";
import type { CommandFile } from "$lib/tauri/commands";

/** A pending change to a `.opencode/command[s]/<name>.md` file. The `path`
 *  is the canonical key, since the same logical command can move between
 *  the singular and plural directories. Mirrors the agent-file store
 *  shape so the multi-file save flow can treat both uniformly. */
export type PendingCommandFileChange =
  | {
      action: "create" | "update";
      path: string;
      name: string;
      frontmatter: Record<string, unknown>;
      /** Markdown body, which OpenCode treats as the command `template`. */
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

function createCommandFilesStore() {
  let loaded = $state<CommandFile[]>([]);
  const pending = new SvelteMap<string, PendingCommandFileChange>();

  function setLoaded(next: CommandFile[]) {
    loaded = next;
    pending.clear();
  }

  function clear() {
    loaded = [];
    pending.clear();
  }

  function findLoaded(path: string): CommandFile | undefined {
    return loaded.find((command) => command.path === path);
  }

  function effectiveByPath(
    path: string,
  ):
    | { kind: "loaded"; command: CommandFile }
    | { kind: "pending"; change: PendingCommandFileChange; loaded: CommandFile | undefined }
    | undefined {
    const change = pending.get(path);
    const base = findLoaded(path);
    if (change) return { kind: "pending", change, loaded: base };
    if (base) return { kind: "loaded", command: base };
    return undefined;
  }

  function stage(change: PendingCommandFileChange) {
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

export const commandFiles = createCommandFilesStore();
