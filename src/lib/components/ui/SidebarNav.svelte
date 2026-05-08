<script lang="ts">
  import { Settings, Bot, Plug, Server, ShieldCheck, Terminal, Puzzle } from "lucide-svelte";

  type Section = {
    id: string;
    label: string;
    description: string;
    /** All lucide-svelte icons share the same component shape, so we pin the
     * type to one of the imports rather than reaching for `Component`. */
    icon: typeof Settings;
  };

  type Props = {
    active: string;
    dirty?: boolean;
    collapsed?: boolean;
    onSelect: (section: string) => void;
  };

  let { active, dirty = false, collapsed = false, onSelect }: Props = $props();

  const sections: Section[] = [
    { id: "settings", label: "Settings", description: "Shell, logs, server", icon: Settings },
    { id: "agents", label: "Agents", description: "Models and prompts", icon: Bot },
    { id: "providers", label: "Providers", description: "Custom model APIs", icon: Plug },
    { id: "mcp", label: "MCP", description: "Local and remote tools", icon: Server },
    { id: "permissions", label: "Permissions", description: "Tool access policy", icon: ShieldCheck },
    { id: "commands", label: "Commands", description: "Reusable prompts", icon: Terminal },
    { id: "plugins", label: "Plugins", description: "Loaded extensions", icon: Puzzle },
  ];
</script>

<nav class="sidebar" class:is-collapsed={collapsed} aria-label="Configuration sections">
  {#if !collapsed}
    <div class="sidebar__header">Configuration</div>
  {/if}

  <div class="sidebar__sections">
    {#each sections as section (section.id)}
      {@const Icon = section.icon}
      {@const isActive = active === section.id}
      <button
        type="button"
        class="sidebar__item"
        class:active={isActive}
        onclick={() => onSelect(section.id)}
        title={collapsed ? section.label : undefined}
        aria-current={isActive ? "page" : undefined}
      >
        <span class="sidebar__rail" aria-hidden="true"></span>
        <span class="sidebar__icon" aria-hidden="true">
          <Icon size={16} strokeWidth={1.75} />
        </span>
        {#if !collapsed}
          <span class="sidebar__body">
            <span class="sidebar__label">{section.label}</span>
            <span class="sidebar__description">{section.description}</span>
          </span>
          {#if isActive && dirty}
            <span class="sidebar__dot" aria-label="Unsaved changes"></span>
          {/if}
        {/if}
      </button>
    {/each}
  </div>
</nav>

<style>
  .sidebar {
    width: var(--sidebar-width);
    min-width: var(--sidebar-width);
    height: 100%;
    padding: var(--space-3) var(--space-2);
    border-right: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    /* Sidebar reads through the macOS vibrancy material — no solid fill. */
    background: transparent;
  }

  .sidebar.is-collapsed {
    width: 56px;
    min-width: 56px;
    padding-inline: var(--space-1);
  }

  .sidebar__header {
    padding: var(--space-2) var(--space-3);
    color: var(--text-tertiary);
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  .sidebar__sections {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .sidebar__item {
    position: relative;
    min-height: 34px;
    display: grid;
    grid-template-columns: 3px 16px 1fr auto;
    column-gap: var(--space-3);
    align-items: center;
    padding: 6px var(--space-3);
    background: transparent;
    border: 0;
    border-radius: var(--radius-md);
    color: var(--text-secondary);
    cursor: pointer;
    font-family: var(--font-sans);
    text-align: left;
    transition:
      background-color var(--duration-fast) var(--ease),
      color var(--duration-fast) var(--ease);
  }

  .is-collapsed .sidebar__item {
    grid-template-columns: 3px 1fr;
    padding: 6px var(--space-2);
    justify-items: center;
  }
  .is-collapsed .sidebar__rail {
    grid-column: 1;
  }
  .is-collapsed .sidebar__icon {
    grid-column: 2;
  }

  .sidebar__rail {
    width: 3px;
    height: 16px;
    border-radius: 2px;
    background: transparent;
    transition:
      background-color var(--duration-normal) var(--ease-out-expo),
      transform var(--duration-normal) var(--ease-out-expo);
  }

  .sidebar__icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    color: var(--text-tertiary);
    transition: color var(--duration-fast) var(--ease);
  }

  .sidebar__body {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }

  .sidebar__label {
    font-size: var(--text-sm);
    font-weight: 500;
    line-height: 1.25;
    letter-spacing: -0.005em;
  }

  .sidebar__description {
    font-size: 10.5px;
    color: var(--text-tertiary);
    letter-spacing: 0;
  }

  .sidebar__item:hover {
    background: color-mix(in oklab, var(--bg-2) 60%, transparent);
    color: var(--text-primary);
  }
  .sidebar__item:hover .sidebar__icon {
    color: var(--text-secondary);
  }

  .sidebar__item.active {
    background: color-mix(in oklab, var(--bg-2) 80%, transparent);
    color: var(--text-primary);
  }
  .sidebar__item.active .sidebar__icon {
    color: var(--accent);
  }
  .sidebar__item.active .sidebar__rail {
    background: var(--accent);
  }

  .sidebar__dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: var(--accent);
    box-shadow: var(--accent-glow);
  }

  /* Focus only visible via keyboard — clicking shouldn't draw a ring. */
  .sidebar__item:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
</style>
