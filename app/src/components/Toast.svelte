<script lang="ts">
  import { ui } from "../lib/ui.svelte";
</script>

<div class="toasts">
  {#each ui.toasts as t (t.id)}
    <div class="toast glass" class:error={t.error}>{t.text}</div>
  {/each}
</div>

<style>
  .toasts { position: fixed; bottom: 18px; left: 50%; transform: translateX(-50%); display: flex; flex-direction: column; gap: 8px; z-index: 60; }
  .toast { padding: 10px 16px; border-radius: 14px; max-width: 560px; }
  .toast.error { box-shadow: inset 0 0 0 1px var(--bad), var(--shadow); }
</style>
