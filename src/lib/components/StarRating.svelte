<script lang="ts">
  /** Five stars filled to `value` (0–5), with partial fill for fractions. */
  let { value = 0, size = 12 }: { value?: number; size?: number } = $props();
  let pct = $derived(Math.max(0, Math.min(5, value)) / 5 * 100);
</script>

<span class="stars" style="--size:{size}px" role="img" aria-label="{value.toFixed(1)} / 5">
  <span class="base">★★★★★</span>
  <span class="fill" style="width:{pct}%">★★★★★</span>
</span>

<style>
  .stars {
    position: relative;
    display: inline-block;
    font-size: var(--size);
    line-height: 1;
    letter-spacing: 1px;
    white-space: nowrap;
    vertical-align: -1px;
  }
  .base { color: var(--border-strong); }
  .fill {
    position: absolute;
    inset: 0 auto 0 0;
    overflow: hidden;
    color: var(--yellow);
  }
</style>
