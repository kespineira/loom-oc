<script lang="ts">
  import "../app.css";
  import "$lib/stores/theme.svelte";
  import "$lib/stores/platform.svelte";

  let { children } = $props();
</script>

{@render children()}
