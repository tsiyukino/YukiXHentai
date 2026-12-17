<script lang="ts">
  import { t } from "$lib/i18n";
  import Slider from "./Slider.svelte";
  import FavoriteDialog from "./FavoriteDialog.svelte";
  import LocalMetadataEditor from "./LocalMetadataEditor.svelte";
  import StarRating from "./StarRating.svelte";

  // When true, renders as a full-page inline element (no fixed overlay, no animation).
  // When false (default), renders as fixed side-panel overlay.
  let { fullPage = false }: { fullPage?: boolean } = $props();
  import { detailGallery, detailOpenedAsLocal } from "$lib/stores/detail";
  import { readerGallery, readerPage, readerSessionId, readerSourceGallery } from "$lib/stores/reader";
  import { detailExpanded, detailPreviewSize, libraryRefreshTick, deviceClass } from "$lib/stores/ui";
  import { thumbSrc } from "$lib/utils/thumb";
  import { categoryColor } from "$lib/utils/category";
  import { onDestroy, untrack } from "svelte";
  import { get } from "svelte/store";
  import { getFavoriteStatus, folderColor } from "$lib/api/favorites";
  import { submitDownloadQueue, deleteLocalGallery, syncLocalGallery } from "$lib/api/library";
  import {
    getReadProgress,
    startReadingSession,
    fetchGalleryMetadata,
    getDetailPreviewSize,
    setDetailPreviewSize,
  } from "$lib/api/reader";
  import type { Gallery } from "$lib/api/galleries";
  import { openGallerySession, releaseGallerySession, type GallerySession } from "$lib/stores/gallerySession.svelte";
  import { toast } from "$lib/stores/toast";
  import { fadeIn } from "$lib/utils/fadeIn";
  import { confirmDialog } from "$lib/stores/dialog";

  let gallery = $state<Gallery | null>(null);
  let loading = $state(false);
  let loadingMetadata = $state(false);
  // Snapshot of detailOpenedAsLocal at the moment the gallery opened.
  // Determines whether to go fully offline (no network calls).
  let openedAsLocal = $state(false);

  // Pages, thumbnails and images live in the shared gallery session, which the
  // reader uses too (see stores/gallerySession.svelte.ts).
  let session = $state<GallerySession | null>(null);
  let currentGid = $state<number | null>(null);

  // Expand/collapse state.
  let expanded = $state(false);

  // Preview thumbnail size — synced with store/config.
  let previewSize = $state(120);

  // Download to local library state.
  let downloading = $state(false);

  onDestroy(() => {
    if (!get(readerGallery)) releaseGallerySession();
  });

  // Load saved preview size on mount.
  $effect(() => {
    getDetailPreviewSize().then((size) => {
      previewSize = size;
      $detailPreviewSize = size;
    }).catch(() => {});
  });

  // Keep local expanded state in sync with store.
  $effect(() => {
    expanded = $detailExpanded;
  });

  // Open / close as the detail store changes.
  $effect(() => {
    const g = $detailGallery;
    untrack(() => {
      imgLoaded = false;
      favcat = null;
      favnote = "";
      showFavDialog = false;
      downloading = false;

      if (g) {
        const reopened = currentGid === g.gid;
        gallery = g;
        currentGid = g.gid;
        openedAsLocal = get(detailOpenedAsLocal);
        // Reuses the existing session when returning from the reader, so the
        // pages and thumbnails are already there.
        session = openGallerySession(
          { gid: g.gid, token: g.token, title: g.title, file_count: g.file_count },
          openedAsLocal,
        );
        if (!openedAsLocal && !reopened) loadMetadata(g.gid, g.token);
        loadFavoriteStatus(g.gid);
      } else {
        gallery = null;
        loadingMetadata = false;
        // Opening the reader also closes the detail; the reader keeps using the
        // session then. Otherwise nothing shows the gallery any more.
        if (!get(readerGallery)) {
          releaseGallerySession();
          currentGid = null;
        }
      }
    });
  });

  async function loadMetadata(gid: number, token: string) {
    loadingMetadata = true;
    try {
      const enriched = await fetchGalleryMetadata(gid, token);
      if (currentGid === gid) {
        gallery = enriched;
      }
    } catch (err) {
      console.error("Failed to fetch gallery metadata:", err);
    } finally {
      if (currentGid === gid) {
        loadingMetadata = false;
      }
    }
  }

  async function loadFavoriteStatus(gid: number) {
    try {
      const status = await getFavoriteStatus(gid);
      if (currentGid === gid) {
        favcat = status.favcat;
        favnote = status.favnote;
      }
    } catch {
      // Non-critical — ignore
    }
  }

  function handleFavoriteClick() {
    showFavDialog = true;
  }

  async function handleDownload() {
    if (!gallery || downloading) return;
    downloading = true;
    try {
      const result = await submitDownloadQueue(
        [{ gid: gallery.gid, token: gallery.token }],
        true,
        undefined,
      );
      if (result.skipped_already_local > 0) {
        toast($t("detail.download_already_local"));
      } else {
        toast($t("detail.download_queued"), { kind: "success" });
      }
    } catch (err) {
      toast(String(err), { kind: "error" });
    } finally {
      downloading = false;
    }
  }

  function handleFavDialogClose() {
    showFavDialog = false;
  }

  function handleFavUpdated(newFavcat: number | null, newNote: string) {
    favcat = newFavcat;
    favnote = newNote;
  }

  // ── Page grid: thumbnails are requested as cells scroll into view ─────────

  let pageObserver: IntersectionObserver | null = null;
  onDestroy(() => pageObserver?.disconnect());

  function getPageObserver(): IntersectionObserver {
    if (!pageObserver) {
      pageObserver = new IntersectionObserver(
        (items) => {
          const s = session;
          if (!s) return;
          for (const it of items) {
            const idx = Number((it.target as HTMLElement).dataset.pageIdx);
            if (it.isIntersecting) s.requestThumb(idx);
            else s.dropThumb(idx);
          }
        },
        { root: null, rootMargin: "400px 0px", threshold: 0 },
      );
    }
    return pageObserver;
  }

  function pageCell(node: HTMLElement, idx: number) {
    node.dataset.pageIdx = String(idx);
    const obs = getPageObserver();
    obs.observe(node);
    return {
      destroy() {
        obs.unobserve(node);
      },
    };
  }

  // Favorite state
  let favcat = $state<number | null>(null);
  let favnote = $state("");
  let showFavDialog = $state(false);

  // Local metadata editor
  let showMetadataEditor = $state(false);

  let imgLoaded = $state(false);
  let imgSrc = $derived(
    !gallery ? "" :
    (openedAsLocal && !gallery.thumb_path)
      ? (session?.thumbs.get(0) ?? thumbSrc(gallery.thumb_path, gallery.thumb_url))
      : thumbSrc(gallery.thumb_path, gallery.thumb_url)
  );
  let catColor = $derived(gallery ? categoryColor(gallery.category) : "#9e9e9e");
  let langTag = $derived(gallery?.tags.find(t => t.namespace === "language")?.name ?? null);
  let date = $derived(
    gallery && gallery.posted > 0
      ? new Date(gallery.posted * 1000).toLocaleDateString()
      : ""
  );

  let totalPageCount = $derived(session?.totalPages ?? 0);

  // Group tags by namespace.
  let tagGroups = $derived.by(() => {
    if (!gallery) return [];
    const groups = new Map<string, string[]>();
    for (const tag of gallery.tags) {
      const arr = groups.get(tag.namespace) || [];
      arr.push(tag.name);
      groups.set(tag.namespace, arr);
    }
    return Array.from(groups.entries()).map(([ns, names]) => ({ namespace: ns, names }));
  });

  function handleClose() {
    $detailGallery = null;
  }

  function toggleExpanded() {
    expanded = !expanded;
    $detailExpanded = expanded;
  }

  function handleCollapse() {
    $detailGallery = null;
  }

  function handlePreviewSizeChange(val: number) {
    previewSize = val;
    $detailPreviewSize = val;
    setDetailPreviewSize(val).catch(() => {});
  }

  /** Open the reader at `startPage` (or at the saved progress when omitted). */
  async function openReader(startPage?: number) {
    if (!gallery || !session || loading) return;
    loading = true;
    try {
      let page = startPage ?? 0;
      if (startPage === undefined) {
        const progress = await getReadProgress(gallery.gid).catch(() => null);
        if (progress && !progress.is_completed) page = progress.last_page_read;
      }
      const sessionId = await startReadingSession(gallery.gid, Math.floor(Date.now() / 1000));
      $readerSessionId = sessionId;
      $readerPage = Math.max(0, Math.min(page, Math.max(0, session.totalPages - 1)));
      $readerSourceGallery = gallery;
      $readerGallery = {
        gid: gallery.gid,
        token: gallery.token,
        title: gallery.title,
        pages: [],
        total_pages: session.totalPages,
        showkey: session.showkey,
      };
      $detailGallery = null;
    } catch (err) {
      console.error("Failed to open reader:", err);
      toast(String(err), { kind: "error" });
    } finally {
      loading = false;
    }
  }

  function handleRead() {
    openReader();
  }

  function handleOpenPage(pageIdx: number) {
    openReader(pageIdx);
  }

  async function handleDeleteLocal() {
    if (!gallery) return;
    const confirmed = await confirmDialog({
      title: $t("detail.delete_local"),
      message: $t("detail.delete_local_confirm"),
      confirmLabel: $t("detail.delete_local"),
      danger: true,
    });
    if (!confirmed) return;
    downloading = true;
    try {
      await deleteLocalGallery(gallery.gid);
      // Signal library page to refresh before closing.
      $libraryRefreshTick += 1;
      $detailGallery = null;
      toast($t("detail.deleted_local"), { kind: "success" });
    } catch (err) {
      toast(String(err), { kind: "error" });
      downloading = false;
    }
  }

  async function handleSync() {
    if (!gallery || downloading) return;
    if (!gallery.origin || !gallery.remote_gid) {
      toast($t("detail.sync_local_no_origin"), { kind: "error" });
      return;
    }
    downloading = true;
    try {
      await syncLocalGallery(gallery.gid);
      toast($t("detail.sync_local"), { kind: "success" });
    } catch (err) {
      toast(String(err), { kind: "error" });
    } finally {
      downloading = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    // Let an open dialog consume Escape first; it must not also close the panel.
    if (e.key === "Escape" && gallery && !showMetadataEditor && !showFavDialog) {
      if (fullPage) {
        handleCollapse();
      } else {
        handleClose();
      }
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if showFavDialog && gallery}
  <FavoriteDialog
    gid={gallery.gid}
    token={gallery.token}
    currentFavcat={favcat}
    currentNote={favnote}
    onClose={handleFavDialogClose}
    onUpdated={handleFavUpdated}
  />
{/if}

{#if showMetadataEditor && gallery}
  <LocalMetadataEditor
    gallery={gallery}
    onClose={() => { showMetadataEditor = false; }}
  />
{/if}

{#if gallery}
  {#if !fullPage}
    <div class="detail-overlay" onclick={handleClose} role="presentation"></div>
  {/if}
  <div
    class="detail-panel"
    class:expanded
    class:full-page={fullPage}
    class:bottom-sheet={$deviceClass === "phone" && !fullPage}
  >
    <!-- Top bar -->
    <div class="detail-header">
      <button class="back-btn" onclick={fullPage ? handleCollapse : handleClose}>
        <svg width="18" height="18" viewBox="0 0 16 16" fill="none">
          <path d="M10 4L6 8l4 4" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
        </svg>
        {$t("common.back")}
      </button>

      <div class="header-controls">
        <!-- Preview size slider -->
        <div class="size-control" title={$t("settings.detail_preview_size")}>
          <Slider min={80} max={200} bind:value={previewSize} onChange={handlePreviewSizeChange} />
        </div>

        <!-- Expand/collapse toggle -->
        <button class="expand-btn" onclick={toggleExpanded} title={expanded ? "Collapse" : "Expand"}>
          {#if expanded}
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 14 10 14 10 20"/><polyline points="20 10 14 10 14 4"/><line x1="14" y1="10" x2="21" y2="3"/><line x1="3" y1="21" x2="10" y2="14"/></svg>
          {:else}
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 3 21 3 21 9"/><polyline points="9 21 3 21 3 15"/><line x1="21" y1="3" x2="14" y2="10"/><line x1="3" y1="21" x2="10" y2="14"/></svg>
          {/if}
        </button>
      </div>
    </div>

    <div class="detail-body">
      <!-- Top section: cover + title (instant, from cached data) -->
      <div class="top-section">
        <div class="preview">
          <div class="preview-skeleton" class:hidden={imgLoaded}></div>
          {#if imgSrc}
            <img src={imgSrc} alt={gallery.title} class:loaded={imgLoaded} onload={() => imgLoaded = true} />
          {/if}
        </div>
        <div class="top-info">
          <div class="title-row">
            <h2>{gallery.title}</h2>
            <span class="category-badge" style="background:{catColor}">{gallery.category}</span>
          </div>
          {#if gallery.title_jpn}
            <p class="title-jpn">{gallery.title_jpn}</p>
          {/if}
          {#if gallery.uploader}
            <p class="uploader">{$t("detail.uploader")}: {gallery.uploader}</p>
          {:else if loadingMetadata}
            <div class="skeleton-line" style="width:120px"></div>
          {/if}
        </div>
      </div>

      <!-- Metadata row: shows skeleton until API metadata arrives -->
      <div class="meta-grid">
        {#if langTag}
          <div class="meta-item">
            <span class="meta-label">{$t("detail.language")}</span>
            <span class="meta-value">{langTag}</span>
          </div>
        {/if}
        <div class="meta-item">
          <span class="meta-label">{$t("detail.page_count")}</span>
          <span class="meta-value">{gallery.file_count}</span>
        </div>
        {#if gallery.file_size}
          <div class="meta-item">
            <span class="meta-label">{$t("detail.file_size")}</span>
            <span class="meta-value">{(gallery.file_size / 1024 / 1024).toFixed(1)} MB</span>
          </div>
        {:else if loadingMetadata}
          <div class="meta-item">
            <span class="meta-label">{$t("detail.file_size")}</span>
            <div class="skeleton-line" style="width:50px"></div>
          </div>
        {/if}
        <div class="meta-item">
          <span class="meta-label">{$t("detail.rating_count")}</span>
          <span class="meta-value rating-value"><StarRating value={gallery.rating} size={13} /> {gallery.rating.toFixed(1)}</span>
        </div>
        {#if date}
          <div class="meta-item">
            <span class="meta-label">{$t("detail.uploaded")}</span>
            <span class="meta-value">{date}</span>
          </div>
        {:else if loadingMetadata}
          <div class="meta-item">
            <span class="meta-label">{$t("detail.uploaded")}</span>
            <div class="skeleton-line" style="width:80px"></div>
          </div>
        {/if}
      </div>

      <!-- Action buttons -->
      <div class="actions">
        <button class="action-btn primary" onclick={handleRead} disabled={loading}>
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 3h6a4 4 0 014 4v14a3 3 0 00-3-3H2z"/><path d="M22 3h-6a4 4 0 00-4 4v14a3 3 0 013-3h7z"/></svg>
          {$t("detail.read")}
        </button>
        {#if openedAsLocal}
          <button
            class="action-btn danger"
            onclick={handleDeleteLocal}
            disabled={downloading}
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 6 5 6 21 6"/><path d="M19 6l-1 14a2 2 0 01-2 2H8a2 2 0 01-2-2L5 6"/><path d="M10 11v6"/><path d="M14 11v6"/><path d="M9 6V4a1 1 0 011-1h4a1 1 0 011 1v2"/></svg>
            {downloading ? $t("common.loading") : $t("detail.delete_local")}
          </button>
        {:else}
          <button
            class="action-btn"
            onclick={handleDownload}
            disabled={downloading}
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 01-2 2H5a2 2 0 01-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg>
            {downloading ? $t("common.loading") : $t("detail.download")}
          </button>
        {/if}
        <button
          class="action-btn"
          class:favorited={favcat !== null}
          onclick={handleFavoriteClick}
          style={favcat !== null ? `--fav-color: ${folderColor(favcat)}` : ""}
        >
          <svg width="14" height="14" viewBox="0 0 24 24" fill={favcat !== null ? "var(--fav-color, currentColor)" : "none"} stroke={favcat !== null ? "var(--fav-color, currentColor)" : "currentColor"} stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20.84 4.61a5.5 5.5 0 00-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 00-7.78 7.78l1.06 1.06L12 21.23l7.78-7.78 1.06-1.06a5.5 5.5 0 000-7.78z"/></svg>
          {$t("detail.favorite")}
        </button>
        <button class="action-btn" disabled>
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2L15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2z"/></svg>
          {$t("detail.rate")}
        </button>
        <button class="action-btn" disabled>
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><line x1="21" y1="21" x2="16.65" y2="16.65"/></svg>
          {$t("detail.search_similar")}
        </button>
        {#if openedAsLocal}
          <button class="action-btn" onclick={() => showMetadataEditor = true}>
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 4H4a2 2 0 00-2 2v14a2 2 0 002 2h14a2 2 0 002-2v-7"/><path d="M18.5 2.5a2.121 2.121 0 013 3L12 15l-4 1 1-4 9.5-9.5z"/></svg>
            {$t("local.edit_metadata")}
          </button>
          {#if gallery.origin && gallery.remote_gid}
            <button class="action-btn" onclick={handleSync} disabled={downloading}>
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="23 4 23 10 17 10"/><polyline points="1 20 1 14 7 14"/><path d="M3.51 9a9 9 0 0114.85-3.36L23 10M1 14l4.64 4.36A9 9 0 0020.49 15"/></svg>
              {$t("detail.sync_local")}
            </button>
          {/if}
        {/if}
      </div>

      <!-- Tags section -->
      {#if tagGroups.length > 0}
        <div class="tags-section">
          <h3>{$t("detail.tags")}</h3>
          <div class="tag-groups">
            {#each tagGroups as group}
              <div class="tag-group">
                <span class="tag-namespace">{group.namespace}:</span>
                <div class="tag-names">
                  {#each group.names as name}
                    <span class="tag-chip">{name}</span>
                  {/each}
                </div>
              </div>
            {/each}
          </div>
        </div>
      {/if}

      <!-- Page previews: thumbnails load as their cells scroll into view -->
      {#if session}
        <div class="pages-section">
          <h3>{$t("detail.page_count")} ({totalPageCount})</h3>
          {#if session.error && !session.ready}
            <div class="pages-error">
              <span>{$t("detail.pages_failed")}</span>
              <button class="action-btn" onclick={() => session?.retry()}>{$t("reader.retry")}</button>
            </div>
          {:else}
            <div
              class="pages-grid"
              style="grid-template-columns: repeat(auto-fill, minmax({previewSize}px, 1fr));"
            >
              {#each { length: totalPageCount } as _, idx (idx)}
                {@const src = session.thumbs.get(idx)}
                <button
                  class="page-thumb-wrapper"
                  use:pageCell={idx}
                  onclick={() => handleOpenPage(idx)}
                  aria-label={$t("detail.open_page", { page: idx + 1 })}
                >
                  <div class="page-thumb" style="height:{Math.round(previewSize * 1.5)}px;">
                    {#if src}
                      <img {src} alt="" decoding="async" draggable="false" use:fadeIn />
                    {:else}
                      <div class="page-thumb-skeleton">
                        <span class="page-thumb-skeleton-num">{idx + 1}</span>
                      </div>
                    {/if}
                  </div>
                  <span class="page-num-label">{idx + 1}</span>
                </button>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
    </div>
  </div>
{/if}

<style>
  .detail-overlay {
    position: fixed;
    inset: 0;
    top: var(--titlebar-h, 0px);
    background: var(--overlay-bg);
    z-index: 500;
  }

  .detail-panel {
    position: fixed;
    top: var(--titlebar-h, 0px);
    right: 0;
    width: 520px;
    max-width: 95vw;
    height: calc(100vh - var(--titlebar-h, 0px));
    background: var(--bg-primary);
    border-left: 1px solid var(--border);
    box-shadow: -4px 0 24px var(--overlay-bg);
    z-index: 510;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    animation: slideIn 0.2s ease;
    will-change: transform;
    transition: width 0.2s ease, left 0.2s ease, border-left 0.2s ease;
  }

  .detail-panel.expanded {
    width: calc(100vw - var(--sidebar-width, 56px));
    left: var(--sidebar-width, 56px);
    border-left: none;
  }

  /* Full-page mode: renders as normal flow inside <main>, fills entire content area */
  .detail-panel.full-page {
    position: static;
    width: 100%;
    max-width: none;
    height: auto;
    flex: 1;
    min-height: 0;
    box-shadow: none;
    border-left: none;
    animation: none;
    will-change: auto;
    transition: none;
    z-index: auto;
  }

  @keyframes slideIn {
    from { transform: translateX(100%); }
    to { transform: translateX(0); }
  }

  /* Phone: bottom sheet — slides up from bottom, full width, nearly full height */
  .detail-panel.bottom-sheet {
    top: auto;
    right: 0;
    left: 0;
    bottom: 0;
    width: 100%;
    max-width: 100%;
    height: 92dvh;
    border-left: none;
    border-top: 1px solid var(--border-strong);
    border-radius: var(--radius-lg) var(--radius-lg) 0 0;
    box-shadow: 0 -4px 32px var(--overlay-bg);
    animation: slideUp 0.25s ease;
  }

  @keyframes slideUp {
    from { transform: translateY(100%); }
    to { transform: translateY(0); }
  }

  .detail-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0.75rem 1rem;
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
    background: var(--bg-primary);
  }

  .header-controls {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .size-control {
    width: 80px;
  }

  .expand-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-strong);
    background: var(--bg-primary);
    color: var(--text-secondary);
    cursor: pointer;
    transition: all 0.15s;
  }

  .back-btn {
    display: flex;
    align-items: center;
    gap: 0.3rem;
    padding: 0.3rem 0.6rem;
    border-radius: var(--radius-sm);
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 0.8rem;
    cursor: pointer;
    transition: all 0.15s;
  }

  .detail-body {
    flex: 1;
    overflow-y: auto;
    padding: 1.25rem;
    display: flex;
    flex-direction: column;
    gap: 1.25rem;
  }

  .top-section {
    display: flex;
    gap: 1rem;
  }

  .preview {
    width: 180px;
    flex-shrink: 0;
    border-radius: var(--radius-md);
    overflow: hidden;
    background: var(--bg-tertiary);
    position: relative;
    min-height: 270px;
  }

  .preview img {
    width: 100%;
    height: auto;
    display: block;
    opacity: 0;
    transition: opacity 0.3s ease;
    position: relative;
  }

  .preview img.loaded {
    opacity: 1;
  }

  .preview-skeleton {
    width: 100%;
    aspect-ratio: 2 / 3;
    background: var(--bg-tertiary);
    border-radius: 2px;
    animation: skeleton-pulse 1.8s ease-in-out infinite;
    position: absolute;
    inset: 0;
  }

  .preview-skeleton.hidden {
    animation: none;
    opacity: 0;
    transition: opacity 0.3s ease;
  }

  @keyframes skeleton-pulse {
    0%, 100% { opacity: 0.4; }
    50% { opacity: 0.8; }
  }

  .top-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
  }

  .title-row {
    display: flex;
    align-items: flex-start;
    gap: 0.5rem;
  }

  .title-row h2 {
    margin: 0;
    font-size: 0.95rem;
    font-weight: 700;
    line-height: 1.4;
    color: var(--text-primary);
    flex: 1;
  }

  .category-badge {
    font-size: 0.6rem;
    font-weight: 700;
    color: #fff;
    padding: 3px 10px;
    border-radius: 20px;
    text-transform: uppercase;
    white-space: nowrap;
    flex-shrink: 0;
    margin-top: 2px;
  }

  .title-jpn {
    margin: 0;
    font-size: 0.78rem;
    color: var(--text-muted);
    line-height: 1.35;
  }

  .uploader {
    margin: 0;
    font-size: 0.75rem;
    color: var(--text-secondary);
  }

  .skeleton-line {
    height: 14px;
    background: var(--bg-tertiary);
    border-radius: 2px;
    animation: skeleton-pulse 1.8s ease-in-out infinite;
  }

  .meta-grid {
    display: flex;
    flex-wrap: wrap;
    gap: 0.75rem 1.25rem;
    padding: 0.75rem 0;
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
  }

  .meta-item {
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
  }

  .meta-label {
    font-size: 0.68rem;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
  }

  .meta-value {
    font-size: 0.85rem;
    color: var(--text-primary);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
  }

  .action-btn {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.5rem 0.85rem;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-strong);
    background: var(--bg-primary);
    color: var(--text-secondary);
    font-size: 0.78rem;
    font-weight: 500;
    cursor: pointer;
    transition: background 0.15s, color 0.15s, box-shadow 0.15s;
    white-space: nowrap;
  }

  .action-btn:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }

  .action-btn.primary {
    background: var(--accent);
    color: #fff;
    border-color: var(--accent);
  }

  .action-btn.favorited {
    color: var(--fav-color, var(--accent));
    border-color: var(--fav-color, var(--border-strong));
  }

  .action-btn.active-dl {
    color: var(--green);
    border-color: var(--green);
    opacity: 0.7;
  }

  .action-btn.danger {
    color: var(--red, #e05252);
    border-color: var(--red, #e05252);
  }

  .rating-value {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .pages-error {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px 16px;
    border-radius: var(--radius-md);
    background: var(--danger-bg);
    border: 1px solid var(--danger-border);
    color: var(--text-secondary);
    font-size: 13px;
  }

  .tags-section h3 {
    margin: 0 0 0.5rem;
    font-size: 0.78rem;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
  }

  .tag-groups {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
  }

  .tag-group {
    display: flex;
    align-items: flex-start;
    gap: 0.5rem;
  }

  .tag-namespace {
    font-size: 0.78rem;
    font-weight: 600;
    color: var(--text-muted);
    min-width: 65px;
    padding-top: 2px;
    flex-shrink: 0;
  }

  .tag-names {
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
  }

  .tag-chip {
    font-size: 0.78rem;
    color: var(--text-secondary);
    background: var(--bg-tertiary);
    padding: 4px 10px;
    border-radius: 6px;
    cursor: pointer;
    transition: background 0.15s, color 0.15s;
  }

  /* -- Page preview thumbnails -- */

  .pages-section h3 {
    margin: 0 0 0.5rem;
    font-size: 0.78rem;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
  }

  .pages-grid {
    display: grid;
    gap: 0.5rem;
  }

  .page-thumb-wrapper {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.25rem;
    cursor: pointer;
    border: none;
    padding: 0;
    background: transparent;
  }

  .page-thumb {
    width: 100%;
    overflow: hidden;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-tertiary);
    transition: border-color 0.15s;
  }

  .page-thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .page-thumb-skeleton {
    width: 100%;
    height: 100%;
    background: var(--bg-tertiary);
    animation: skeleton-pulse 1.5s ease-in-out infinite;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .page-thumb-skeleton-num {
    font-size: 0.8rem;
    color: var(--text-muted);
    opacity: 0.5;
    font-variant-numeric: tabular-nums;
  }

  .page-num-label {
    font-size: 0.72rem;
    color: var(--text-muted);
    text-align: center;
    line-height: 1;
    font-variant-numeric: tabular-nums;
  }

  .page-thumb-skeleton-item {
    background: var(--bg-tertiary);
    border-radius: 2px;
    animation: skeleton-pulse 1.8s ease-in-out infinite;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  /* Hover styles only where a real pointer can hover: on touch screens a
     tap would otherwise leave the element stuck in its hover style. */
  @media (hover: hover) {
    .expand-btn:hover {
      background: var(--bg-hover);
      color: var(--text-primary);
    }
    .back-btn:hover {
      background: var(--bg-hover);
      color: var(--text-primary);
    }
    .action-btn:not(.active-dl):hover:not(:disabled) {
      background: var(--bg-hover);
      color: var(--text-primary);
      box-shadow: var(--shadow-sm);
    }
    .action-btn.primary:hover:not(:disabled) {
      background: var(--accent-hover);
    }
    .action-btn.danger:hover:not(:disabled) {
      background: var(--red, #e05252);
      color: #fff;
    }
    .tag-chip:hover {
      background: var(--accent);
      color: #fff;
    }
    .page-thumb-wrapper:hover .page-thumb {
      border-color: var(--accent);
    }
  }
</style>
