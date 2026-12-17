<script lang="ts">
  import { onMount, onDestroy, tick, untrack } from "svelte";

  // Footer is rendered as an extra row with a small fixed height (not the full rowStride).
  const FOOTER_HEIGHT = 64;

  let {
    items,
    rowHeight,
    columnMinWidth,
    gap = 0,
    buffer = 8,
    onScrollNearEnd,
    onVisibleRangeChanged,
    scrollEndThreshold = 200,
    recheckTrigger = 0,
    initialScrollTop = 0,
    onScrollPositionChange,
    children,
    footer,
    padX = 32,
    padY = 32,
  }: {
    items: any[];
    /** Row height in px, or a function of the actual (stretched) column width.
     *  Cards whose height depends on their width (aspect-ratio thumbnails) MUST
     *  use the function form, otherwise rows drift and the grid jumps on scroll. */
    rowHeight: number | ((columnWidth: number) => number);
    columnMinWidth: number;
    gap?: number;
    buffer?: number;
    onScrollNearEnd?: () => void;
    onVisibleRangeChanged?: (startIndex: number, endIndex: number) => void;
    scrollEndThreshold?: number;
    recheckTrigger?: number;
    /** Scroll offset to restore on mount (e.g. when returning to a page). */
    initialScrollTop?: number;
    /** Called (rAF-throttled) with the current scrollTop. */
    onScrollPositionChange?: (scrollTop: number) => void;
    children: (item: any, index: number) => any;
    footer?: () => any;
    /** Horizontal padding of the grid (applied inline, so math and CSS match). */
    padX?: number;
    /** Padding above the first row / below the footer. */
    padY?: number;
  } = $props();

  const PAD_X = $derived(padX);
  const PAD_Y = $derived(padY);

  let container: HTMLDivElement | undefined = $state(undefined);
  let scrollTop = $state(0);
  let containerWidth = $state(0);
  let containerHeight = $state(0);

  let gridWidth = $derived(Math.max(0, containerWidth - PAD_X * 2));
  let columns = $derived(Math.max(1, Math.floor((gridWidth + gap) / (columnMinWidth + gap))));
  // Real column width after the 1fr stretch. Used to size rows exactly.
  let columnWidth = $derived(Math.max(1, (gridWidth - gap * (columns - 1)) / columns));
  // Integer row height so rows never accumulate sub-pixel drift.
  let resolvedRowHeight = $derived(
    Math.max(1, Math.round(typeof rowHeight === "function" ? rowHeight(columnWidth) : rowHeight))
  );
  // Number of rows containing actual data items.
  let dataRows = $derived(Math.ceil(items.length / columns));
  let rowStride = $derived(resolvedRowHeight + gap);
  // Total virtual rows: data rows + 1 footer row (when footer snippet provided).
  let totalRows = $derived(dataRows + (footer ? 1 : 0));
  // Total spacer height: data rows at full rowStride + optional small footer + padding.
  let spacerHeight = $derived.by(() => {
    if (dataRows === 0 && !footer) return 0;
    const dataHeight = dataRows > 0 ? dataRows * rowStride - gap : 0;
    const footerH = footer ? FOOTER_HEIGHT + gap : 0;
    return dataHeight + footerH + PAD_Y * 2;
  });

  let adjustedScrollTop = $derived(Math.max(0, scrollTop - PAD_Y));
  let startRow = $derived(Math.max(0, Math.floor(adjustedScrollTop / rowStride) - buffer));
  let endRow = $derived(Math.min(totalRows, Math.ceil((adjustedScrollTop + containerHeight) / rowStride) + buffer));

  let dataStartIdx = $derived(Math.min(startRow, dataRows) * columns);
  let dataEndIdx = $derived(Math.min(items.length, Math.min(endRow, dataRows) * columns));

  // Visible data items (excludes the footer row — that's handled separately in the template).
  let visibleItems = $derived.by(() => {
    const result: { item: any; index: number }[] = [];
    for (let i = dataStartIdx; i < dataEndIdx; i++) {
      result.push({ item: items[i], index: i });
    }
    return result;
  });

  // Notify parent about visible range changes (for viewport-driven thumbnail loading).
  // Only the range values are tracked here; the callback runs untracked so that
  // whatever stores the parent reads inside it do not re-trigger this effect.
  let lastStart = -1;
  let lastEnd = -1;
  let lastItems: any[] | null = null;
  let lastTrigger = -1;
  $effect(() => {
    const s = dataStartIdx;
    const e = dataEndIdx;
    const list = items; // re-notify when the list itself changes (e.g. new thumbs needed)
    const trig = recheckTrigger; // re-notify on parent-requested rechecks (thumb retries)
    if (!onVisibleRangeChanged) return;
    if (s === lastStart && e === lastEnd && list === lastItems && trig === lastTrigger) return;
    lastStart = s;
    lastEnd = e;
    lastItems = list;
    lastTrigger = trig;
    untrack(() => onVisibleRangeChanged?.(s, e));
  });

  // Is the footer row within the visible range?
  let footerVisible = $derived(footer != null && endRow > dataRows && startRow <= dataRows);
  // Footer Y position: sits right after the last data row.
  let footerY = $derived((dataRows > 0 ? dataRows * rowStride - gap : 0) + gap + PAD_Y);

  let offsetY = $derived(Math.min(startRow, dataRows) * rowStride + PAD_Y);

  // Recheck scroll proximity after items change or sync completes.
  // Captures scroll position synchronously (before Svelte updates the spacer height),
  // then uses double-rAF to measure the DOM after layout.
  $effect(() => {
    void items.length;
    void recheckTrigger;
    if (!container || !onScrollNearEnd) return;
    // Snapshot the distance NOW (before layout update) to detect if the user
    // was at/near the bottom before the append.
    const snapshotDist = Math.ceil(container.scrollHeight - container.scrollTop - container.clientHeight);
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        if (!container || !onScrollNearEnd) return;
        const distFromBottom = Math.ceil(container.scrollHeight - container.scrollTop - container.clientHeight);
        if (distFromBottom <= scrollEndThreshold || snapshotDist <= scrollEndThreshold) {
          onScrollNearEnd();
        }
      });
    });
  });

  let observer: ResizeObserver | null = null;

  onMount(() => {
    if (!container) return;
    containerWidth = container.clientWidth;
    containerHeight = container.clientHeight;

    observer = new ResizeObserver((entries) => {
      for (const entry of entries) {
        containerWidth = entry.contentRect.width;
        containerHeight = entry.contentRect.height;
      }
    });
    observer.observe(container);

    if (initialScrollTop > 0) {
      // Wait for the spacer to be laid out at its full height before restoring.
      tick().then(() => {
        if (!container) return;
        container.scrollTop = initialScrollTop;
        scrollTop = container.scrollTop;
      });
    }
  });

  onDestroy(() => {
    observer?.disconnect();
    if (rafId) cancelAnimationFrame(rafId);
  });

  let rafId = 0;

  function handleScroll(e: Event) {
    if (rafId) return;
    const target = e.currentTarget as HTMLElement;
    rafId = requestAnimationFrame(() => {
      rafId = 0;
      scrollTop = target.scrollTop;
      onScrollPositionChange?.(scrollTop);

      if (onScrollNearEnd) {
        const distFromBottom = Math.ceil(target.scrollHeight - target.scrollTop - target.clientHeight);
        if (distFromBottom <= scrollEndThreshold) {
          onScrollNearEnd();
        }
      }
    });
  }
</script>

<div class="virtual-grid-scroll" bind:this={container} onscroll={handleScroll}>
  <div class="virtual-grid-spacer" style="height:{spacerHeight}px">
    <div
      class="virtual-grid-visible"
      style="padding:0 {PAD_X}px;transform:translateY({offsetY}px);grid-template-columns:repeat({columns}, minmax(0, 1fr));grid-auto-rows:{resolvedRowHeight}px;gap:{gap}px"
    >
      {#each visibleItems as { item, index } (item?.gid ?? index)}
        {@render children(item, index)}
      {/each}
    </div>
    {#if footerVisible && footer}
      <div class="virtual-grid-footer" style="transform:translateY({footerY}px);height:{FOOTER_HEIGHT}px">
        {@render footer()}
      </div>
    {/if}
  </div>
</div>

<style>
  .virtual-grid-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    contain: strict;
    overscroll-behavior: contain;
  }

  .virtual-grid-spacer {
    position: relative;
    width: 100%;
  }

  .virtual-grid-visible {
    display: grid;
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    will-change: transform;
  }

  /* Each cell fills its fixed-height row exactly. */
  .virtual-grid-visible > :global(*) {
    min-width: 0;
    min-height: 0;
  }

  .virtual-grid-footer {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    display: flex;
    justify-content: center;
    align-items: center;
    will-change: transform;
  }
</style>
