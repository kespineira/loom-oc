<script lang="ts">
  import type { Snippet } from "svelte";

  type Props = {
    /** Inline brand / wordmark and any leading metadata (scope picker, etc). */
    leading?: Snippet;
    /** Trailing toolbar — buttons, theme toggle, save. */
    trailing?: Snippet;
  };

  let { leading, trailing }: Props = $props();
</script>

<!--
  `data-tauri-drag-region="deep"` makes the whole subtree act as a drag
  region. Tauri 2's drag handler still skips clickable tags (button, a,
  input, select, textarea, label, summary) and elements with an
  interactive `role`, so the toolbar buttons and the scope picker keep
  receiving clicks. The bare attribute only fires drag when the click
  target IS that exact element — that's why a parent-only attribute
  doesn't propagate to gaps between flex children.
-->
<header class="titlebar" data-tauri-drag-region="deep">
  <div class="titlebar__leading">
    {#if leading}{@render leading()}{/if}
  </div>
  <div class="titlebar__drag" aria-hidden="true"></div>
  <div class="titlebar__trailing">
    {#if trailing}{@render trailing()}{/if}
  </div>
</header>

<style>
  .titlebar {
    /* Sits above the sidebar+main split. The leading-pad token reserves space
       for macOS traffic lights overlay; on other platforms it collapses to 0. */
    height: var(--titlebar-height);
    flex-shrink: 0;
    display: grid;
    grid-template-columns: auto 1fr auto;
    align-items: center;
    gap: var(--space-3);
    padding: 0 var(--space-3) 0 calc(var(--titlebar-leading-pad) + var(--space-3));
    background: linear-gradient(180deg, rgba(255, 255, 255, 0.025), rgba(255, 255, 255, 0));
    border-bottom: 1px solid var(--border-subtle);
    -webkit-user-select: none;
    user-select: none;
  }

  .titlebar__leading,
  .titlebar__trailing {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .titlebar__drag {
    height: 100%;
    min-width: var(--space-4);
  }

  /* When the OS theme is light, drop the bright top sheen — it reads as a
     gradient/seam instead of a polished hairline. */
  :global([data-theme="light"]) .titlebar {
    background: linear-gradient(180deg, rgba(0, 0, 0, 0.015), rgba(0, 0, 0, 0));
  }
</style>
