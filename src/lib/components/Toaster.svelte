<script lang="ts">
  import { fly, fade } from "svelte/transition";
  import { flip } from "svelte/animate";
  import { toasts, dismissToast } from "$lib/stores/toast";
  import { deviceClass } from "$lib/stores/ui";
</script>

<!-- On phone, toasts sit above the bottom tab bar. -->
<div class="toaster" aria-live="polite" style="--toast-offset: {$deviceClass === 'phone' ? '64px' : '0px'}">
  {#each $toasts as t (t.id)}
    <div
      class="toast {t.kind}"
      role={t.kind === "error" ? "alert" : "status"}
      in:fly={{ y: 16, duration: 180 }}
      out:fade={{ duration: 140 }}
      animate:flip={{ duration: 180 }}
    >
      <span class="dot" aria-hidden="true"></span>
      <span class="msg">{t.message}</span>
      {#if t.action}
        <button class="action" onclick={() => { t.action?.run(); dismissToast(t.id); }}>{t.action.label}</button>
      {/if}
      <button class="close" aria-label="Dismiss" onclick={() => dismissToast(t.id)}>
        <svg width="12" height="12" viewBox="0 0 12 12"><path d="M3 3l6 6M9 3l-6 6" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>
      </button>
    </div>
  {/each}
</div>

<style>
  .toaster {
    position: fixed;
    left: 50%;
    bottom: calc(20px + var(--toast-offset, 0px) + env(safe-area-inset-bottom, 0px));
    transform: translateX(-50%);
    z-index: 2000;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    pointer-events: none;
    width: max-content;
    max-width: min(520px, calc(100vw - 24px));
  }
  .toast {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 10px 10px 14px;
    border-radius: 12px;
    background: color-mix(in srgb, var(--bg-elevated) 92%, transparent);
    backdrop-filter: blur(14px) saturate(1.4);
    -webkit-backdrop-filter: blur(14px) saturate(1.4);
    border: 1px solid var(--border-strong);
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.28);
    color: var(--text-primary);
    font-size: 13px;
    line-height: 1.35;
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
    background: var(--accent);
  }
  .toast.success .dot { background: var(--green); }
  .toast.error .dot { background: var(--red); }
  .msg { overflow-wrap: anywhere; }
  .action {
    border: none;
    background: var(--accent-subtle);
    color: var(--accent);
    font-weight: 600;
    font-size: 12px;
    padding: 5px 10px;
    border-radius: 8px;
    cursor: pointer;
    white-space: nowrap;
  }
  .close {
    border: none;
    background: transparent;
    color: var(--text-muted);
    width: 24px;
    height: 24px;
    border-radius: 6px;
    display: grid;
    place-items: center;
    cursor: pointer;
    flex-shrink: 0;
  }
  @media (hover: hover) {
    .close:hover { background: var(--bg-hover); color: var(--text-primary); }
    .action:hover { filter: brightness(1.1); }
  }
</style>
