<script lang="ts">
  import { Badge, Button, Modal, Select, Textarea, TextInput, Toggle } from "$lib/components/ui";
  import { ChevronDown, ChevronRight, Plus, Trash2, AlertTriangle } from "lucide-svelte";
  import { SvelteSet, SvelteMap } from "svelte/reactivity";
  import type { OpenCodeConfig } from "$lib/schema/opencode";
  import { commandFiles, type PendingCommandFileChange } from "$lib/stores/commandFiles.svelte";

  type Props = {
    config: OpenCodeConfig;
    onChange: (config: OpenCodeConfig) => void;
    /** Used to construct the file path for newly-created file-origin
     *  commands. When absent, the "new file" option is disabled. */
    fileScopeRoot?: string | null;
    /** "global" places new files under `<XDG>/opencode/command/<name>.md`,
     *  "project" places them under `<scopeRoot>/.opencode/command/<name>.md`. */
    fileScopeKind?: "global" | "project";
  };

  /** OpenCode's command schema is a free-form record so we keep the entry
   *  shape `Record<string, unknown> & ...known-keys`. The body text lives
   *  in `template` for JSON-origin commands and in the markdown body for
   *  file-origin commands. */
  type CommandEntry = Record<string, unknown> & {
    template?: string;
    description?: string;
    agent?: string;
    model?: string;
    subtask?: boolean;
  };

  type JsonOrigin = { kind: "json" };
  type FileOrigin = {
    kind: "file";
    path: string;
    baseRevision: string | null;
    baseRaw: string;
  };

  type MergedCommand = {
    /** Stable list key. For json: name; for file: full path. */
    key: string;
    name: string;
    origin: JsonOrigin | FileOrigin;
    entry: CommandEntry;
    /** For file-origin commands this is the markdown body (a.k.a. the
     *  `template`). For JSON-origin commands the template lives on
     *  `entry.template` and `body` is unused. */
    body?: string;
    /** Set when the same command name exists in both opencode.json and a
     *  file. */
    conflictPartnerKey?: string;
  };

  let { config, onChange, fileScopeRoot = null, fileScopeKind = "global" }: Props = $props();

  // -- JSON source -----------------------------------------------------------
  const jsonCommands = $derived(
    config.command
      ? Object.entries(config.command as Record<string, CommandEntry>).map(([name, entry]) => ({ name, entry }))
      : [],
  );

  const agentOptions = $derived(
    Object.keys((config.agent as Record<string, unknown> | undefined) ?? {}).map((name) => ({
      value: name,
      label: name,
    })),
  );

  // -- File source (loaded + pending overlay) -------------------------------
  const fileCommandsList = $derived.by<MergedCommand[]>(() => {
    const out: MergedCommand[] = [];
    const claimed = new SvelteSet<string>();
    for (const change of commandFiles.pending.values()) {
      claimed.add(change.path);
      if (change.action === "delete") continue;
      out.push({
        key: change.path,
        name: change.name,
        origin: {
          kind: "file",
          path: change.path,
          baseRevision: change.baseRevision,
          baseRaw: change.baseRaw,
        },
        entry: change.frontmatter as CommandEntry,
        body: change.body,
      });
    }
    for (const command of commandFiles.loaded) {
      if (claimed.has(command.path)) continue;
      out.push({
        key: command.path,
        name: command.name,
        origin: {
          kind: "file",
          path: command.path,
          baseRevision: command.revision,
          baseRaw: command.raw,
        },
        entry: (command.frontmatter as CommandEntry) ?? {},
        body: command.body,
      });
    }
    return out;
  });

  const merged = $derived.by<MergedCommand[]>(() => {
    const list: MergedCommand[] = [
      ...jsonCommands.map(({ name, entry }) => ({
        key: `json:${name}`,
        name,
        origin: { kind: "json" } as JsonOrigin,
        entry,
      })),
      ...fileCommandsList,
    ];
    const byName = new SvelteMap<string, MergedCommand[]>();
    for (const command of list) {
      const existing = byName.get(command.name);
      if (existing) existing.push(command);
      else byName.set(command.name, [command]);
    }
    for (const partners of byName.values()) {
      if (partners.length < 2) continue;
      for (const a of partners) {
        const other = partners.find((p) => p.key !== a.key);
        if (other) a.conflictPartnerKey = other.key;
      }
    }
    list.sort((a, b) => {
      if (a.name === b.name) {
        if (a.origin.kind === b.origin.kind) return a.key.localeCompare(b.key);
        return a.origin.kind === "json" ? -1 : 1;
      }
      return a.name.localeCompare(b.name);
    });
    return list;
  });

  const commandNames = $derived(merged.map((command) => command.name));

  const expanded = new SvelteSet<string>();
  let newCommandName = $state("");
  let newCommandTemplate = $state("");
  let showAddDialog = $state(false);

  // -- JSON-source mutations -------------------------------------------------
  function commitJson(nextCommands: Record<string, CommandEntry>) {
    onChange({
      ...config,
      command: Object.keys(nextCommands).length ? (nextCommands as OpenCodeConfig["command"]) : undefined,
    });
  }

  function sanitize(entry: CommandEntry): CommandEntry {
    const next = { ...entry };
    for (const key of Object.keys(next)) {
      if (next[key] === "" || next[key] === undefined) delete next[key];
    }
    return next;
  }

  function addCommandToJson(name: string, template: string) {
    commitJson({
      ...((config.command as Record<string, CommandEntry> | undefined) ?? {}),
      [name]: sanitize({ template }),
    });
    expanded.add(`json:${name}`);
  }

  function addCommandToFile(name: string, body: string) {
    if (!fileScopeRoot) return;
    const baseDir = fileScopeKind === "global" ? `${fileScopeRoot}/command` : `${fileScopeRoot}/.opencode/command`;
    const path = `${baseDir}/${name}.md`;
    const change: PendingCommandFileChange = {
      action: "create",
      path,
      name,
      frontmatter: {} as Record<string, unknown>,
      body,
      baseRevision: null,
      baseRaw: "",
    };
    commandFiles.stage(change);
    expanded.add(path);
  }

  function openAddCommand() {
    const name = newCommandName.trim().toLowerCase();
    const template = newCommandTemplate.trim();
    if (!name || !template || commandNames.includes(name)) {
      newCommandName = "";
      newCommandTemplate = "";
      return;
    }
    showAddDialog = true;
  }

  function chooseAddDestination(destination: "json" | "file") {
    const name = newCommandName.trim().toLowerCase();
    const template = newCommandTemplate.trim();
    if (!name || !template) {
      showAddDialog = false;
      return;
    }
    if (destination === "json") addCommandToJson(name, template);
    else addCommandToFile(name, template);
    showAddDialog = false;
    newCommandName = "";
    newCommandTemplate = "";
  }

  function removeJsonCommand(name: string) {
    const { [name]: _removed, ...next } = (config.command as Record<string, CommandEntry> | undefined) ?? {};
    commitJson(next);
    expanded.delete(`json:${name}`);
  }

  function updateJsonCommand(name: string, patch: Partial<CommandEntry>) {
    const current = ((config.command as Record<string, CommandEntry> | undefined) ?? {})[name];
    if (!current) return;
    commitJson({
      ...((config.command as Record<string, CommandEntry> | undefined) ?? {}),
      [name]: sanitize({ ...current, ...patch }),
    });
  }

  // -- File-source mutations -------------------------------------------------
  function stageFileEdit(command: MergedCommand, patch: { entry?: Partial<CommandEntry>; body?: string }) {
    if (command.origin.kind !== "file") return;
    const existing = commandFiles.pending.get(command.origin.path);
    const baseRevision = existing?.baseRevision ?? command.origin.baseRevision;
    const baseRaw = existing?.baseRaw ?? command.origin.baseRaw;
    const isCreate = existing?.action === "create" || command.origin.baseRevision === null;
    const nextEntry = sanitize({ ...command.entry, ...(patch.entry ?? {}) }) as Record<string, unknown>;
    // Body lives in the markdown body, never in the frontmatter — strip
    // any leftover `template` key that snuck in via JSON-shaped edits.
    delete (nextEntry as Record<string, unknown>).template;
    const nextBody = patch.body ?? command.body ?? "";
    commandFiles.stage({
      action: isCreate ? "create" : "update",
      path: command.origin.path,
      name: command.name,
      frontmatter: nextEntry,
      body: nextBody,
      baseRevision,
      baseRaw,
    });
  }

  function removeFileCommand(command: MergedCommand) {
    if (command.origin.kind !== "file") return;
    const loaded = commandFiles.findLoaded(command.origin.path);
    if (!loaded) {
      commandFiles.unstage(command.origin.path);
    } else {
      commandFiles.stage({
        action: "delete",
        path: command.origin.path,
        name: command.name,
        baseRevision: loaded.revision,
        baseRaw: loaded.raw,
      });
    }
    expanded.delete(command.origin.path);
  }

  function asString(value: unknown): string {
    return typeof value === "string" ? value : "";
  }
  function asBool(value: unknown): boolean {
    return value === true;
  }

  function dispatchEdit(command: MergedCommand, patch: Partial<CommandEntry>) {
    if (command.origin.kind === "json") updateJsonCommand(command.name, patch);
    else stageFileEdit(command, { entry: patch });
  }

  function dispatchTemplateEdit(command: MergedCommand, template: string) {
    if (command.origin.kind === "json") updateJsonCommand(command.name, { template });
    else stageFileEdit(command, { body: template });
  }

  function dispatchRemove(command: MergedCommand) {
    if (command.origin.kind === "json") removeJsonCommand(command.name);
    else removeFileCommand(command);
  }

  function toggle(key: string) {
    if (expanded.has(key)) expanded.delete(key);
    else expanded.add(key);
  }

  function fileBadgeLabel(command: MergedCommand): string {
    if (command.origin.kind !== "file") return "";
    const segments = command.origin.path.split("/");
    return segments[segments.length - 1] ?? command.origin.path;
  }

  /** Effective template for editing — body for files, entry.template for JSON. */
  function templateFor(command: MergedCommand): string {
    return command.origin.kind === "file" ? (command.body ?? "") : asString(command.entry.template);
  }
</script>

<div class="commands">
  {#if merged.length === 0}
    <p class="empty">No commands configured.</p>
  {:else}
    <div class="commands__list">
      {#each merged as command (command.key)}
        <div class="command" class:command--conflict={command.conflictPartnerKey}>
          <button
            type="button"
            class="command__header"
            aria-expanded={expanded.has(command.key)}
            onclick={() => toggle(command.key)}
          >
            <span class="command__toggle" aria-hidden="true">
              {#if expanded.has(command.key)}<ChevronDown size={14} />{:else}<ChevronRight size={14} />{/if}
            </span>
            <span class="command__name">/{command.name}</span>
            {#if command.origin.kind === "json"}
              <Badge tone="info">in opencode.json</Badge>
            {:else}
              <Badge tone="accent">{fileBadgeLabel(command)}</Badge>
            {/if}
            {#if command.entry.agent}<Badge tone="neutral">{String(command.entry.agent)}</Badge>{/if}
            {#if command.entry.subtask}<Badge tone="success">subtask</Badge>{/if}
            {#if command.conflictPartnerKey}
              <Badge tone="warning">
                <AlertTriangle size={12} aria-hidden="true" />
                conflict
              </Badge>
            {/if}
          </button>

          {#if expanded.has(command.key)}
            <div class="command__body">
              {#if command.conflictPartnerKey}
                <p class="command__conflict-note">
                  Another command named <strong>/{command.name}</strong> is defined in
                  {command.origin.kind === "json" ? "a file under .opencode/command/" : "opencode.json"}. OpenCode will
                  pick one at runtime — keep only one to avoid surprises.
                </p>
              {/if}

              <div class="command__actions">
                <Button variant="ghost" size="sm" onclick={() => dispatchRemove(command)}>
                  <Trash2 size={14} />
                  {command.origin.kind === "json" ? "Remove command" : "Delete file"}
                </Button>
              </div>

              <div class="field">
                <label for={`${command.key}-template`}>
                  {command.origin.kind === "file" ? "Template (file body)" : "Template"}
                </label>
                <Textarea
                  id={`${command.key}-template`}
                  value={templateFor(command)}
                  mono
                  rows={8}
                  oninput={(event) => dispatchTemplateEdit(command, (event.currentTarget as HTMLTextAreaElement).value)}
                />
              </div>

              <div class="grid">
                <div class="field">
                  <label for={`${command.key}-description`}>Description</label>
                  <TextInput
                    id={`${command.key}-description`}
                    value={asString(command.entry.description)}
                    oninput={(event) =>
                      dispatchEdit(command, { description: (event.currentTarget as HTMLInputElement).value })}
                  />
                </div>
                <div class="field">
                  <label for={`${command.key}-agent`}>Agent</label>
                  <Select
                    id={`${command.key}-agent`}
                    value={asString(command.entry.agent)}
                    placeholder="No agent"
                    options={agentOptions}
                    onchange={(event) =>
                      dispatchEdit(command, { agent: (event.currentTarget as HTMLSelectElement).value })}
                  />
                </div>
                <div class="field">
                  <label for={`${command.key}-model`}>Model override</label>
                  <TextInput
                    id={`${command.key}-model`}
                    value={asString(command.entry.model)}
                    oninput={(event) =>
                      dispatchEdit(command, { model: (event.currentTarget as HTMLInputElement).value })}
                    placeholder="provider/model"
                  />
                </div>
                <div class="field field--inline">
                  <span class="field__label">Run as subtask</span>
                  <Toggle
                    checked={asBool(command.entry.subtask)}
                    onCheckedChange={(checked) => dispatchEdit(command, { subtask: checked })}
                  />
                </div>
              </div>
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/if}

  <div class="add-command">
    <TextInput bind:value={newCommandName} placeholder="Command name" />
    <Textarea bind:value={newCommandTemplate} rows={3} placeholder="Command template" />
    <Button variant="secondary" size="sm" onclick={openAddCommand}><Plus size={14} />Add command</Button>
  </div>
</div>

<Modal
  open={showAddDialog}
  title="Where should the new command live?"
  description="OpenCode supports both inline JSON and standalone Markdown files. Pick one."
  onClose={() => (showAddDialog = false)}
>
  <div class="add-command__choices">
    <button type="button" class="add-command__choice" onclick={() => chooseAddDestination("json")}>
      <strong>Inside opencode.json</strong>
      <small>Adds <code>command.{newCommandName.trim().toLowerCase() || "name"}</code> to the active config.</small>
    </button>
    <button
      type="button"
      class="add-command__choice"
      disabled={!fileScopeRoot}
      onclick={() => chooseAddDestination("file")}
    >
      <strong>New file at .opencode/command/{newCommandName.trim().toLowerCase() || "name"}.md</strong>
      <small>
        {#if fileScopeRoot}
          Creates a Markdown file with YAML frontmatter; the body becomes the command template. Unknown frontmatter keys
          are preserved.
        {:else}
          Pick a project scope first to enable file-based commands.
        {/if}
      </small>
    </button>
  </div>
  {#snippet actions()}
    <Button variant="secondary" onclick={() => (showAddDialog = false)}>Cancel</Button>
  {/snippet}
</Modal>

<style>
  .commands,
  .commands__list,
  .command__body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .command {
    background: var(--bg-1);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    overflow: hidden;
  }

  .command--conflict {
    border-color: color-mix(in oklab, var(--warning) 50%, var(--border-subtle));
  }

  .command__header {
    width: 100%;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    background: none;
    border: 0;
    color: inherit;
    cursor: pointer;
    font: inherit;
    text-align: left;
  }

  .command__header:hover {
    background: var(--bg-2);
  }

  .command__toggle {
    display: flex;
    color: var(--text-tertiary);
  }

  .command__name {
    flex: 1;
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    font-weight: 600;
  }

  .command__body {
    padding: var(--space-3);
    border-top: 1px solid var(--border-subtle);
  }

  .command__conflict-note {
    margin: 0;
    padding: var(--space-2) var(--space-3);
    background: var(--warning-muted);
    border: 1px solid color-mix(in oklab, var(--warning) 30%, var(--border-subtle));
    border-radius: var(--radius-sm);
    color: var(--text-primary);
    font-size: var(--text-sm);
  }

  .command__actions {
    display: flex;
    justify-content: flex-end;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2);
  }

  .field,
  .add-command {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .field--inline {
    flex-direction: row;
    align-items: center;
    gap: var(--space-2);
  }

  .field label,
  .field__label {
    color: var(--text-tertiary);
    font-size: var(--text-xs);
    font-weight: 500;
  }

  .empty {
    margin: 0;
    color: var(--text-tertiary);
    font-size: var(--text-sm);
  }

  .add-command {
    padding-top: var(--space-3);
    border-top: 1px solid var(--border-subtle);
  }

  .add-command__choices {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .add-command__choice {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding: var(--space-3) var(--space-4);
    background: var(--bg-2);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    color: var(--text-primary);
    cursor: pointer;
    text-align: left;
  }

  .add-command__choice:hover:not(:disabled) {
    background: var(--bg-3);
    border-color: var(--border-strong);
  }

  .add-command__choice:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .add-command__choice strong {
    font-size: var(--text-sm);
    font-weight: 600;
  }

  .add-command__choice small {
    color: var(--text-tertiary);
    font-size: var(--text-xs);
  }

  .add-command__choice code {
    font-family: var(--font-mono);
  }
</style>
