<script lang="ts">
  import type { Gallery } from "$lib/api/galleries";
  import type { ReadProgress } from "$lib/api/reader";
  import { t } from "$lib/i18n";
  import { thumbSrc } from "$lib/utils/thumb";
  import { categoryColor } from "$lib/utils/category";

  let {
    gallery,
    progress,
    onOpen,
    overrideImgSrc,
    noTagNav = false,
    deferOffscreen = false,
    compact = false,
  }: {
    gallery: Gallery;
    progress?: ReadProgress | null;
    onOpen?: (gallery: Gallery) => void;
    /** Override computed thumbnail src (e.g. for local galleries using convertFileSrc). */
    overrideImgSrc?: string;
    /** Disable tag-click navigation (e.g. local library context). */
    noTagNav?: boolean;
    /** Skip rendering work while off-screen (content-visibility). Only for
     *  NON-virtualized grids; inside VirtualGrid it causes rows to jump. */
    deferOffscreen?: boolean;
    /** Kept for callers; the card has one size (see utils/layout cardRowHeight). */
    compact?: boolean;
  } = $props();


  let imgSrc = $derived(overrideImgSrc ?? thumbSrc(gallery.thumb_path, gallery.thumb_url));
  let catColor = $derived(categoryColor(gallery.category));
  let langTag = $derived(
    gallery.tags.find(t => t.namespace === "language" && t.name !== "translated" && t.name !== "rewrite")?.name ?? null
  );
  let progressPct = $derived(
    progress && !progress.is_completed && progress.last_page_read > 0 && gallery.file_count > 0
      ? Math.min(100, ((progress.last_page_read + 1) / gallery.file_count) * 100)
      : 0
  );

  let imgLoaded = $state(false);
  let imgRetries = $state(0);
  let retrySuffix = $state("");
  const MAX_RETRIES = 3;

  // Append a cache-busting suffix on retry so Svelte sees a new src.
  let displaySrc = $derived(imgSrc ? imgSrc + retrySuffix : "");

  // Reset loaded state when the underlying src changes (e.g. thumb_path arrives).
  let prevImgSrc = $state(imgSrc);
  $effect(() => {
    if (imgSrc !== prevImgSrc) {
      prevImgSrc = imgSrc;
      imgLoaded = false;
      imgRetries = 0;
      retrySuffix = "";
    }
  });

  function handleClick() {
    onOpen?.(gallery);
  }

  function handleImgLoad() {
    imgLoaded = true;
  }

  // When a card is re-created while scrolling, the image is usually already in the
  // webview's memory cache and complete before onload is attached. Mark it loaded
  // immediately so it doesn't flash the skeleton and fade in again.
  function markIfComplete(node: HTMLImageElement) {
    if (node.complete && node.naturalWidth > 0) imgLoaded = true;
  }

  function handleImgError() {
    if (imgRetries < MAX_RETRIES && imgSrc) {
      imgRetries++;
      // Use reactive state for retry — don't touch the DOM directly.
      setTimeout(() => {
        retrySuffix = (imgSrc.includes("?") ? "&" : "?") + "_r=" + imgRetries;
      }, 1000 * imgRetries);
    }
  }
</script>

<div
  class="gallery-card"
  class:defer-offscreen={deferOffscreen}
  onclick={handleClick}
  role="button"
  tabindex="0"
  onkeydown={(e) => { if (e.key === 'Enter') handleClick(); }}
>
  <div class="cover">
    <div class="thumb-skeleton" class:hidden={imgLoaded}></div>
    {#if displaySrc}
      <img src={displaySrc} alt="" decoding="async" draggable="false" class:loaded={imgLoaded} use:markIfComplete onload={handleImgLoad} onerror={handleImgError} />
    {/if}
    {#if progress?.is_completed}
      <span class="badge" title={$t("gallery.done")}>
        <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>
        {$t("gallery.done")}
      </span>
    {/if}
    {#if progressPct > 0}
      <div class="read-progress" title="{(progress?.last_page_read ?? 0) + 1} / {gallery.file_count}">
        <div style="width:{progressPct}%"></div>
      </div>
    {/if}
  </div>
  <div class="info">
    <h3 class="title" title={gallery.title}>{gallery.title}</h3>
    <div class="meta">
      <span class="cat" style="--cat:{catColor}">{gallery.category}</span>
      <span class="sep">·</span>
      <span class="num">{gallery.file_count}p</span>
      {#if gallery.rating > 0}
        <span class="sep">·</span>
        <span class="num rating">★ {gallery.rating.toFixed(1)}</span>
      {/if}
      {#if langTag}
        <span class="lang">{langTag.slice(0, 2).toUpperCase()}</span>
      {/if}
    </div>
  </div>
</div>

<style>
  /* Poster-first card: no box around it. The cover is the card; the text
     below is plain. Heights MUST match utils/layout.ts cardRowHeight:
     cover (3:4 of the column width) + 68px info. */
  .gallery-card {
    display: flex;
    flex-direction: column;
    height: 100%;
    cursor: pointer;
    contain: layout style;
    border-radius: var(--radius-md);
    -webkit-user-select: none;
    user-select: none;
    outline-offset: 3px;
  }

  .gallery-card.defer-offscreen {
    content-visibility: auto;
    contain-intrinsic-size: auto 320px;
  }

  .cover {
    position: relative;
    width: 100%;
    aspect-ratio: 3 / 4;
    flex: none;
    overflow: hidden;
    border-radius: var(--radius-md);
    background: var(--bg-tertiary);
    box-shadow: var(--shadow-sm);
    transition: transform 0.18s var(--ease-out), box-shadow 0.18s var(--ease-out);
  }

  /* A hairline inside the cover keeps pale covers from melting into the page. */
  .cover::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
    box-shadow: inset 0 0 0 1px rgba(0, 0, 0, 0.08);
    pointer-events: none;
  }
  :global(:root[data-theme="dark"]) .cover::after {
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.05);
  }

  .cover img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    opacity: 0;
    transition: opacity 0.2s ease;
  }
  .cover img.loaded { opacity: 1; }

  .thumb-skeleton {
    width: 100%;
    height: 100%;
    background: var(--bg-tertiary);
    animation: skeleton-pulse 1.8s ease-in-out infinite;
  }
  .thumb-skeleton.hidden { animation: none; opacity: 0; }
  @keyframes skeleton-pulse {
    0%, 100% { opacity: 0.55; }
    50% { opacity: 1; }
  }

  .badge {
    position: absolute;
    top: 6px;
    right: 6px;
    z-index: 1;
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 2px 6px;
    border-radius: 4px;
    font-size: 10.5px;
    font-weight: 600;
    color: #fff;
    background: rgba(0, 0, 0, 0.62);
  }

  .read-progress {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 3px;
    background: rgba(0, 0, 0, 0.45);
    z-index: 1;
  }
  .read-progress > div {
    height: 100%;
    background: var(--accent);
  }

  .info {
    height: 68px;
    flex: none;
    padding: 8px 2px 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
    overflow: hidden;
  }

  .title {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
    line-height: 1.35;
    color: var(--text-primary);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }

  .meta {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    font-size: 11.5px;
    line-height: 16px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
  }
  .cat {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-secondary);
  }
  .cat::before {
    content: "";
    width: 7px;
    height: 7px;
    border-radius: 2px;
    flex-shrink: 0;
    background: var(--cat);
  }
  .sep { opacity: 0.6; }
  .num { font-variant-numeric: tabular-nums; flex-shrink: 0; }
  .rating { color: var(--text-secondary); }
  .lang {
    margin-left: auto;
    flex-shrink: 0;
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.02em;
  }

  @media (hover: hover) {
    .gallery-card:hover .cover {
      transform: translateY(-2px);
      box-shadow: var(--shadow-card-hover);
    }
  }
  .gallery-card:active .cover {
    transform: scale(0.985);
  }
</style>
