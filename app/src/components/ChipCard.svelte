<script lang="ts">
  import { store } from "../lib/store.svelte";
  const s = $derived(store.system);
</script>

<div class="chip">
  <div class="name">{s?.chip?.name ?? (s?.soc ? s.soc.toUpperCase() : "Apple silicon")}</div>
  {#if s?.soc}
    <div class="mono cd">
      {s.soc.toUpperCase()}{s.chip?.codename ? ` “${s.chip.codename}”` : ""}{s.chip?.process ? ` · ${s.chip.process}` : ""}{s.chip?.transistors_b ? ` · ${s.chip.transistors_b} B transistors` : ""}
    </div>
  {/if}
  {#if s?.board}<div class="mono cd">{s.board_facts?.model ?? "Mac"} · {s.board.toUpperCase()}</div>{/if}
</div>

<style>
  .chip { border-radius: 16px; padding: 12px; margin-bottom: 6px; background: var(--glass); box-shadow: inset 0 1px 0 var(--edge), inset 0 0 0 1px var(--hair); }
  .name { font-size: 20px; font-weight: 700; letter-spacing: -0.02em; color: var(--text); }
  .cd { font-size: 10.5px; line-height: 1.6; color: var(--dim); }
</style>
