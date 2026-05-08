<script lang="ts">
  import { onMount, tick } from "svelte";
  import {
    RefreshCw,
    Sun,
    Moon,
    Save,
    PanelLeftClose,
    PanelLeftOpen,
    Undo2,
    Redo2,
    Command as CommandIcon,
    ChevronDown,
    FolderPlus,
    Globe,
    Folder,
    X,
    Search,
  } from "lucide-svelte";
  import {
    appVersion,
    configPaths,
    readConfig,
    writeConfig,
    listProjects,
    addProject,
    removeProject,
    touchProject,
    pickProjectDir,
    listAgentFiles,
    writeAgentFile,
    deleteAgentFile,
    listCommandFiles,
    writeCommandFile,
    deleteCommandFile,
    type ConfigPaths,
    type ConfigTarget,
    type ManagedProject,
  } from "$lib/tauri/commands";
  import { Badge, Button, Card, DiffViewer, Modal, SidebarNav, Titlebar, Toast } from "$lib/components/ui";
  import { agentFiles, type PendingAgentFileChange } from "$lib/stores/agentFiles.svelte";
  import { commandFiles, type PendingCommandFileChange } from "$lib/stores/commandFiles.svelte";
  import { previewAgentFileText, previewAgentJsonFileText } from "$lib/agentFile";
  import { theme } from "$lib/stores/theme.svelte";
  import { toasts } from "$lib/stores/toast.svelte";
  import { validateConfig, type ValidationIssue } from "$lib/schema/validate";
  import SettingsEditor from "$lib/components/editors/SettingsEditor.svelte";
  import AgentsEditor from "$lib/components/editors/AgentsEditor.svelte";
  import ProvidersEditor from "$lib/components/editors/ProvidersEditor.svelte";
  import McpEditor from "$lib/components/editors/McpEditor.svelte";
  import PermissionsEditor from "$lib/components/editors/PermissionsEditor.svelte";
  import CommandsEditor from "$lib/components/editors/CommandsEditor.svelte";
  import PluginsEditor from "$lib/components/editors/PluginsEditor.svelte";
  import type { OpenCodeConfig } from "$lib/schema/opencode";

  let version = $state("…");
  let paths = $state<ConfigPaths | null>(null);
  let config = $state<OpenCodeConfig | null>(null);
  let savedConfig = $state<OpenCodeConfig | null>(null);
  let revision = $state<string | null>(null);
  let activeTarget = $state<ConfigTarget>("global");
  let error = $state<string | null>(null);
  let validationIssues = $state<ValidationIssue[]>([]);
  let loading = $state(true);
  let saving = $state(false);
  let activeTab = $state("settings");
  let showSaveConfirm = $state(false);
  let sidebarCollapsed = $state(false);
  let undoStack = $state<OpenCodeConfig[]>([]);
  let redoStack = $state<OpenCodeConfig[]>([]);
  let showCommandPalette = $state(false);
  let commandQuery = $state("");
  let commandInput = $state<HTMLInputElement | null>(null);
  let projects = $state<ManagedProject[]>([]);
  let activeProject = $state<ManagedProject | null>(null);
  let scopeMenuOpen = $state(false);
  let activeDiffTab = $state(0);
  const ACTIVE_PROJECT_KEY = "loom:active-project";

  type PendingChange =
    | {
        kind: "config";
        path: string;
        beforeText: string;
        afterText: string;
        action: "create" | "update";
        label: string;
      }
    | {
        kind: "agent-file";
        path: string;
        beforeText: string;
        afterText: string;
        action: "create" | "update" | "delete";
        label: string;
        change: PendingAgentFileChange;
      }
    | {
        kind: "command-file";
        path: string;
        beforeText: string;
        afterText: string;
        action: "create" | "update" | "delete";
        label: string;
        change: PendingCommandFileChange;
      };

  type PaletteAction = {
    id: string;
    label: string;
    description: string;
    shortcut?: string;
    disabled: boolean;
    run: () => void | Promise<void>;
  };

  const configIsDirty = $derived(
    config !== null && savedConfig !== null && stringifyConfig(config) !== stringifyConfig(savedConfig),
  );

  const pendingChanges = $derived.by<PendingChange[]>(() => {
    const list: PendingChange[] = [];
    // Command and agent files first so the JSON references files that
    // already exist on disk. Within those, commands lead so anything that
    // references commands (e.g. an agent file pointing at a slash command)
    // sees them already present.
    for (const change of commandFiles.pending.values()) {
      const before = change.baseRaw;
      const after = change.action === "delete" ? "" : previewAgentFileText(change.frontmatter, change.body);
      list.push({
        kind: "command-file",
        path: change.path,
        beforeText: before,
        afterText: after,
        action: change.action,
        label: pathLabel(change.path),
        change,
      });
    }
    for (const change of agentFiles.pending.values()) {
      const before = change.baseRaw;
      const after =
        change.action === "delete"
          ? ""
          : change.format === "json"
            ? previewAgentJsonFileText(change.frontmatter)
            : previewAgentFileText(change.frontmatter, change.body);
      list.push({
        kind: "agent-file",
        path: change.path,
        beforeText: before,
        afterText: after,
        action: change.action,
        label: pathLabel(change.path),
        change,
      });
    }
    if (configIsDirty && config && savedConfig && paths) {
      const path = activePath ?? "(unknown)";
      list.push({
        kind: "config",
        path,
        beforeText: stringifyConfig(savedConfig),
        afterText: stringifyConfig(config),
        action: activeExists ? "update" : "create",
        label: "opencode.json",
      });
    }
    return list;
  });

  const isDirty = $derived(pendingChanges.length > 0);

  const effectiveCwd = $derived<string | undefined>(activeProject?.path ?? undefined);
  const activePath = $derived(activeTarget === "global" ? paths?.global : paths?.project);
  const activeExists = $derived(activeTarget === "global" ? paths?.global_exists : paths?.project_exists);
  const activeScopeLabel = $derived(activeProject ? activeProject.name : "Global");
  /** Root directory under which `.opencode/agent[s]/` lives for this scope.
   *  - Global: <XDG>/opencode (we pull the parent of paths.global, since
   *    paths.global ends with /opencode.json).
   *  - Project: the project root. */
  const fileScopeRoot = $derived<string | null>(
    (() => {
      if (activeTarget === "global") {
        if (!paths?.global) return null;
        const idx = paths.global.lastIndexOf("/");
        return idx >= 0 ? paths.global.slice(0, idx) : paths.global;
      }
      return activeProject?.path ?? null;
    })(),
  );

  function pathLabel(path: string): string {
    const segments = path.split("/");
    return segments.slice(-3).join("/");
  }
  const paletteActions = $derived<PaletteAction[]>([
    {
      id: "save",
      label: "Save changes",
      description: "Validate and open the save review",
      shortcut: "⌘S",
      disabled: !config || !isDirty || saving,
      run: requestSave,
    },
    {
      id: "refresh",
      label: "Refresh config",
      description: "Reload the active config file from disk",
      shortcut: "⌘R",
      disabled: loading,
      run: () => refresh(activeTarget),
    },
    {
      id: "scope-global",
      label: "Switch to global config",
      description: activeTarget === "global" ? "Already on global" : "Change the active scope to global",
      disabled: activeTarget === "global" || isDirty,
      run: () => selectScope({ kind: "global" }),
    },
    {
      id: "scope-add-project",
      label: "Add project…",
      description: "Pick a directory and start managing its opencode.json",
      disabled: false,
      run: addNewProject,
    },
    ...projects.map<PaletteAction>((project) => ({
      id: `scope-project-${project.path}`,
      label: `Open project: ${project.name}`,
      description: project.exists ? project.path : `Missing — ${project.path}`,
      disabled: isDirty || activeProject?.path === project.path,
      run: () => selectScope({ kind: "project", project }),
    })),
    {
      id: "sidebar",
      label: "Toggle sidebar",
      description: sidebarCollapsed ? "Expand navigation" : "Collapse navigation",
      shortcut: "⌘\\",
      disabled: false,
      run: () => (sidebarCollapsed = !sidebarCollapsed),
    },
    {
      id: "theme",
      label: "Toggle theme",
      description: "Switch between light and dark mode",
      disabled: false,
      run: () => theme.toggle(),
    },
    ...[
      ["settings", "Settings"],
      ["agents", "Agents"],
      ["providers", "Providers"],
      ["mcp", "MCP Servers"],
      ["permissions", "Permissions"],
      ["commands", "Commands"],
      ["plugins", "Plugins"],
    ].map(([id, label], index) => ({
      id: `section-${id}`,
      label: `Open ${label}`,
      description: "Switch editor section",
      shortcut: `⌘${index + 1}`,
      disabled: false,
      run: () => setActiveTab(id),
    })),
  ]);
  const shownPaletteActions = $derived(
    paletteActions.filter((action) => {
      const haystack = `${action.label} ${action.description}`.toLowerCase();
      return haystack.includes(commandQuery.trim().toLowerCase());
    }),
  );

  function setActiveTab(tab: string) {
    activeTab = tab;
  }

  async function openCommandPalette() {
    commandQuery = "";
    showCommandPalette = true;
    await tick();
    commandInput?.focus();
  }

  async function runPaletteAction(action: (typeof paletteActions)[number]) {
    if (action.disabled) return;
    showCommandPalette = false;
    commandQuery = "";
    await action.run();
  }

  function stringifyConfig(value: OpenCodeConfig | null) {
    return JSON.stringify(value ?? {}, null, 2);
  }

  function cloneConfig(value: OpenCodeConfig): OpenCodeConfig {
    return JSON.parse(JSON.stringify(value)) as OpenCodeConfig;
  }

  async function refresh(target: ConfigTarget = activeTarget) {
    loading = true;
    error = null;
    try {
      version = await appVersion();
      paths = await configPaths(effectiveCwd);
      const read = await readConfig(target, effectiveCwd);
      const nextConfig = read.value ?? { $schema: "https://opencode.ai/config.json" };
      config = cloneConfig(nextConfig);
      savedConfig = cloneConfig(nextConfig);
      revision = read.revision;
      validationIssues = [];
      undoStack = [];
      redoStack = [];
      showSaveConfirm = false;
      // Load agent and command files for the active scope. Failures here
      // are non-fatal — most projects won't have any.
      try {
        const files = await listAgentFiles(target, effectiveCwd);
        agentFiles.setLoaded(files);
      } catch (e) {
        agentFiles.clear();
        // Surface only as a warning; the rest of the editor still works.
        toasts.warning("Couldn't list agent files", e instanceof Error ? e.message : String(e));
      }
      try {
        const files = await listCommandFiles(target, effectiveCwd);
        commandFiles.setLoaded(files);
      } catch (e) {
        commandFiles.clear();
        toasts.warning("Couldn't list command files", e instanceof Error ? e.message : String(e));
      }
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
      toasts.danger("Couldn't read config", error);
    } finally {
      loading = false;
    }
  }

  type Scope = { kind: "global" } | { kind: "project"; project: ManagedProject };

  async function selectScope(scope: Scope) {
    const switchingToGlobal = scope.kind === "global" && activeTarget === "global";
    const switchingToSameProject = scope.kind === "project" && activeProject?.path === scope.project.path;
    if (switchingToGlobal || switchingToSameProject) {
      scopeMenuOpen = false;
      return;
    }
    if (isDirty) {
      toasts.warning("Unsaved changes", "Save or refresh before switching scope.");
      return;
    }
    if (scope.kind === "global") {
      activeProject = null;
      activeTarget = "global";
      persistActiveProject(null);
    } else {
      activeProject = scope.project;
      activeTarget = "project";
      persistActiveProject(scope.project.path);
      try {
        await touchProject(scope.project.path);
        await loadProjects();
      } catch {
        // touch failures are non-fatal
      }
    }
    scopeMenuOpen = false;
    await refresh();
  }

  async function loadProjects() {
    try {
      projects = await listProjects();
    } catch (e) {
      toasts.danger("Couldn't load projects", e instanceof Error ? e.message : String(e));
    }
  }

  async function addNewProject() {
    try {
      const dir = await pickProjectDir();
      if (!dir) return;
      const project = await addProject(dir);
      await loadProjects();
      await selectScope({ kind: "project", project });
    } catch (e) {
      toasts.danger("Couldn't add project", e instanceof Error ? e.message : String(e));
    }
  }

  async function removeProjectFromList(project: ManagedProject) {
    try {
      await removeProject(project.path);
      const wasActive = activeProject?.path === project.path;
      await loadProjects();
      if (wasActive) {
        await selectScope({ kind: "global" });
      }
    } catch (e) {
      toasts.danger("Couldn't remove project", e instanceof Error ? e.message : String(e));
    }
  }

  function persistActiveProject(path: string | null) {
    if (typeof window === "undefined") return;
    if (path) localStorage.setItem(ACTIVE_PROJECT_KEY, path);
    else localStorage.removeItem(ACTIVE_PROJECT_KEY);
  }

  function hydrateActiveProject() {
    if (typeof window === "undefined") return;
    const stored = localStorage.getItem(ACTIVE_PROJECT_KEY);
    if (!stored) return;
    const found = projects.find((p) => p.path === stored);
    if (found) {
      activeProject = found;
      activeTarget = "project";
    } else {
      persistActiveProject(null);
    }
  }

  function validateAgentFile(change: PendingAgentFileChange): string | null {
    if (change.action === "delete") return null;
    if (change.frontmatter === null || typeof change.frontmatter !== "object" || Array.isArray(change.frontmatter)) {
      return change.format === "json"
        ? "JSON agent file must be a single JSON object."
        : "Frontmatter must be a YAML mapping (object).";
    }
    if (change.format === "json" && change.body.length > 0) {
      // Defensive: the editor should never construct this state, but if it
      // does we'd silently drop user input on save. Surface it instead.
      return "JSON agent files have no separate body — set `prompt` inside the JSON object instead.";
    }
    return null;
  }

  function validateCommandFile(change: PendingCommandFileChange): string | null {
    if (change.action === "delete") return null;
    if (change.frontmatter === null || typeof change.frontmatter !== "object" || Array.isArray(change.frontmatter)) {
      return "Frontmatter must be a YAML mapping (object).";
    }
    return null;
  }

  function requestSave() {
    if (!config || !paths || !isDirty) return;
    if (configIsDirty) {
      const validation = validateConfig(config);
      validationIssues = validation.issues;
      if (!validation.valid) {
        showSaveConfirm = false;
        toasts.danger("Config validation failed", "Fix validation errors before saving.");
        return;
      }
    } else {
      validationIssues = [];
    }
    for (const change of agentFiles.pending.values()) {
      const err = validateAgentFile(change);
      if (err) {
        toasts.danger(`Invalid agent file ${change.name}`, err);
        return;
      }
    }
    for (const change of commandFiles.pending.values()) {
      const err = validateCommandFile(change);
      if (err) {
        toasts.danger(`Invalid command file ${change.name}`, err);
        return;
      }
    }
    activeDiffTab = 0;
    showSaveConfirm = true;
  }

  async function confirmSave() {
    if (!config || !paths) return;
    if (configIsDirty) {
      const validation = validateConfig(config);
      validationIssues = validation.issues;
      if (!validation.valid) {
        showSaveConfirm = false;
        toasts.danger("Config validation failed", "Fix validation errors before saving.");
        return;
      }
    }
    saving = true;
    let succeededFiles = 0;
    try {
      // Step 1: command files, then agent files, so the JSON ends up
      // referencing files that already exist on disk. Each failure
      // aborts but does NOT roll back earlier writes — backups (.bak)
      // remain on disk for recovery.
      for (const change of commandFiles.pending.values()) {
        if (change.action === "delete") {
          await deleteCommandFile(change.path);
        } else {
          await writeCommandFile(change.path, change.frontmatter, change.body, change.baseRevision);
        }
        succeededFiles++;
      }
      for (const change of agentFiles.pending.values()) {
        if (change.action === "delete") {
          await deleteAgentFile(change.path);
        } else {
          await writeAgentFile(change.path, change.frontmatter, change.body, change.baseRevision);
        }
        succeededFiles++;
      }
      // Step 2: opencode.json.
      if (configIsDirty) {
        const result = await writeConfig(activeTarget, config, revision, effectiveCwd);
        savedConfig = cloneConfig(config);
        revision = result.revision;
        paths = {
          ...paths,
          global_exists: activeTarget === "global" ? true : paths.global_exists,
          project_exists: activeTarget === "project" ? true : paths.project_exists,
        };
        toasts.success("Config saved", result.path);
      } else if (succeededFiles > 0) {
        toasts.success(
          `${succeededFiles} definition file${succeededFiles === 1 ? "" : "s"} saved`,
          "opencode.json was unchanged.",
        );
      }
      // Reload agent and command files so revisions stay fresh.
      try {
        const files = await listAgentFiles(activeTarget, effectiveCwd);
        agentFiles.setLoaded(files);
      } catch {
        agentFiles.clear();
      }
      try {
        const files = await listCommandFiles(activeTarget, effectiveCwd);
        commandFiles.setLoaded(files);
      } catch {
        commandFiles.clear();
      }
      showSaveConfirm = false;
      validationIssues = [];
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
      const detail =
        succeededFiles > 0
          ? `${error}. ${succeededFiles} earlier write${succeededFiles === 1 ? "" : "s"} succeeded; backups are kept under .bak.`
          : (error ?? "Save failed.");
      toasts.danger("Couldn't save changes", detail);
    } finally {
      saving = false;
    }
  }

  function updateConfig(newConfig: OpenCodeConfig) {
    if (config && stringifyConfig(config) !== stringifyConfig(newConfig)) {
      undoStack = [...undoStack.slice(-99), cloneConfig(config)];
      redoStack = [];
    }
    config = newConfig;
    validationIssues = [];
  }

  function undoConfig() {
    if (!config || !undoStack.length) return;
    const previous = undoStack[undoStack.length - 1];
    undoStack = undoStack.slice(0, -1);
    redoStack = [...redoStack, cloneConfig(config)];
    config = cloneConfig(previous);
    validationIssues = [];
  }

  function redoConfig() {
    if (!config || !redoStack.length) return;
    const next = redoStack[redoStack.length - 1];
    redoStack = redoStack.slice(0, -1);
    undoStack = [...undoStack, cloneConfig(config)];
    config = cloneConfig(next);
    validationIssues = [];
  }

  function isEditingText(target: EventTarget | null) {
    return (
      target instanceof HTMLInputElement ||
      target instanceof HTMLTextAreaElement ||
      target instanceof HTMLSelectElement ||
      (target instanceof HTMLElement && target.isContentEditable)
    );
  }

  function handleKeydown(event: KeyboardEvent) {
    const key = event.key.toLowerCase();
    const isModifier = event.metaKey || event.ctrlKey;
    if ((event.metaKey || event.ctrlKey) && key === "s") {
      event.preventDefault();
      requestSave();
    }
    if (isModifier && key === "k") {
      event.preventDefault();
      void openCommandPalette();
    }
    if (isModifier && /^[1-7]$/.test(key)) {
      event.preventDefault();
      const tabs = ["settings", "agents", "providers", "mcp", "permissions", "commands", "plugins"];
      setActiveTab(tabs[Number(key) - 1]);
    }
    if (isModifier && key === "z" && !isEditingText(event.target)) {
      event.preventDefault();
      if (event.shiftKey) redoConfig();
      else undoConfig();
    }
    if (isModifier && key === "y" && !isEditingText(event.target)) {
      event.preventDefault();
      redoConfig();
    }
    if (isModifier && key === "\\") {
      event.preventDefault();
      sidebarCollapsed = !sidebarCollapsed;
    }
    if (event.key === "Escape") {
      showCommandPalette = false;
      showSaveConfirm = false;
      scopeMenuOpen = false;
    }
  }

  onMount(() => {
    void (async () => {
      await loadProjects();
      hydrateActiveProject();
      await refresh();
    })();
    window.addEventListener("keydown", handleKeydown);
    return () => window.removeEventListener("keydown", handleKeydown);
  });
</script>

<svelte:head>
  <title>Loom — Visual Config Editor</title>
</svelte:head>

<div class="app">
  <Titlebar>
    {#snippet leading()}
      <button type="button" class="brand" onclick={() => setActiveTab("settings")} aria-label="Loom — go to Settings">
        <span class="brand__mark" aria-hidden="true">L</span>
        <span class="brand__name">loom</span>
      </button>

      <span class="brand__sep" aria-hidden="true"></span>

      <div class="scope-picker">
        <button
          type="button"
          class="scope-trigger"
          aria-haspopup="menu"
          aria-expanded={scopeMenuOpen}
          onclick={() => (scopeMenuOpen = !scopeMenuOpen)}
        >
          {#if activeProject}
            <Folder size={13} strokeWidth={1.75} />
          {:else}
            <Globe size={13} strokeWidth={1.75} />
          {/if}
          <span class="scope-trigger__label">{activeScopeLabel}</span>
          {#if isDirty}
            <span class="scope-trigger__dot" aria-label="Unsaved changes"></span>
          {/if}
          <ChevronDown size={12} strokeWidth={2} />
        </button>

        {#if scopeMenuOpen}
          <div class="scope-menu" role="menu">
            <button
              type="button"
              class="scope-menu__item"
              class:scope-menu__item--active={activeTarget === "global"}
              onclick={() => selectScope({ kind: "global" })}
              role="menuitem"
            >
              <Globe size={14} strokeWidth={1.75} />
              <span class="scope-menu__primary">Global</span>
              <span class="scope-menu__path">{paths?.global ?? ""}</span>
            </button>

            {#if projects.length > 0}
              <div class="scope-menu__divider" role="separator"></div>
              {#each projects as project (project.path)}
                <div class="scope-menu__row" class:scope-menu__row--active={activeProject?.path === project.path}>
                  <button
                    type="button"
                    class="scope-menu__item scope-menu__item--project"
                    onclick={() => selectScope({ kind: "project", project })}
                    role="menuitem"
                  >
                    <Folder size={14} strokeWidth={1.75} />
                    <span class="scope-menu__primary">{project.name}</span>
                    <span class="scope-menu__path">{project.path}</span>
                    {#if !project.exists}
                      <Badge tone="warning">missing</Badge>
                    {/if}
                  </button>
                  <button
                    type="button"
                    class="scope-menu__remove"
                    aria-label="Remove project from list"
                    title="Remove from list"
                    onclick={() => removeProjectFromList(project)}
                  >
                    <X size={12} />
                  </button>
                </div>
              {/each}
            {/if}

            <div class="scope-menu__divider" role="separator"></div>
            <button type="button" class="scope-menu__item" onclick={addNewProject} role="menuitem">
              <FolderPlus size={14} strokeWidth={1.75} />
              <span class="scope-menu__primary">Add project…</span>
            </button>
          </div>
        {/if}
      </div>
    {/snippet}

    {#snippet trailing()}
      <Button
        variant="ghost"
        size="sm"
        aria-label={sidebarCollapsed ? "Expand sidebar" : "Collapse sidebar"}
        onclick={() => (sidebarCollapsed = !sidebarCollapsed)}
      >
        {#snippet iconLeft()}
          {#if sidebarCollapsed}
            <PanelLeftOpen size={15} strokeWidth={1.75} />
          {:else}
            <PanelLeftClose size={15} strokeWidth={1.75} />
          {/if}
        {/snippet}
      </Button>
      <Button variant="ghost" size="sm" aria-label="Undo" onclick={undoConfig} disabled={!undoStack.length}>
        {#snippet iconLeft()}<Undo2 size={15} strokeWidth={1.75} />{/snippet}
      </Button>
      <Button variant="ghost" size="sm" aria-label="Redo" onclick={redoConfig} disabled={!redoStack.length}>
        {#snippet iconLeft()}<Redo2 size={15} strokeWidth={1.75} />{/snippet}
      </Button>
      <Button variant="ghost" size="sm" aria-label="Open command palette" onclick={openCommandPalette}>
        {#snippet iconLeft()}<CommandIcon size={15} strokeWidth={1.75} />{/snippet}
      </Button>
      <Button variant="ghost" size="sm" aria-label="Toggle theme" onclick={() => theme.toggle()}>
        {#snippet iconLeft()}
          {#if theme.value === "dark"}
            <Sun size={15} strokeWidth={1.75} />
          {:else}
            <Moon size={15} strokeWidth={1.75} />
          {/if}
        {/snippet}
      </Button>
      <span class="titlebar__divider" aria-hidden="true"></span>
      <Button variant="secondary" size="sm" onclick={() => refresh(activeTarget)} {loading}>
        {#snippet iconLeft()}<RefreshCw size={13} strokeWidth={2} />{/snippet}
        Refresh
      </Button>
      <Button
        variant="primary"
        size="sm"
        onclick={requestSave}
        loading={saving}
        disabled={!config || !isDirty || saving}
      >
        {#snippet iconLeft()}<Save size={13} strokeWidth={2} />{/snippet}
        Save{isDirty ? "" : ""}
      </Button>
    {/snippet}
  </Titlebar>

  <div class="app__body">
    <SidebarNav active={activeTab} dirty={isDirty} collapsed={sidebarCollapsed} onSelect={setActiveTab} />

    <section class="workspace">
      {#if error}
        <Card title="Error" tone="danger">
          <pre class="errbox">{error}</pre>
        </Card>
      {/if}

      {#if validationIssues.length}
        <Card title="Validation errors" tone="danger">
          <ul class="validation-list">
            {#each validationIssues as issue, i (`${issue.path}-${i}`)}
              <li><code>{issue.path}</code> {issue.message}</li>
            {/each}
          </ul>
        </Card>
      {/if}

      {#if config}
        <Card class="editor-card">
          <div class="editor">
            {#if activeTab === "settings"}
              <SettingsEditor {config} onChange={updateConfig} />
            {:else if activeTab === "agents"}
              <AgentsEditor {config} onChange={updateConfig} {fileScopeRoot} fileScopeKind={activeTarget} />
            {:else if activeTab === "providers"}
              <ProvidersEditor {config} onChange={updateConfig} />
            {:else if activeTab === "mcp"}
              <McpEditor {config} onChange={updateConfig} />
            {:else if activeTab === "permissions"}
              <PermissionsEditor {config} onChange={updateConfig} />
            {:else if activeTab === "commands"}
              <CommandsEditor {config} onChange={updateConfig} {fileScopeRoot} fileScopeKind={activeTarget} />
            {:else if activeTab === "plugins"}
              <PluginsEditor {config} onChange={updateConfig} />
            {/if}
          </div>
        </Card>
      {:else if !loading}
        <Card title="No config">
          <p class="muted">No config found at <code>{activePath}</code>. Click Refresh to check again.</p>
        </Card>
      {/if}
    </section>
  </div>

  <footer class="statusbar">
    <span class="statusbar__chip">
      {#if activeProject}
        <Folder size={11} strokeWidth={2} />
      {:else}
        <Globe size={11} strokeWidth={2} />
      {/if}
      {activeScopeLabel}
    </span>
    <span class="statusbar__path">{activePath ?? "No path"}</span>
    <span class="statusbar__sep" aria-hidden="true"></span>
    <span class={activeExists ? "statusbar__ok" : "statusbar__warn"}>
      {activeExists ? "config found" : "will be created"}
    </span>
    <span class="statusbar__sep" aria-hidden="true"></span>
    <span class:dirty={isDirty}>{isDirty ? "unsaved" : "saved"}</span>
    <span class="statusbar__sep" aria-hidden="true"></span>
    <span class="num">undo {undoStack.length} · redo {redoStack.length}</span>
    <span class="statusbar__spacer"></span>
    <span class="statusbar__version">v{version}</span>
  </footer>

  <Modal
    open={showSaveConfirm && pendingChanges.length > 0}
    title="Confirm save"
    description="Review the changes that will be written to disk."
    size="lg"
    onClose={() => {
      if (!saving) showSaveConfirm = false;
    }}
  >
    {#if pendingChanges.length > 0}
      {@const tabIndex = Math.min(activeDiffTab, pendingChanges.length - 1)}
      {@const current = pendingChanges[tabIndex]}
      <div class="diff-tabs" role="tablist" aria-label="Files to save">
        {#each pendingChanges as change, idx (change.path)}
          <button
            type="button"
            role="tab"
            aria-selected={tabIndex === idx}
            class="diff-tab"
            class:diff-tab--active={tabIndex === idx}
            onclick={() => (activeDiffTab = idx)}
          >
            <span class="diff-tab__label">{change.label}</span>
            <Badge tone={change.action === "delete" ? "danger" : change.action === "create" ? "accent" : "info"}>
              {change.action}
            </Badge>
          </button>
        {/each}
      </div>
      <p class="diff-path"><code>{current.path}</code></p>
      {#if current.action === "delete"}
        <p class="diff-deletion">This file will be deleted. A `.bak` copy will be kept next to it.</p>
      {/if}
      <DiffViewer before={current.beforeText} after={current.afterText} emptyLabel="Nothing to save." />
    {/if}

    {#snippet actions()}
      <Button variant="secondary" onclick={() => (showSaveConfirm = false)} disabled={saving}>Cancel</Button>
      <Button variant="primary" onclick={confirmSave} loading={saving} disabled={!isDirty}>
        {#snippet iconLeft()}<Save size={14} />{/snippet}
        Save changes
      </Button>
    {/snippet}
  </Modal>

  {#if showCommandPalette}
    <div
      class="palette-backdrop"
      role="presentation"
      onclick={(e) => {
        if (e.target === e.currentTarget) showCommandPalette = false;
      }}
      onkeydown={(e) => {
        if (e.key === "Escape") showCommandPalette = false;
      }}
    >
      <div class="palette" role="dialog" aria-modal="true" aria-labelledby="command-palette-title">
        <header class="palette__header">
          <Search size={15} strokeWidth={1.75} />
          <label id="command-palette-title" for="command-search" class="visually-hidden">Command palette</label>
          <input
            id="command-search"
            bind:this={commandInput}
            bind:value={commandQuery}
            placeholder="Type a command or section…"
            spellcheck="false"
            autocomplete="off"
            onkeydown={(event) => {
              if (event.key === "Enter" && shownPaletteActions[0]) void runPaletteAction(shownPaletteActions[0]);
            }}
          />
          <kbd class="palette__esc">esc</kbd>
        </header>
        <div class="palette__list">
          {#if shownPaletteActions.length}
            {#each shownPaletteActions as action (action.id)}
              <button
                type="button"
                class="palette__row"
                disabled={action.disabled}
                onclick={() => runPaletteAction(action)}
              >
                <span class="palette__row-body">
                  <strong>{action.label}</strong>
                  <small>{action.description}</small>
                </span>
                {#if action.shortcut}<kbd>{action.shortcut}</kbd>{/if}
              </button>
            {/each}
          {:else}
            <p class="palette__empty">No matching command.</p>
          {/if}
        </div>
      </div>
    </div>
  {/if}
</div>

<Toast />

<style>
  .app {
    height: 100vh;
    display: grid;
    grid-template-rows: var(--titlebar-height) 1fr var(--statusbar-height);
    overflow: hidden;
  }

  .app__body {
    min-height: 0;
    display: grid;
    grid-template-columns: auto 1fr;
    overflow: hidden;
  }

  .workspace {
    min-width: 0;
    height: 100%;
    padding: var(--space-5) var(--space-5) var(--space-4);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    overflow: auto;
  }

  /* ─── Brand & wordmark ────────────────────────────────────────────────── */

  .brand {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 28px;
    padding: 0 8px 0 4px;
    background: transparent;
    border: 0;
    border-radius: var(--radius-md);
    color: var(--text-primary);
    cursor: pointer;
    -webkit-app-region: no-drag;
  }
  .brand:hover {
    background: color-mix(in oklab, var(--bg-2) 70%, transparent);
  }
  .brand__mark {
    width: 22px;
    height: 22px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: 5px;
    background: linear-gradient(135deg, var(--accent), var(--accent-hover));
    color: var(--accent-text);
    font-family: var(--font-display);
    font-weight: 700;
    font-size: 13px;
    letter-spacing: -0.02em;
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.25),
      0 1px 2px rgba(0, 0, 0, 0.25);
  }
  .brand__name {
    font-family: var(--font-display);
    font-size: 13px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }
  .brand__sep {
    width: 1px;
    height: 14px;
    background: var(--border-default);
    margin: 0 var(--space-1);
  }

  /* ─── Scope picker (in titlebar) ──────────────────────────────────────── */

  .scope-picker {
    position: relative;
    display: inline-block;
  }

  .scope-trigger {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 8px;
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    color: var(--text-primary);
    cursor: pointer;
    font-family: var(--font-sans);
    font-size: 12px;
    font-weight: 500;
    -webkit-app-region: no-drag;
  }
  .scope-trigger:hover {
    background: color-mix(in oklab, var(--bg-2) 70%, transparent);
    border-color: var(--border-subtle);
  }
  .scope-trigger__label {
    color: var(--text-primary);
  }
  .scope-trigger__dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: var(--accent);
    box-shadow: var(--accent-glow);
  }

  .scope-menu {
    position: absolute;
    top: calc(100% + var(--space-1));
    left: 0;
    z-index: 30;
    min-width: 360px;
    max-width: 520px;
    padding: var(--space-1);
    background: var(--bg-1);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-overlay);
    display: flex;
    flex-direction: column;
    gap: 1px;
    animation: scope-menu-in var(--duration-normal) var(--ease-out-expo);
  }
  @keyframes scope-menu-in {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
    to {
      opacity: 1;
      transform: none;
    }
  }

  .scope-menu__row {
    display: flex;
    align-items: stretch;
    gap: 2px;
    border-radius: var(--radius-sm);
  }
  .scope-menu__row--active,
  .scope-menu__item--active {
    background: var(--bg-2);
  }
  .scope-menu__item {
    flex: 1;
    min-width: 0;
    display: grid;
    grid-template-columns: auto 1fr auto;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    background: transparent;
    border: 0;
    border-radius: var(--radius-sm);
    color: var(--text-primary);
    cursor: pointer;
    font-family: var(--font-sans);
    text-align: left;
  }
  .scope-menu__item:hover:not(:disabled) {
    background: var(--bg-2);
  }
  .scope-menu__item:disabled {
    cursor: not-allowed;
    opacity: 0.5;
  }
  .scope-menu__primary {
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .scope-menu__path {
    grid-column: 2 / -1;
    margin-top: 2px;
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    color: var(--text-tertiary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    direction: rtl;
    text-align: left;
  }
  .scope-menu__divider {
    height: 1px;
    margin: var(--space-1) 0;
    background: var(--border-subtle);
  }
  .scope-menu__remove {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    background: transparent;
    border: 0;
    border-radius: var(--radius-sm);
    color: var(--text-tertiary);
    cursor: pointer;
  }
  .scope-menu__remove:hover {
    background: var(--danger-muted);
    color: var(--danger);
  }

  /* ─── Titlebar dividers ───────────────────────────────────────────────── */

  .titlebar__divider {
    width: 1px;
    height: 18px;
    background: var(--border-default);
    margin: 0 var(--space-1);
  }

  /* ─── Workspace contents ──────────────────────────────────────────────── */

  .errbox {
    margin: 0;
    padding: var(--space-3) var(--space-4);
    background: var(--bg-0-opaque);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    line-height: 1.5;
    overflow: auto;
    max-height: 24rem;
    color: var(--danger);
  }

  .validation-list {
    margin: 0;
    padding-left: var(--space-4);
    color: var(--danger);
    font-size: var(--text-sm);
  }
  .validation-list li + li {
    margin-top: var(--space-1);
  }

  .muted {
    margin: 0;
    color: var(--text-tertiary);
    font-size: var(--text-sm);
  }

  code {
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    background: var(--bg-2);
    color: var(--text-primary);
    padding: 2px 6px;
    border-radius: var(--radius-sm);
  }

  .editor {
    padding: var(--space-4);
  }

  :global(.editor-card) {
    padding: 0;
  }

  /* ─── Statusbar ───────────────────────────────────────────────────────── */

  .statusbar {
    height: var(--statusbar-height);
    flex-shrink: 0;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: 0 var(--space-4);
    background: linear-gradient(180deg, rgba(255, 255, 255, 0), rgba(255, 255, 255, 0.015));
    border-top: 1px solid var(--border-subtle);
    color: var(--text-tertiary);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
  }
  .statusbar__chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--text-secondary);
    font-weight: 500;
  }
  .statusbar__path {
    min-width: 0;
    max-width: 360px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    direction: rtl;
    text-align: left;
    font-family: var(--font-mono);
    color: var(--text-tertiary);
  }
  .statusbar__sep {
    width: 1px;
    height: 10px;
    background: var(--border-subtle);
  }
  .statusbar__spacer {
    flex: 1;
  }
  .statusbar__ok {
    color: var(--success);
  }
  .statusbar__warn {
    color: var(--warning);
  }
  .statusbar .dirty {
    color: var(--accent);
    font-weight: 500;
  }
  .statusbar__version {
    font-family: var(--font-mono);
    color: var(--text-tertiary);
  }

  /* ─── Command palette ─────────────────────────────────────────────────── */

  .palette-backdrop {
    position: fixed;
    inset: 0;
    z-index: 50;
    display: grid;
    place-items: start center;
    padding-top: 12vh;
    background: color-mix(in oklab, black 50%, transparent);
    backdrop-filter: blur(8px) saturate(120%);
    -webkit-backdrop-filter: blur(8px) saturate(120%);
    animation: palette-in var(--duration-normal) var(--ease);
  }
  @keyframes palette-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .palette {
    position: relative;
    width: min(640px, calc(100% - var(--space-5) * 2));
    max-height: min(560px, 70vh);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bg-1);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow-overlay);
    animation: palette-pop var(--duration-slow) var(--ease-out-expo);
  }
  .palette::before {
    content: "";
    position: absolute;
    inset: 0 0 auto 0;
    height: 1px;
    background: var(--hairline-top);
    border-radius: var(--radius-xl) var(--radius-xl) 0 0;
    pointer-events: none;
  }
  @keyframes palette-pop {
    from {
      opacity: 0;
      transform: translateY(-6px) scale(0.985);
    }
    to {
      opacity: 1;
      transform: none;
    }
  }

  .palette__header {
    display: grid;
    grid-template-columns: auto 1fr auto;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-bottom: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }
  .palette__header input {
    min-width: 0;
    background: transparent;
    border: 0;
    color: var(--text-primary);
    font: inherit;
    font-size: var(--text-md);
    outline: none;
  }
  .palette__header input::placeholder {
    color: var(--text-tertiary);
  }
  .palette__esc {
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .palette__list {
    padding: var(--space-2);
    overflow: auto;
  }
  .palette__row {
    width: 100%;
    min-height: 48px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    background: transparent;
    border: 0;
    border-radius: var(--radius-md);
    color: var(--text-primary);
    cursor: pointer;
    font-family: var(--font-sans);
    text-align: left;
    transition: background-color var(--duration-fast) var(--ease);
  }
  .palette__row:hover:not(:disabled),
  .palette__row:focus-visible {
    background: var(--bg-2);
    outline: none;
  }
  .palette__row:disabled {
    cursor: not-allowed;
    opacity: 0.45;
  }
  .palette__row-body {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .palette__row-body strong {
    font-size: var(--text-sm);
    font-weight: 600;
    letter-spacing: -0.005em;
  }
  .palette__row-body small {
    color: var(--text-tertiary);
    font-size: var(--text-xs);
  }
  .palette__empty {
    margin: 0;
    padding: var(--space-5) var(--space-4);
    color: var(--text-tertiary);
    font-size: var(--text-sm);
    text-align: center;
  }

  kbd {
    flex-shrink: 0;
    padding: 2px 6px;
    background: var(--bg-2);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    color: var(--text-tertiary);
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    line-height: 1.4;
  }

  /* ─── Diff modal ──────────────────────────────────────────────────────── */

  .diff-tabs {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
    padding-bottom: var(--space-2);
    border-bottom: 1px solid var(--border-subtle);
  }
  .diff-tab {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-3);
    background: var(--bg-2);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
    cursor: pointer;
    font-family: var(--font-sans);
    font-size: var(--text-sm);
  }
  .diff-tab:hover {
    background: var(--bg-3);
    color: var(--text-primary);
  }
  .diff-tab--active {
    background: var(--bg-3);
    border-color: var(--accent);
    color: var(--text-primary);
  }
  .diff-tab__label {
    font-family: var(--font-mono);
    font-size: var(--text-xs);
  }
  .diff-path {
    margin: var(--space-2) 0 0;
    font-size: var(--text-xs);
    color: var(--text-tertiary);
  }
  .diff-deletion {
    margin: var(--space-2) 0;
    padding: var(--space-2) var(--space-3);
    background: var(--danger-muted);
    border-radius: var(--radius-sm);
    color: var(--text-primary);
    font-size: var(--text-sm);
  }

  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    margin: -1px;
    overflow: hidden;
    clip: rect(0, 0, 0, 0);
    white-space: nowrap;
    border: 0;
  }
</style>
