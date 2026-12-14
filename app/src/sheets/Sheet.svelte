<script lang="ts">
  import type { Snippet } from "svelte";
  import { ui } from "../lib/ui.svelte";
  let { title, children, footer, wide = false }: { title: string; children: Snippet; footer?: Snippet; wide?: boolean } = $props();
  const close = () => (ui.sheet = null);
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && close()} />
<div class="scrim" onclick={close} role="presentation"></div>
<div class="sheet glass" class:wide role="dialog" aria-label={title}>
  <header><h2>{title}</h2><button class="round glass" aria-label="Close" onclick={close}>✕</button></header>
  <div class="body">{@render children()}</div>
  {#if footer}<footer>{@render footer()}</footer>{/if}
</div>

<style>
  .scrim { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.25); z-index: 40; }
  .sheet { position: fixed; top: 20px; right: 20px; bottom: 20px; width: 620px; max-width: calc(100vw - 40px); z-index: 41; border-radius: 24px; display: flex; flex-direction: column; animation: in 0.22s ease-out; }
  .sheet.wide { width: 920px; }
  @keyframes in { from { transform: translateX(30px); opacity: 0; } }
  header { display: flex; align-items: center; justify-content: space-between; padding: 14px 16px 6px 20px; }
  h2 { margin: 0; font-size: 17px; }
  .body { flex: 1; overflow-y: auto; padding: 6px 20px 16px; min-height: 0; }
  footer { display: flex; justify-content: flex-end; align-items: center; gap: 10px; padding: 12px 20px; border-top: 1px solid var(--hair); }
</style>
