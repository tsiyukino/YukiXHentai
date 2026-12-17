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
  import type { ReadProgress } from "$lib/api/reader";
  import { openGallerySession, releaseGallerySession, type GallerySession } from "$lib/stores/gallerySession.svelte";
  import { toast } from "$lib/stores/toast";
  import { fadeIn } from "$lib/utils/fadeIn";
  import { confirmDialog } from "$lib/stores/dialog";
  import { requestSearch } from "$lib/stores/search";
  import { currentPage } from "$lib/stores/navigation";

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
    openReader(resumePage ?? undefined);
  }

  /** Saved reading position, shown as "Continue · p.N" on the Read button. */
  let readProgress = $state<ReadProgress | null>(null);
  let resumePage = $derived(
    readProgress && !readProgress.is_completed && readProgress.last_page_read > 0
      ? readProgress.last_page_read
      : null
  );
  $effect(() => {
    const gid = gallery?.gid;
    readProgress = null;
    if (gid === undefined) return;
    getReadProgress(gid, openedAsLocal)
      .then((p) => { if (gallery?.gid === gid) readProgress = p; })
      .catch(() => {});
  });

  function searchTag(namespace: string, name: string) {
    requestSearch("", [{ namespace, name }]);
    $detailGallery = null;
    $currentPage = "search";
  }

  /** Same artist (or group / circle); falls back to the title without brackets. */
  function handleSearchSimilar() {
    if (!gallery) return;
    const creators = gallery.tags.filter((tg) => tg.namespace === "artist");
    const fallback = creators.length ? creators : gallery.tags.filter((tg) => tg.namespace === "group");
    if (fallback.length) {
      requestSearch("", fallback.slice(0, 2).map((tg) => ({ namespace: tg.namespace, name: tg.name })));
    } else {
      const core = gallery.title.replace(/\[[^\]]*\]|\([^)]*\)|\{[^}]*\}/g, " ").replace(/\s+/g, " ").trim();
      requestSearch(core || gallery.title, []);
    }
    $detailGallery = null;
    $currentPage = "search";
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
      <!-- Hero: blurred cover backdrop, cover, title, stats and actions -->
      <section class="hero">
        {#if imgSrc}
          <div class="hero-backdrop" style="background-image: url(&quot;{imgSrc}&quot;)" aria-hidden="true"></div>
        {/if}
        <div class="hero-content">
          <div class="preview">
            <div class="preview-skeleton" class:hidden={imgLoaded}></div>
            {#if imgSrc}
              <img src={imgSrc} alt={gallery.title} class:loaded={imgLoaded} onload={() => imgLoaded = true} />
            {/if}
          </div>
          <div class="top-info">
            <span class="category-badge" style="--cat:{catColor}">{gallery.category}</span>
            <h2 class="title">{gallery.title}</h2>
            {#if gallery.title_jpn && gallery.title_jpn !== gallery.title}
              <p class="title-jpn">{gallery.title_jpn}</p>
            {/if}
            <div class="byline">
              {#if gallery.uploader}
                <span>{gallery.uploader}</span>
              {:else if loadingMetadata}
                <span class="skeleton-line" style="width:90px"></span>
              {/if}
              {#if date}<span class="dot">·</span><span>{date}</span>{/if}
            </div>
            <div class="stats">
              <span class="stat rating"><StarRating value={gallery.rating} size={13} /> <b>{gallery.rating.toFixed(1)}</b></span>
              <span class="stat">
                <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><path d="M14 2v6h6"/></svg>
                {$t("detail.n_pages", { count: gallery.file_count })}
              </span>
              {#if gallery.file_size}
                <span class="stat">{(gallery.file_size / 1024 / 1024).toFixed(1)} MB</span>
              {:else if loadingMetadata}
                <span class="stat"><span class="skeleton-line" style="width:44px"></span></span>
              {/if}
              {#if langTag}
                <span class="stat lang">{langTag}</span>
              {/if}
            </div>
            {#if readProgress && readProgress.last_page_read > 0 && totalPageCount > 0}
              {@const pct = Math.min(100, ((readProgress.last_page_read + 1) / totalPageCount) * 100)}
              <div class="progress-line" title={$t("detail.read_progress", { page: readProgress.last_page_read + 1, total: totalPageCount })}>
                <div class="progress-track"><div class="progress-fill" style="width:{readProgress.is_completed ? 100 : pct}%"></div></div>
                <span>{readProgress.is_completed ? $t("history_page.finished") : `${readProgress.last_page_read + 1} / ${totalPageCount}`}</span>
              </div>
            {/if}
          </div>
        </div>

        <div class="actions">
          <button class="action-btn primary" onclick={handleRead} disabled={loading}>
            <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 3h6a4 4 0 014 4v14a3 3 0 00-3-3H2z"/><path d="M22 3h-6a4 4 0 00-4 4v14a3 3 0 013-3h7z"/></svg>
            {resumePage !== null ? $t("detail.continue_page", { page: resumePage + 1 }) : $t("detail.read")}
          </button>
          {#if openedAsLocal}
            <button class="action-btn danger" onclick={handleDeleteLocal} disabled={downloading}>
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 6 5 6 21 6"/><path d="M19 6l-1 14a2 2 0 01-2 2H8a2 2 0 01-2-2L5 6"/><path d="M10 11v6"/><path d="M14 11v6"/><path d="M9 6V4a1 1 0 011-1h4a1 1 0 011 1v2"/></svg>
              {downloading ? $t("common.loading") : $t("detail.delete_local")}
            </button>
          {:else}
            <button class="action-btn" onclick={handleDownload} disabled={downloading}>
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
            {favcat !== null ? $t("detail.favorited") : $t("detail.favorite")}
          </button>
          {#if !openedAsLocal}
            <button class="action-btn" onclick={handleSearchSimilar}>
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><line x1="21" y1="21" x2="16.65" y2="16.65"/></svg>
              {$t("detail.search_similar")}
            </button>
          {/if}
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
      </section>

      <!-- Tags: click one to search for it -->
      {#if tagGroups.length > 0}
        <section class="tags-section">
          <h3 class="section-title">{$t("detail.tags")}</h3>
          <div class="tag-groups">
            {#each tagGroups as group}
              <div class="tag-group">
                <span class="tag-namespace">{group.namespace}</span>
                <div class="tag-names">
                  {#each group.names as name}
                    {#if openedAsLocal}
                      <span class="tag-chip static">{name}</span>
                    {:else}
                      <button class="tag-chip" onclick={() => searchTag(group.namespace, name)} title={$t("detail.search_tag")}>{name}</button>
                    {/if}
                  {/each}
                </div>
              </div>
            {/each}
          </div>
        </section>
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

  /* Sections keep their height inside the scrolling column. */
  .detail-body > :global(*) { flex-shrink: 0; }

  /* ── Hero ─────────────────────────────────────────────── */
  .hero {
    position: relative;
    margin: -1.25rem -1.25rem 0;
    padding: 1.5rem 1.25rem 1.25rem;
    display: flex;
    flex-direction: column;
    gap: 1.1rem;
    isolation: isolate;
    overflow: hidden;
  }
  .hero-backdrop {
    position: absolute;
    inset: -40px -40px 0;
    z-index: -1;
    background-size: cover;
    background-position: center 30%;
    filter: blur(42px) saturate(1.4);
    opacity: 0.32;
    transform: scale(1.1);
    -webkit-mask-image: linear-gradient(to bottom, #000 30%, transparent 100%);
    mask-image: linear-gradient(to bottom, #000 30%, transparent 100%);
    animation: backdrop-in 0.6s ease;
  }
  :global(:root[data-theme="light"]) .hero-backdrop { opacity: 0.22; }
  @keyframes backdrop-in { from { opacity: 0; } }
  .hero-content {
    display: flex;
    gap: 1.25rem;
    align-items: flex-start;
  }
  .preview {
    width: 168px;
    aspect-ratio: 5 / 7;
    flex-shrink: 0;
    border-radius: var(--radius-md);
    overflow: hidden;
    background: var(--bg-tertiary);
    position: relative;
    box-shadow: var(--shadow-lg);
  }
  .full-page .preview { width: 210px; }
  .preview img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    opacity: 0;
    transition: opacity 0.3s ease;
  }
  .preview img.loaded { opacity: 1; }
  .preview-skeleton {
    position: absolute;
    inset: 0;
    background: var(--bg-tertiary);
    animation: skeleton-pulse 1.8s ease-in-out infinite;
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
    align-items: flex-start;
    gap: 0.45rem;
    padding-top: 2px;
  }
  .title {
    margin: 0;
    font-size: 17px;
    font-weight: 700;
    line-height: 1.32;
    letter-spacing: -0.012em;
    color: var(--text-primary);
    overflow-wrap: anywhere;
  }
  .full-page .title { font-size: 22px; }
  .category-badge {
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.04em;
    color: var(--cat);
    background: color-mix(in srgb, var(--cat) 16%, transparent);
    border: 1px solid color-mix(in srgb, var(--cat) 35%, transparent);
    padding: 2px 9px;
    border-radius: 999px;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .title-jpn {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-secondary);
    line-height: 1.4;
  }
  .byline {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-muted);
  }
  .byline .dot { opacity: 0.6; }
  .stats {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 4px;
  }
  .stat {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 10px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--bg-tertiary) 80%, transparent);
    border: 1px solid var(--border-strong);
    color: var(--text-secondary);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .stat b { color: var(--text-primary); font-weight: 600; }
  .stat.lang { text-transform: capitalize; }
  .progress-line {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    max-width: 280px;
    margin-top: 4px;
    font-size: 11.5px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }
  .progress-track {
    flex: 1;
    height: 4px;
    border-radius: 999px;
    background: var(--bg-tertiary);
    overflow: hidden;
  }
  .progress-fill {
    height: 100%;
    border-radius: 999px;
    background: var(--accent);
  }
  .skeleton-line {
    display: inline-block;
    height: 12px;
    background: var(--bg-tertiary);
    border-radius: 4px;
    animation: skeleton-pulse 1.8s ease-in-out infinite;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .action-btn {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 36px;
    padding: 0 14px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-strong);
    background: color-mix(in srgb, var(--bg-primary) 85%, transparent);
    color: var(--text-primary);
    font: inherit;
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition: background 0.15s, color 0.15s, border-color 0.15s, transform 0.08s;
    white-space: nowrap;
    backdrop-filter: blur(8px);
  }
  .action-btn:active:not(:disabled) { transform: scale(0.97); }
  .action-btn:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
  .action-btn.primary {
    padding: 0 18px;
    background: var(--accent);
    color: #fff;
    border-color: var(--accent);
    box-shadow: 0 6px 18px color-mix(in srgb, var(--accent) 35%, transparent);
  }
  .action-btn.favorited {
    color: var(--fav-color, var(--accent));
    border-color: color-mix(in srgb, var(--fav-color, var(--accent)) 50%, transparent);
  }
  .action-btn.active-dl {
    color: var(--green);
    border-color: var(--green);
    opacity: 0.7;
  }
  .action-btn.danger {
    color: var(--red);
    border-color: var(--danger-border);
  }

  .section-title {
    margin: 0 0 0.6rem;
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.07em;
    color: var(--text-muted);
  }

  /* Phone sheet and the narrow side panel: smaller cover, full-width Read. */
  .bottom-sheet .preview { width: 112px; }
  .bottom-sheet .title { font-size: 15px; }
  .bottom-sheet .actions {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  .bottom-sheet .action-btn { justify-content: center; padding: 0 8px; }
  .bottom-sheet .action-btn.primary { grid-column: 1 / -1; height: 44px; }
  .bottom-sheet .size-control { display: none; }
  .bottom-sheet .tag-chip { height: 32px; }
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

  .tag-groups {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .tag-group {
    display: flex;
    align-items: flex-start;
    gap: 10px;
  }
  .tag-namespace {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-muted);
    min-width: 70px;
    padding-top: 5px;
    flex-shrink: 0;
    text-transform: capitalize;
  }
  .tag-names {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
  .tag-chip {
    height: 26px;
    padding: 0 10px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: var(--bg-tertiary);
    color: var(--text-secondary);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
    transition: background 0.15s, color 0.15s, border-color 0.15s;
  }
  .tag-chip.static { display: inline-flex; align-items: center; cursor: default; }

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
      background: var(--danger-bg);
    }
    .tag-chip:not(.static):hover {
      background: var(--accent-subtle);
      border-color: color-mix(in srgb, var(--accent) 40%, transparent);
      color: var(--accent-strong-text);
    }
    .page-thumb-wrapper:hover .page-thumb {
      border-color: var(--accent);
    }
  }
</style>
