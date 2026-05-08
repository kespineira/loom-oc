<script lang="ts">
  import type { Snippet } from "svelte";
  import { onMount } from "svelte";

  type Props = {
    open: boolean;
    title?: string;
    description?: string;
    onClose: () => void;
    children?: Snippet;
    actions?: Snippet;
    size?: "md" | "lg";
  };

  let { open, title, description, onClose, children, actions, size = "md" }: Props = $props();

  let dialog = $state<HTMLDivElement | null>(null);

  function onKeydown(e: KeyboardEvent) {
    if (!open) return;
    if (e.key === "Escape") {
      e.preventDefault();
      onClose();
    }
  }

  onMount(() => {
    window.addEventListener("keydown", onKeydown);
    return () => window.removeEventListener("keydown", onKeydown);
  });

  $effect(() => {
    if (open && dialog) {
      dialog.focus();
    }
  });

  function onBackdropClick(e: MouseEvent) {
    if (e.target === e.currentTarget) onClose();
  }
</script>

{#if open}
  <div class="modal-backdrop" role="presentation" onclick={onBackdropClick}>
    <div
      bind:this={dialog}
      class="modal modal--{size}"
      role="dialog"
      aria-modal="true"
      aria-labelledby={title ? "modal-title" : undefined}
      tabindex="-1"
    >
      {#if title || description}
        <header class="modal__header">
          {#if title}<h2 id="modal-title" class="modal__title">{title}</h2>{/if}
          {#if description}<p class="modal__description">{description}</p>{/if}
        </header>
      {/if}
      {#if children}
        <div class="modal__body">{@render children()}</div>
      {/if}
      {#if actions}
        <footer class="modal__actions">{@render actions()}</footer>
      {/if}
    </div>
  </div>
{/if}

<style>
  .modal-backdrop {
    position: fixed;
    inset: 0;
    background: color-mix(in oklab, black 55%, transparent);
    backdrop-filter: blur(8px) saturate(120%);
    -webkit-backdrop-filter: blur(8px) saturate(120%);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-5);
    z-index: 200;
    animation: backdrop-in var(--duration-slow) var(--ease);
  }

  .modal {
    position: relative;
    background: var(--bg-1);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow-overlay);
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    padding: var(--space-5);
    max-height: calc(100vh - var(--space-10));
    width: 100%;
    animation: modal-in var(--duration-slow) var(--ease-out-expo);
    outline: none;
  }

  .modal::before {
    content: "";
    position: absolute;
    inset: 0 0 auto 0;
    height: 1px;
    background: var(--hairline-top);
    border-radius: var(--radius-xl) var(--radius-xl) 0 0;
    pointer-events: none;
  }

  .modal--md {
    max-width: 560px;
  }

  .modal--lg {
    max-width: 880px;
  }

  .modal__header {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .modal__title {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
    color: var(--text-primary);
    line-height: var(--leading-tight);
  }

  .modal__description {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .modal__body {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }

  .modal__actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }

  @keyframes backdrop-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  @keyframes modal-in {
    from {
      opacity: 0;
      transform: scale(0.96);
    }
    to {
      opacity: 1;
      transform: scale(1);
    }
  }
</style>
