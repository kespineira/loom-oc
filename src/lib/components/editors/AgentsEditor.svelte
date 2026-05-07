<script lang="ts">
  import { Badge, Button, Modal, NumberInput, Select, Textarea, TextInput, Toggle } from "$lib/components/ui";
  import { ChevronDown, ChevronRight, Plus, Trash2, AlertTriangle } from "lucide-svelte";
  import { SvelteSet, SvelteMap } from "svelte/reactivity";
  import type { OpenCodeConfig } from "$lib/schema/opencode";
  import { agentFiles, type PendingAgentFileChange } from "$lib/stores/agentFiles.svelte";
  import type { AgentFileFormat } from "$lib/tauri/commands";

  type Props = {
    config: OpenCodeConfig;
    onChange: (config: OpenCodeConfig) => void;
    /** Used to construct the file path for newly-created file-origin
     *  agents. When absent, the "new file" option is disabled. */
    fileScopeRoot?: string | null;
    /** "global" places new files under `<XDG>/opencode/agent/<name>.md`,
     *  "project" places them under `<scopeRoot>/.opencode/agent/<name>.md`. */
    fileScopeKind?: "global" | "project";
  };

  type AgentEntry = Record<string, unknown> & {
    model?: string;
    variant?: string;
    description?: string;
    prompt?: string;
    mode?: "primary" | "subagent" | "all";
    disable?: boolean;
    hidden?: boolean;
    color?: string;
    steps?: number;
    temperature?: number;
    top_p?: number;
  };

  type JsonOrigin = { kind: "json" };
  type FileOrigin = {
    kind: "file";
    path: string;
    /** Discriminator: `md` agents have a separate `body` field (the
     *  prompt); `json` agents store the prompt inside `frontmatter`. */
    format: AgentFileFormat;
    baseRevision: string | null;
    baseRaw: string;
  };

  type MergedAgent = {
    /** Stable list key. For json: name; for file: full path. */
    key: string;
    name: string;
    origin: JsonOrigin | FileOrigin;
    entry: AgentEntry;
    body?: string;
    /** Set when the same agent name exists in both opencode.json and a
     *  file (after the merge). */
    conflictPartnerKey?: string;
  };

  let { config, onChange, fileScopeRoot = null, fileScopeKind = "global" }: Props = $props();

  // -- JSON source -----------------------------------------------------------
  const jsonAgents = $derived(
    config.agent
      ? Object.entries(config.agent as Record<string, AgentEntry>).map(([name, entry]) => ({ name, entry }))
      : [],
  );

  // -- File source (loaded + pending overlay) -------------------------------
  const fileAgents = $derived.by<MergedAgent[]>(() => {
    const out: MergedAgent[] = [];
    const claimed = new SvelteSet<string>();
    // Pending changes (create/update/delete) take precedence and reflect
    // the in-memory edit state.
    for (const change of agentFiles.pending.values()) {
      claimed.add(change.path);
      if (change.action === "delete") continue;
      out.push({
        key: change.path,
        name: change.name,
        origin: {
          kind: "file",
          path: change.path,
          format: change.format,
          baseRevision: change.baseRevision,
          baseRaw: change.baseRaw,
        },
        entry: change.frontmatter as AgentEntry,
        body: change.body,
      });
    }
    for (const agent of agentFiles.loaded) {
      if (claimed.has(agent.path)) continue;
      out.push({
        key: agent.path,
        name: agent.name,
        origin: {
          kind: "file",
          path: agent.path,
          format: agent.format,
          baseRevision: agent.revision,
          baseRaw: agent.raw,
        },
        entry: (agent.frontmatter as AgentEntry) ?? {},
        body: agent.body,
      });
    }
    return out;
  });

  const merged = $derived.by<MergedAgent[]>(() => {
    const list: MergedAgent[] = [
      ...jsonAgents.map(({ name, entry }) => ({
        key: `json:${name}`,
        name,
        origin: { kind: "json" } as JsonOrigin,
        entry,
      })),
      ...fileAgents,
    ];
    // Mark conflicts: same name appears in both sources.
    const byName = new SvelteMap<string, MergedAgent[]>();
    for (const agent of list) {
      const existing = byName.get(agent.name);
      if (existing) existing.push(agent);
      else byName.set(agent.name, [agent]);
    }
    for (const partners of byName.values()) {
      if (partners.length < 2) continue;
      // Pair each conflicting agent with its "other" partner key.
      for (const a of partners) {
        const other = partners.find((p) => p.key !== a.key);
        if (other) a.conflictPartnerKey = other.key;
      }
    }
    list.sort((a, b) => {
      if (a.name === b.name) {
        // Stable order: JSON first, then files.
        if (a.origin.kind === b.origin.kind) return a.key.localeCompare(b.key);
        return a.origin.kind === "json" ? -1 : 1;
      }
      return a.name.localeCompare(b.name);
    });
    return list;
  });

  const agentNames = $derived(merged.map((agent) => agent.name));

  const expanded = new SvelteSet<string>();
  let newAgentName = $state("");
  let newAgentMode = $state<"" | "primary" | "subagent" | "all">("");
  let showAddDialog = $state(false);

  // -- JSON-source mutations -------------------------------------------------
  function commitJson(nextAgents: Record<string, AgentEntry>, nextDefaultAgent = config.default_agent) {
    onChange({
      ...config,
      agent: Object.keys(nextAgents).length ? (nextAgents as OpenCodeConfig["agent"]) : undefined,
      default_agent: nextDefaultAgent || undefined,
    });
  }

  function sanitize(entry: AgentEntry) {
    const next = { ...entry };
    for (const key of Object.keys(next)) {
      if (next[key] === "" || next[key] === undefined) delete next[key];
    }
    return next;
  }

  function addAgentToJson(name: string) {
    commitJson({
      ...((config.agent as Record<string, AgentEntry> | undefined) ?? {}),
      [name]: sanitize({ mode: newAgentMode || undefined }),
    });
    expanded.add(`json:${name}`);
  }

  function addAgentToFile(name: string, format: AgentFileFormat) {
    if (!fileScopeRoot) return;
    const baseDir = fileScopeKind === "global" ? `${fileScopeRoot}/agent` : `${fileScopeRoot}/.opencode/agent`;
    const ext = format === "json" ? "json" : "md";
    const path = `${baseDir}/${name}.${ext}`;
    const change: PendingAgentFileChange = {
      action: "create",
      path,
      name,
      format,
      frontmatter: sanitize({ mode: newAgentMode || undefined }) as Record<string, unknown>,
      body: "",
      baseRevision: null,
      baseRaw: "",
    };
    agentFiles.stage(change);
    expanded.add(path);
  }

  function openAddAgent() {
    const name = newAgentName.trim().toLowerCase();
    if (!name || agentNames.includes(name)) {
      newAgentName = "";
      return;
    }
    showAddDialog = true;
  }

  type AddDestination = "json" | "file-md" | "file-json";

  function chooseAddDestination(destination: AddDestination) {
    const name = newAgentName.trim().toLowerCase();
    if (!name) {
      showAddDialog = false;
      return;
    }
    if (destination === "json") addAgentToJson(name);
    else if (destination === "file-md") addAgentToFile(name, "md");
    else addAgentToFile(name, "json");
    showAddDialog = false;
    newAgentName = "";
    newAgentMode = "";
  }

  function removeJsonAgent(name: string) {
    const { [name]: _removed, ...nextAgents } = (config.agent as Record<string, AgentEntry> | undefined) ?? {};
    const nextDefault = config.default_agent === name ? undefined : config.default_agent;
    commitJson(nextAgents, nextDefault);
    expanded.delete(`json:${name}`);
  }

  function updateJsonAgent(name: string, patch: Partial<AgentEntry>) {
    const current = ((config.agent as Record<string, AgentEntry> | undefined) ?? {})[name] ?? {};
    commitJson({
      ...((config.agent as Record<string, AgentEntry> | undefined) ?? {}),
      [name]: sanitize({ ...current, ...patch }),
    });
  }

  // -- File-source mutations -------------------------------------------------
  function stageFileEdit(agent: MergedAgent, patch: { entry?: Partial<AgentEntry>; body?: string }) {
    if (agent.origin.kind !== "file") return;
    const existing = agentFiles.pending.get(agent.origin.path);
    const baseRevision = existing?.baseRevision ?? agent.origin.baseRevision;
    const baseRaw = existing?.baseRaw ?? agent.origin.baseRaw;
    const isCreate = existing?.action === "create" || agent.origin.baseRevision === null;
    const nextEntry = sanitize({ ...agent.entry, ...(patch.entry ?? {}) }) as Record<string, unknown>;
    // JSON files have no separate body; ignore any body patch and force "".
    const nextBody = agent.origin.format === "json" ? "" : (patch.body ?? agent.body ?? "");
    agentFiles.stage({
      action: isCreate ? "create" : "update",
      path: agent.origin.path,
      name: agent.name,
      format: agent.origin.format,
      frontmatter: nextEntry,
      body: nextBody,
      baseRevision,
      baseRaw,
    });
  }

  function removeFileAgent(agent: MergedAgent) {
    if (agent.origin.kind !== "file") return;
    const loaded = agentFiles.findLoaded(agent.origin.path);
    if (!loaded) {
      // Pure pending create — discard it locally without staging a delete.
      agentFiles.unstage(agent.origin.path);
    } else {
      agentFiles.stage({
        action: "delete",
        path: agent.origin.path,
        name: agent.name,
        format: agent.origin.format,
        baseRevision: loaded.revision,
        baseRaw: loaded.raw,
      });
    }
    expanded.delete(agent.origin.path);
  }

  function asString(value: unknown): string {
    return typeof value === "string" ? value : "";
  }
  function asNumber(value: unknown): number | null {
    return typeof value === "number" ? value : null;
  }
  function asBool(value: unknown): boolean {
    return value === true;
  }
  function asMode(value: unknown): AgentEntry["mode"] | "" {
    if (value === "primary" || value === "subagent" || value === "all") return value;
    return "";
  }

  function dispatchEdit(agent: MergedAgent, patch: Partial<AgentEntry>) {
    if (agent.origin.kind === "json") updateJsonAgent(agent.name, patch);
    else stageFileEdit(agent, { entry: patch });
  }

  /** Edit the prompt for an agent. For JSON-origin sources (both
   *  `agent.<name>` inside opencode.json and `.opencode/agent/<name>.json`)
   *  the prompt is a frontmatter/JSON field; only Markdown agent files
   *  store it in a separate body block. */
  function dispatchPromptEdit(agent: MergedAgent, prompt: string) {
    if (agent.origin.kind === "json") {
      updateJsonAgent(agent.name, { prompt });
    } else if (agent.origin.format === "json") {
      stageFileEdit(agent, { entry: { prompt } });
    } else {
      stageFileEdit(agent, { body: prompt });
    }
  }

  function dispatchRemove(agent: MergedAgent) {
    if (agent.origin.kind === "json") removeJsonAgent(agent.name);
    else removeFileAgent(agent);
  }

  function toggle(key: string) {
    if (expanded.has(key)) expanded.delete(key);
    else expanded.add(key);
  }

  function fileBadgeLabel(agent: MergedAgent): string {
    if (agent.origin.kind !== "file") return "";
    const segments = agent.origin.path.split("/");
    return segments[segments.length - 1] ?? agent.origin.path;
  }
</script>

<div class="agents">
  <div class="field">
    <label for="default-agent">Default agent</label>
    <Select
      id="default-agent"
      value={config.default_agent ?? ""}
      placeholder="No default agent"
      options={Array.from(new Set(agentNames)).map((name) => ({ value: name, label: name }))}
      onchange={(event) =>
        commitJson(
          (config.agent as Record<string, AgentEntry> | undefined) ?? {},
          (event.currentTarget as HTMLSelectElement).value,
        )}
    />
  </div>

  <div class="agents__list">
    {#each merged as agent (agent.key)}
      {@const promptValue =
        agent.origin.kind === "file" && agent.origin.format === "md"
          ? (agent.body ?? "")
          : asString(agent.entry.prompt)}
      {@const isFileMd = agent.origin.kind === "file" && agent.origin.format === "md"}
      <div class="agent" class:agent--conflict={agent.conflictPartnerKey}>
        <button
          type="button"
          class="agent__header"
          aria-expanded={expanded.has(agent.key)}
          onclick={() => toggle(agent.key)}
        >
          <span class="agent__toggle" aria-hidden="true">
            {#if expanded.has(agent.key)}<ChevronDown size={14} />{:else}<ChevronRight size={14} />{/if}
          </span>
          <span class="agent__name">{agent.name}</span>
          {#if agent.origin.kind === "json"}
            <Badge tone="info">in opencode.json</Badge>
          {:else}
            <Badge tone="accent">{fileBadgeLabel(agent)}</Badge>
            <Badge tone="neutral">{agent.origin.format}</Badge>
          {/if}
          {#if agent.entry.mode}<Badge tone="neutral">{String(agent.entry.mode)}</Badge>{/if}
          {#if agent.entry.disable}<Badge tone="danger">disabled</Badge>{/if}
          {#if agent.conflictPartnerKey}
            <Badge tone="warning">
              <AlertTriangle size={12} aria-hidden="true" />
              conflict
            </Badge>
          {/if}
        </button>

        {#if expanded.has(agent.key)}
          <div class="agent__body">
            {#if agent.conflictPartnerKey}
              <p class="agent__conflict-note">
                Another agent named <strong>{agent.name}</strong> is defined in
                {agent.origin.kind === "json" ? "a file under .opencode/agent/" : "opencode.json"}. OpenCode will pick
                one at runtime — keep only one to avoid surprises.
              </p>
            {/if}

            <div class="agent__actions">
              <Button variant="ghost" size="sm" onclick={() => dispatchRemove(agent)}>
                <Trash2 size={14} />
                {agent.origin.kind === "json" ? "Remove agent" : "Delete file"}
              </Button>
            </div>

            <div class="grid">
              <div class="field">
                <label for={`${agent.key}-model`}>Model</label>
                <TextInput
                  id={`${agent.key}-model`}
                  value={asString(agent.entry.model)}
                  oninput={(event) => dispatchEdit(agent, { model: (event.currentTarget as HTMLInputElement).value })}
                  placeholder="anthropic/claude-sonnet-4-5"
                />
              </div>
              <div class="field">
                <label for={`${agent.key}-variant`}>Variant</label>
                <TextInput
                  id={`${agent.key}-variant`}
                  value={asString(agent.entry.variant)}
                  oninput={(event) => dispatchEdit(agent, { variant: (event.currentTarget as HTMLInputElement).value })}
                  placeholder="thinking"
                />
              </div>
              <div class="field">
                <label for={`${agent.key}-mode`}>Mode</label>
                <Select
                  id={`${agent.key}-mode`}
                  value={asMode(agent.entry.mode)}
                  placeholder="Unset"
                  options={[
                    { value: "primary", label: "primary" },
                    { value: "subagent", label: "subagent" },
                    { value: "all", label: "all" },
                  ]}
                  onchange={(event) =>
                    dispatchEdit(agent, {
                      mode: (event.currentTarget as HTMLSelectElement).value as AgentEntry["mode"],
                    })}
                />
              </div>
              <div class="field">
                <label for={`${agent.key}-color`}>Color</label>
                <TextInput
                  id={`${agent.key}-color`}
                  value={asString(agent.entry.color)}
                  oninput={(event) => dispatchEdit(agent, { color: (event.currentTarget as HTMLInputElement).value })}
                  placeholder="blue or #4f46e5"
                />
              </div>
              <div class="field">
                <label for={`${agent.key}-steps`}>Steps</label>
                <NumberInput
                  id={`${agent.key}-steps`}
                  value={asNumber(agent.entry.steps)}
                  min={1}
                  onValueChange={(value) => dispatchEdit(agent, { steps: value ?? undefined })}
                />
              </div>
              <div class="field">
                <label for={`${agent.key}-temperature`}>Temperature</label>
                <NumberInput
                  id={`${agent.key}-temperature`}
                  value={asNumber(agent.entry.temperature)}
                  min={0}
                  max={2}
                  step={0.1}
                  onValueChange={(value) => dispatchEdit(agent, { temperature: value ?? undefined })}
                />
              </div>
              <div class="field field--inline">
                <span class="field__label">Disabled</span>
                <Toggle
                  checked={asBool(agent.entry.disable)}
                  onCheckedChange={(checked) => dispatchEdit(agent, { disable: checked })}
                />
              </div>
              <div class="field field--inline">
                <span class="field__label">Hidden</span>
                <Toggle
                  checked={asBool(agent.entry.hidden)}
                  onCheckedChange={(checked) => dispatchEdit(agent, { hidden: checked })}
                />
              </div>
            </div>

            <div class="field">
              <label for={`${agent.key}-description`}>Description</label>
              <TextInput
                id={`${agent.key}-description`}
                value={asString(agent.entry.description)}
                oninput={(event) =>
                  dispatchEdit(agent, { description: (event.currentTarget as HTMLInputElement).value })}
              />
            </div>
            <div class="field">
              <label for={`${agent.key}-prompt`}>
                {isFileMd ? "Prompt (file body)" : "Prompt"}
              </label>
              <Textarea
                id={`${agent.key}-prompt`}
                value={promptValue}
                mono
                rows={8}
                oninput={(event) => dispatchPromptEdit(agent, (event.currentTarget as HTMLTextAreaElement).value)}
                placeholder="Agent system prompt"
              />
            </div>
          </div>
        {/if}
      </div>
    {/each}
  </div>

  <div class="add-agent">
    <TextInput
      bind:value={newAgentName}
      placeholder="Agent name"
      onkeydown={(event) => event.key === "Enter" && openAddAgent()}
    />
    <Select
      bind:value={newAgentMode}
      placeholder="Mode"
      options={[
        { value: "primary", label: "primary" },
        { value: "subagent", label: "subagent" },
        { value: "all", label: "all" },
      ]}
    />
    <Button variant="secondary" size="sm" onclick={openAddAgent}><Plus size={14} />Add agent</Button>
  </div>
</div>

<Modal
  open={showAddDialog}
  title="Where should the new agent live?"
  description="OpenCode supports inline JSON in opencode.json, a standalone Markdown file, or a standalone JSON file. Pick one."
  onClose={() => (showAddDialog = false)}
>
  <div class="add-agent__choices">
    <button type="button" class="add-agent__choice" onclick={() => chooseAddDestination("json")}>
      <strong>Inside opencode.json</strong>
      <small>Adds <code>agent.{newAgentName.trim().toLowerCase() || "name"}</code> to the active config.</small>
    </button>
    <button
      type="button"
      class="add-agent__choice"
      disabled={!fileScopeRoot}
      onclick={() => chooseAddDestination("file-md")}
    >
      <strong>New <code>.md</code> file at .opencode/agent/{newAgentName.trim().toLowerCase() || "name"}.md</strong>
      <small>
        {#if fileScopeRoot}
          Creates a Markdown file with YAML frontmatter. The system prompt is the file body. Unknown keys are preserved.
        {:else}
          Pick a project scope first to enable file-based agents.
        {/if}
      </small>
    </button>
    <button
      type="button"
      class="add-agent__choice"
      disabled={!fileScopeRoot}
      onclick={() => chooseAddDestination("file-json")}
    >
      <strong>New <code>.json</code> file at .opencode/agent/{newAgentName.trim().toLowerCase() || "name"}.json</strong>
      <small>
        {#if fileScopeRoot}
          Creates a JSON file with the same shape as an entry in <code>agent.&lt;name&gt;</code>. The
          <code>prompt</code> field lives inside the JSON object — no separate body.
        {:else}
          Pick a project scope first to enable file-based agents.
        {/if}
      </small>
    </button>
  </div>
  {#snippet actions()}
    <Button variant="secondary" onclick={() => (showAddDialog = false)}>Cancel</Button>
  {/snippet}
</Modal>

<style>
  .agents,
  .agents__list,
  .agent__body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .agent {
    background: var(--bg-1);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    overflow: hidden;
  }

  .agent--conflict {
    border-color: color-mix(in oklab, var(--warning) 50%, var(--border-subtle));
  }

  .agent__header {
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

  .agent__header:hover {
    background: var(--bg-2);
  }

  .agent__toggle {
    display: flex;
    color: var(--text-tertiary);
  }

  .agent__name {
    flex: 1;
    color: var(--text-primary);
    font-size: var(--text-sm);
    font-weight: 600;
  }

  .agent__body {
    padding: var(--space-3);
    border-top: 1px solid var(--border-subtle);
  }

  .agent__conflict-note {
    margin: 0;
    padding: var(--space-2) var(--space-3);
    background: var(--warning-muted);
    border: 1px solid color-mix(in oklab, var(--warning) 30%, var(--border-subtle));
    border-radius: var(--radius-sm);
    color: var(--text-primary);
    font-size: var(--text-sm);
  }

  .agent__actions {
    display: flex;
    justify-content: flex-end;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2);
  }

  .field {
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

  .add-agent {
    display: flex;
    gap: var(--space-2);
    padding-top: var(--space-3);
    border-top: 1px solid var(--border-subtle);
  }

  .add-agent > :global(*) {
    flex: 1;
  }

  .add-agent__choices {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .add-agent__choice {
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

  .add-agent__choice:hover:not(:disabled) {
    background: var(--bg-3);
    border-color: var(--border-strong);
  }

  .add-agent__choice:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .add-agent__choice strong {
    font-size: var(--text-sm);
    font-weight: 600;
  }

  .add-agent__choice small {
    color: var(--text-tertiary);
    font-size: var(--text-xs);
  }

  .add-agent__choice code {
    font-family: var(--font-mono);
  }
</style>
