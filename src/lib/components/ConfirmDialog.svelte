<script lang="ts">
  import { fade, scale } from "svelte/transition";
  import { confirmRequest } from "$lib/stores/dialog";
  import { t } from "$lib/i18n";

  let confirmBtn: HTMLButtonElement | undefined = $state();

  function close(ok: boolean) {
    const req = $confirmRequest;
    $confirmRequest = null;
    req?.resolve(ok);
  }

  function onKeydown(e: KeyboardEvent) {
    if (!$confirmRequest) return;
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopImmediatePropagation();
      close(false);
    } else if (e.key === "Enter") {
      e.preventDefault();
      e.stopImmediatePropagation();
      close(true);
    }
  }

  $effect(() => {
    if ($confirmRequest && confirmBtn) confirmBtn.focus();
  });
</script>

<svelte:window onkeydowncapture={onKeydown} />

{#if $confirmRequest}
  {@const req = $confirmRequest}
  <div class="backdrop" transition:fade={{ duration: 120 }} onclick={() => close(false)} role="presentation"></div>
  <div class="dialog" role="alertdialog" aria-modal="true" aria-labelledby="confirm-title" transition:scale={{ start: 0.96, duration: 140 }}>
    <h3 id="confirm-title">{req.title}</h3>
    {#if req.message}<p>{req.message}</p>{/if}
    <div class="buttons">
      <button class="btn" onclick={() => close(false)}>{req.cancelLabel ?? $t("common.cancel")}</button>
      <button class="btn primary" class:danger={req.danger} bind:this={confirmBtn} onclick={() => close(true)}>
        {req.confirmLabel ?? $t("common.confirm")}
      </button>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.45);
    z-index: 1900;
  }
  .dialog {
    position: fixed;
    left: 50%;
    top: 50%;
    translate: -50% -50%;
    z-index: 1901;
    width: min(400px, calc(100vw - 32px));
    background: var(--bg-primary);
    border: 1px solid var(--border-strong);
    border-radius: 16px;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.35);
    padding: 22px 22px 18px;
  }
  h3 { margin: 0 0 8px; font-size: 16px; color: var(--text-primary); }
  p { margin: 0; font-size: 13.5px; line-height: 1.5; color: var(--text-secondary); }
  .buttons { display: flex; justify-content: flex-end; gap: 8px; margin-top: 20px; }
  .btn {
    border: 1px solid var(--border-strong);
    background: var(--bg-secondary);
    color: var(--text-primary);
    font-size: 13px;
    font-weight: 500;
    padding: 8px 16px;
    border-radius: 10px;
    cursor: pointer;
  }
  .btn.primary { background: var(--accent); border-color: var(--accent); color: #fff; }
  .btn.primary.danger { background: var(--red); border-color: var(--red); }
  .btn:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  @media (hover: hover) {
    .btn:hover { filter: brightness(1.08); }
  }
</style>
