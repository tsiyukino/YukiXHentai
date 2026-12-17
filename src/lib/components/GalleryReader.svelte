<script lang="ts">
  import { onMount, onDestroy, untrack } from "svelte";
  import { fade, fly } from "svelte/transition";
  import Slider from "./Slider.svelte";
  import { t } from "$lib/i18n";
  import {
    updateReadProgress,
    endReadingSession,
    onImageDownloadProgress,
  } from "$lib/api/reader";
  import type { ReadProgress } from "$lib/api/reader";
  import {
    readerGallery,
    readerPage,
    readerMode,
    readerDirection,
    readerFit,
    readerLayout,
    readerCoverAlone,
    readerAutoInterval,
    readerLocal,
    readerSessionId,
    readerSourceGallery,
  } from "$lib/stores/reader";
  import { detailGallery } from "$lib/stores/detail";
  import { localDetailGallery } from "$lib/stores/localLibrary";
  import {
    currentGallerySession,
    openGallerySession,
    releaseGallerySession,
    type GallerySession,
  } from "$lib/stores/gallerySession.svelte";
  import { toast } from "$lib/stores/toast";
  import { fadeIn } from "$lib/utils/fadeIn";

  // ── Session ───────────────────────────────────────────────────────────────

  let session = $state<GallerySession | null>(null);
  let currentPage = $derived($readerPage);
  let totalPages = $derived(session?.totalPages || $readerGallery?.total_pages || 0);
  let mode = $derived($readerMode);
  let rtl = $derived($readerDirection === "rtl");
  let fitWidth = $derived($readerFit === "width");
  let isLocal = $derived($readerLocal);

  // ── Two-page layout ───────────────────────────────────────────────────────
  // currentPage is always the first page of the visible spread.

  let spread = $derived(mode === "page" && $readerLayout === "double" && !fitWidth && totalPages > 1);
  let coverAlone = $derived($readerCoverAlone === "on");

  /** First page of the spread that contains `idx`. */
  function spreadStart(idx: number): number {
    if (!spread || idx <= 0) return Math.max(0, idx);
    if (coverAlone) return idx - ((idx - 1) % 2);
    return idx - (idx % 2);
  }

  /** Pages shown together starting at `start`, in reading order. */
  function spreadPages(start: number): number[] {
    if (!spread || (coverAlone && start === 0) || start + 1 >= totalPages) return [start];
    return [start, start + 1];
  }

  let visiblePages = $derived(spreadPages(currentPage));
  /** Left-to-right on screen: in right-to-left reading the later page is on the left. */
  let screenPages = $derived(rtl ? [...visiblePages].reverse() : visiblePages);
  let lastVisible = $derived(visiblePages[visiblePages.length - 1]);

  // Switching layout (or cover setting) lines the current page up with a spread.
  $effect(() => {
    const start = spreadStart(currentPage);
    if (start !== currentPage) untrack(() => ($readerPage = start));
  });

  let pagesViewed = new Set<number>();
  let openGid: number | null = null;

  // Bind to the shared gallery session when the reader opens.
  $effect(() => {
    const g = $readerGallery;
    untrack(() => {
      if (g && g.gid !== openGid) {
        openGid = g.gid;
        const local = $readerLocal;
        let s = currentGallerySession();
        if (!s || s.gid !== g.gid || s.local !== local) {
          s = openGallerySession(
            { gid: g.gid, token: g.token, title: g.title, file_count: g.total_pages },
            local,
          );
        }
        s.beginReading();
        session = s;
        pagesViewed = new Set();
        autoPlay = false;
        showSettings = false;
        resetZoom();
        flashControls();
      } else if (!g && openGid !== null) {
        openGid = null;
        session = null;
      }
    });
  });

  // Focus the session on the current page (debounced while scrubbing, so the
  // pages flicked past are not all queued for download).
  const FOCUS_DEBOUNCE_MS = 120;
  let focusTimer: ReturnType<typeof setTimeout> | null = null;
  let lastFocusAt = 0;
  $effect(() => {
    const s = session;
    const page = currentPage;
    if (!s) return;
    const shown = visiblePages;
    untrack(() => {
      for (const p of shown) {
        pagesViewed.add(p);
        s.requestThumb(p); // shown as a placeholder while the page loads
      }
      const run = () => {
        focusTimer = null;
        lastFocusAt = Date.now();
        if (mode === "page") s.focus(page);
      };
      if (focusTimer) clearTimeout(focusTimer);
      if (Date.now() - lastFocusAt > FOCUS_DEBOUNCE_MS * 2) run();
      else focusTimer = setTimeout(run, FOCUS_DEBOUNCE_MS);
    });
  });

  // ── Events ────────────────────────────────────────────────────────────────

  let lastRateToast = 0;
  const unsubs: (() => void)[] = [];
  onMount(() => {
    onImageDownloadProgress((ev) => {
      if (!session || ev.gid !== session.gid || ev.status !== "rate_limited") return;
      if (Date.now() - lastRateToast < 15000) return;
      lastRateToast = Date.now();
      toast($t("reader.rate_limited"), { kind: "info", duration: 5000 });
    }).then((u) => unsubs.push(u));
  });

  onDestroy(() => {
    if (focusTimer) clearTimeout(focusTimer);
    if (progressTimer) clearTimeout(progressTimer);
    if (hideTimer) clearTimeout(hideTimer);
    unsubs.forEach((u) => u());
    session?.endReading();
  });

  // ── Controls visibility ───────────────────────────────────────────────────

  let showControls = $state(false);
  let cursorHidden = $state(false);
  let hideTimer: ReturnType<typeof setTimeout> | null = null;

  /** Show the bars briefly (on open) so the controls are discoverable. */
  function flashControls() {
    showControls = true;
    scheduleAutoHide(2200);
  }

  function scheduleAutoHide(ms = 2500) {
    if (hideTimer) clearTimeout(hideTimer);
    hideTimer = setTimeout(() => {
      hideTimer = null;
      if (showSettings) return;
      showControls = false;
      edgeRevealed = false;
      cursorHidden = true;
    }, ms);
  }

  /** Bars revealed by moving the mouse to the top or bottom edge hide again
   *  on their own; bars the user toggled on stay until toggled off. */
  let edgeRevealed = false;
  const EDGE_REVEAL_PX = 72;

  function onPointerActivity(e?: PointerEvent) {
    if (cursorHidden) cursorHidden = false;
    if (e && e.pointerType === "mouse" && zoom <= 1 && dragId == null) {
      const nearEdge = e.clientY < EDGE_REVEAL_PX || e.clientY > window.innerHeight - EDGE_REVEAL_PX * 1.8;
      if (nearEdge && !showControls) {
        showControls = true;
        edgeRevealed = true;
      }
      if (edgeRevealed) {
        if (nearEdge) { if (hideTimer) clearTimeout(hideTimer); hideTimer = null; }
        else scheduleAutoHide(900);
        return;
      }
    }
    if (!showControls) {
      if (hideTimer) clearTimeout(hideTimer);
      hideTimer = setTimeout(() => { cursorHidden = true; }, 2000);
    }
  }

  function toggleControls() {
    showControls = !showControls;
    if (!showControls) showSettings = false;
    edgeRevealed = false;
    if (hideTimer) clearTimeout(hideTimer);
    hideTimer = null;
    cursorHidden = false;
  }

  // ── Navigation ────────────────────────────────────────────────────────────

  const PROGRESS_SAVE_MS = 800;
  let progressTimer: ReturnType<typeof setTimeout> | null = null;
  function scheduleSaveProgress(idx: number) {
    if (progressTimer) clearTimeout(progressTimer);
    progressTimer = setTimeout(() => {
      progressTimer = null;
      saveProgress(idx);
    }, PROGRESS_SAVE_MS);
  }

  let pageViewEl: HTMLDivElement | undefined = $state();

  function goToPage(idx: number) {
    if (idx >= totalPages && totalPages > 0) {
      toast($t("reader.last_page"), { duration: 1600 });
      return;
    }
    if (idx < 0) return;
    const target = spreadStart(idx);
    if (target === currentPage) return;
    $readerPage = target;
    resetZoom();
    if (pageViewEl) pageViewEl.scrollTop = 0;
    const shown = spreadPages(target);
    scheduleSaveProgress(shown[shown.length - 1]);
  }

  const next = () => goToPage(currentPage + visiblePages.length);
  const prev = () => goToPage(currentPage === 0 ? -1 : spreadStart(currentPage - 1));
  /** Visual left/right, honouring reading direction. */
  const goLeft = () => (rtl ? next() : prev());
  const goRight = () => (rtl ? prev() : next());

  /** Space / PageDown in fit-width: scroll down the page first, then turn. */
  function advance() {
    const el = pageViewEl;
    if (mode === "page" && fitWidth && el && el.scrollTop + el.clientHeight < el.scrollHeight - 4) {
      el.scrollBy({ top: el.clientHeight * 0.85, behavior: "smooth" });
      return;
    }
    next();
  }

  function handleKeydown(e: KeyboardEvent) {
    if (!$readerGallery) return;
    const target = e.target as HTMLElement | null;
    if (target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA")) return;
    if (e.key === "Escape") {
      // The reader is the top-most layer: the detail panel's Escape handler
      // must not also run for this key press.
      e.stopImmediatePropagation();
      if (showSettings) { showSettings = false; return; }
      if (zoom > 1) { resetZoom(); return; }
      if (isFullscreen) { toggleFullscreen(); return; }
      handleClose();
      return;
    }
    if (e.key === "f" || e.key === "F") { e.preventDefault(); toggleFullscreen(); return; }
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === "m" || e.key === "M") { e.preventDefault(); toggleMode(); return; }
    if (e.key === "s" || e.key === "S" || e.key === "?") { e.preventDefault(); openSettings(); return; }
    if (mode !== "page") return;
    if (e.key === "d" || e.key === "D") { e.preventDefault(); toggleLayout(); return; }
    if (e.key === "p" || e.key === "P") { e.preventDefault(); toggleAutoPlay(); return; }
    switch (e.key) {
      case "ArrowRight": e.preventDefault(); goRight(); break;
      case "ArrowLeft": e.preventDefault(); goLeft(); break;
      case "ArrowDown":
        if (!fitWidth) { e.preventDefault(); next(); }
        break;
      case "ArrowUp":
        if (!fitWidth) { e.preventDefault(); prev(); }
        break;
      case " ":
      case "PageDown": e.preventDefault(); if (e.shiftKey) prev(); else advance(); break;
      case "PageUp": e.preventDefault(); prev(); break;
      case "Home": e.preventDefault(); goToPage(0); break;
      case "End": e.preventDefault(); goToPage(totalPages - 1); break;
    }
  }

  // Click zones: outer thirds turn pages (direction-aware), middle toggles bars.
  let suppressClick = false;
  function handlePageViewClick(e: MouseEvent) {
    if (mode !== "page") return;
    if (suppressClick) { suppressClick = false; return; }
    if (showSettings) { showSettings = false; return; }
    if (zoom > 1) return;
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const x = e.clientX - rect.left;
    const third = rect.width / 3;
    if (x < third) goLeft();
    else if (x > third * 2) goRight();
    else toggleControls();
  }

  // Wheel: ctrl/cmd + wheel zooms; plain wheel turns pages in "contain" fit.
  let lastWheelTurn = 0;
  function handleWheel(e: WheelEvent) {
    if (mode !== "page") return;
    if (e.ctrlKey || e.metaKey) {
      e.preventDefault();
      const factor = Math.exp(-e.deltaY * 0.0025);
      zoomAt(e.clientX, e.clientY, zoom * factor);
      return;
    }
    if (zoom > 1) {
      e.preventDefault();
      panBy(-e.deltaX, -e.deltaY);
      return;
    }
    if (fitWidth) return; // natural scrolling within a tall page
    if (Math.abs(e.deltaY) < 8) return;
    e.preventDefault();
    const now = Date.now();
    if (now - lastWheelTurn < 280) return;
    lastWheelTurn = now;
    if (e.deltaY > 0) next(); else prev();
  }

  function wheelAction(node: HTMLElement) {
    node.addEventListener("wheel", handleWheel, { passive: false });
    return { destroy() { node.removeEventListener("wheel", handleWheel); } };
  }

  // ── Zoom & pan (page mode) ────────────────────────────────────────────────

  let zoom = $state(1);
  let tx = $state(0);
  let ty = $state(0);
  /** Holds the visible page(s); zoom and pan transform this element. */
  let stageEl: HTMLDivElement | undefined = $state();
  const MAX_ZOOM = 5;

  function resetZoom() {
    zoom = 1;
    tx = 0;
    ty = 0;
  }

  function clampPan() {
    if (!stageEl || !pageViewEl) return;
    const vw = pageViewEl.clientWidth;
    const vh = pageViewEl.clientHeight;
    let cw = 0;
    let ch = 0;
    for (const img of stageEl.querySelectorAll<HTMLImageElement>("img.page-image")) {
      cw += img.offsetWidth;
      ch = Math.max(ch, img.offsetHeight);
    }
    const w = cw * zoom;
    const h = ch * zoom;
    const mx = Math.max(0, (w - vw) / 2);
    const my = Math.max(0, (h - vh) / 2);
    tx = Math.max(-mx, Math.min(mx, tx));
    ty = Math.max(-my, Math.min(my, ty));
  }

  /** Zoom to `z`, keeping the screen point (cx, cy) fixed. */
  function zoomAt(cx: number, cy: number, z: number) {
    if (!pageViewEl) return;
    const nz = Math.max(1, Math.min(MAX_ZOOM, z));
    const rect = pageViewEl.getBoundingClientRect();
    const px = cx - (rect.left + rect.width / 2);
    const py = cy - (rect.top + rect.height / 2);
    tx = px - ((px - tx) * nz) / zoom;
    ty = py - ((py - ty) * nz) / zoom;
    zoom = nz;
    if (zoom <= 1.001) resetZoom();
    else clampPan();
  }

  function panBy(dx: number, dy: number) {
    tx += dx;
    ty += dy;
    clampPan();
  }

  function handleDblClick(e: MouseEvent) {
    if (mode !== "page" || fitWidth) return;
    e.preventDefault();
    if (zoom > 1) resetZoom();
    else zoomAt(e.clientX, e.clientY, 2.5);
  }

  // Pointer drag pans a zoomed page; a horizontal swipe turns pages.
  let dragId: number | null = null;
  let dragStartX = 0;
  let dragStartY = 0;
  let dragLastX = 0;
  let dragLastY = 0;
  let dragMoved = false;
  let dragIsTouch = false;

  function onPointerDown(e: PointerEvent) {
    if (mode !== "page" || e.button !== 0) return;
    dragId = e.pointerId;
    dragStartX = dragLastX = e.clientX;
    dragStartY = dragLastY = e.clientY;
    dragMoved = false;
    dragIsTouch = e.pointerType === "touch";
    if (zoom > 1) (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function onPointerMove(e: PointerEvent) {
    onPointerActivity();
    if (dragId !== e.pointerId) return;
    const dx = e.clientX - dragLastX;
    const dy = e.clientY - dragLastY;
    if (Math.abs(e.clientX - dragStartX) + Math.abs(e.clientY - dragStartY) > 6) dragMoved = true;
    if (zoom > 1) panBy(dx, dy);
    dragLastX = e.clientX;
    dragLastY = e.clientY;
  }

  function onPointerUp(e: PointerEvent) {
    if (dragId !== e.pointerId) return;
    dragId = null;
    if (!dragMoved) return;
    suppressClick = true;
    setTimeout(() => (suppressClick = false), 0);
    if (zoom > 1 || !dragIsTouch || fitWidth) return;
    const dx = e.clientX - dragStartX;
    const dy = e.clientY - dragStartY;
    if (Math.abs(dx) < 50 || Math.abs(dy) > 80) return;
    // Swipe left reveals the page on the right.
    if (dx < 0) goRight(); else goLeft();
  }

  // ── Fullscreen ────────────────────────────────────────────────────────────

  let isFullscreen = $state(false);
  async function toggleFullscreen() {
    try {
      const { getCurrentWindow } = await import("@tauri-apps/api/window");
      const w = getCurrentWindow();
      const next = !(await w.isFullscreen());
      await w.setFullscreen(next);
      isFullscreen = next;
    } catch {
      // Not supported on this platform.
    }
  }

  // ── Modes & preferences ───────────────────────────────────────────────────

  function toggleMode() {
    $readerMode = mode === "page" ? "scroll" : "page";
    resetZoom();
    if ($readerMode === "scroll") {
      // Jump the scroll view to the current page once it renders.
      pendingScrollTo = currentPage;
    } else {
      session?.focus(currentPage);
    }
  }

  function setFit(fit: "contain" | "width") {
    $readerFit = fit;
    resetZoom();
  }

  function setLayout(layout: "single" | "double") {
    $readerLayout = layout;
    // Two pages side by side only make sense with whole pages on screen.
    if (layout === "double" && fitWidth) $readerFit = "contain";
    resetZoom();
  }

  function toggleLayout() {
    setLayout($readerLayout === "double" && spread ? "single" : "double");
    toast($readerLayout === "double" ? $t("reader.double") : $t("reader.single"), { duration: 1200 });
  }

  // ── Settings panel ────────────────────────────────────────────────────────

  let showSettings = $state(false);

  function openSettings() {
    showSettings = !showSettings;
    if (showSettings) {
      showControls = true;
      edgeRevealed = false;
      if (hideTimer) clearTimeout(hideTimer);
      hideTimer = null;
      cursorHidden = false;
    }
  }

  // ── Auto-advance ──────────────────────────────────────────────────────────

  let autoPlay = $state(false);
  /** Bumped on every automatic step, so a step that only scrolled (fit width) re-arms the timer. */
  let autoTick = $state(0);

  function toggleAutoPlay() {
    if (mode !== "page") return;
    autoPlay = !autoPlay;
    toast(autoPlay ? $t("reader.auto_on", { sec: $readerAutoInterval }) : $t("reader.auto_off"), { duration: 1400 });
  }

  $effect(() => {
    void autoTick;
    if (!autoPlay || mode !== "page" || zoom > 1 || showSettings || !session) return;
    const s = session;
    // Wait for the visible pages to load before counting down.
    if (!visiblePages.every((p) => s.images.has(p))) return;
    const ms = Number($readerAutoInterval) * 1000;
    const timer = setTimeout(() => {
      const el = pageViewEl;
      const moreBelow = fitWidth && el && el.scrollTop + el.clientHeight < el.scrollHeight - 4;
      if (!moreBelow && lastVisible >= totalPages - 1) {
        autoPlay = false;
        toast($t("reader.last_page"), { duration: 1600 });
        return;
      }
      advance();
      autoTick++;
    }, ms);
    return () => clearTimeout(timer);
  });

  // ── Scroll mode ───────────────────────────────────────────────────────────

  let scrollContainer: HTMLDivElement | undefined = $state();
  let pendingScrollTo: number | null = null;
  let scrollObserver: IntersectionObserver | null = null;

  // On entering scroll mode, jump to the page being read.
  $effect(() => {
    if (mode !== "scroll" || !scrollContainer) return;
    const container = scrollContainer;
    untrack(() => {
      const target = pendingScrollTo ?? currentPage;
      pendingScrollTo = null;
      requestAnimationFrame(() => {
        const el = container.querySelector<HTMLElement>(`[data-scroll-page="${target}"]`);
        if (el) container.scrollTo({ top: el.offsetTop });
      });
    });
  });

  function scrollPageAction(node: HTMLElement, idx: number) {
    node.dataset.scrollPage = String(idx);
    if (!scrollObserver) {
      scrollObserver = new IntersectionObserver(
        (items) => {
          const s = session;
          if (!s) return;
          for (const it of items) {
            const i = Number((it.target as HTMLElement).dataset.scrollPage);
            if (it.isIntersecting) {
              s.loadImage(i);
              if (i + 1 < totalPages) s.loadImage(i + 1);
              if (i + 2 < totalPages) s.loadImage(i + 2);
            }
          }
        },
        { root: node.closest(".scroll-view"), rootMargin: "800px 0px" },
      );
    }
    scrollObserver.observe(node);
    return { destroy() { scrollObserver?.unobserve(node); } };
  }

  // Track the page at the middle of the viewport in scroll mode.
  let scrollRaf = 0;
  function handleScroll() {
    if (scrollRaf) return;
    scrollRaf = requestAnimationFrame(() => {
      scrollRaf = 0;
      if (!scrollContainer) return;
      const mid = scrollContainer.scrollTop + scrollContainer.clientHeight / 2;
      const nodes = scrollContainer.querySelectorAll<HTMLElement>("[data-scroll-page]");
      let lo = 0;
      let hi = nodes.length - 1;
      while (lo < hi) {
        const m = (lo + hi + 1) >> 1;
        if (nodes[m].offsetTop <= mid) lo = m; else hi = m - 1;
      }
      const idx = Number(nodes[lo]?.dataset.scrollPage ?? 0);
      if (idx !== currentPage) {
        $readerPage = idx;
        scheduleSaveProgress(idx);
      }
    });
  }

  $effect(() => {
    if (mode !== "scroll") {
      scrollObserver?.disconnect();
      scrollObserver = null;
    }
  });

  // ── Thumbnail strip ───────────────────────────────────────────────────────

  let stripEl: HTMLDivElement | undefined = $state();
  let stripObserver: IntersectionObserver | null = null;
  const THUMB_STRIDE = 56; // .thumb-item width 52 + gap 4

  function stripThumbAction(node: HTMLElement, idx: number) {
    node.dataset.stripIdx = String(idx);
    if (!stripObserver) {
      stripObserver = new IntersectionObserver(
        (items) => {
          for (const it of items) {
            const i = Number((it.target as HTMLElement).dataset.stripIdx);
            if (it.isIntersecting) session?.requestThumb(i);
            else session?.dropThumb(i);
          }
        },
        { root: node.closest(".thumb-strip"), rootMargin: "0px 300px" },
      );
    }
    stripObserver?.observe(node);
    return { destroy() { stripObserver?.unobserve(node); } };
  }

  $effect(() => {
    if (!showControls) {
      stripObserver?.disconnect();
      stripObserver = null;
    }
  });

  // Keep the current page centred in the strip.
  $effect(() => {
    if (!stripEl || !showControls) return;
    const page = currentPage;
    const left = page * THUMB_STRIDE - stripEl.clientWidth / 2 + 26;
    untrack(() => stripEl!.scrollTo({ left: Math.max(0, left), behavior: "smooth" }));
  });

  function stripWheelAction(node: HTMLElement) {
    const onWheel = (e: WheelEvent) => {
      if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
        e.preventDefault();
        node.scrollLeft += e.deltaY;
      }
    };
    node.addEventListener("wheel", onWheel, { passive: false });
    return { destroy() { node.removeEventListener("wheel", onWheel); } };
  }

  // ── Progress & close ──────────────────────────────────────────────────────

  async function saveProgress(pageIdx: number, gid = session?.gid, total = totalPages) {
    if (gid === undefined) return;
    const progress: ReadProgress = {
      gid,
      last_page_read: pageIdx,
      total_pages: total,
      last_read_at: Math.floor(Date.now() / 1000),
      is_completed: pageIdx >= total - 1,
    };
    try {
      await updateReadProgress(progress, isLocal);
    } catch { /* not critical */ }
  }

  function handleClose() {
    if (progressTimer) { clearTimeout(progressTimer); progressTimer = null; }
    if (focusTimer) { clearTimeout(focusTimer); focusTimer = null; }
    const closingGid = session?.gid;
    const closingTotal = totalPages;
    const closingPage = mode === "page" ? lastVisible : currentPage;
    const closingLocal = isLocal;
    const closingSession = $readerSessionId;
    const closingViewed = pagesViewed.size;
    session?.endReading();
    if (isFullscreen) toggleFullscreen();
    // Persist in the background; the UI closes immediately.
    void (async () => {
      if (closingSession !== null) {
        try {
          await endReadingSession(closingSession, Math.floor(Date.now() / 1000), closingViewed, closingLocal);
        } catch { /* ignore */ }
      }
      if (closingGid === undefined) return;
      try {
        await updateReadProgress({
          gid: closingGid,
          last_page_read: closingPage,
          total_pages: closingTotal,
          last_read_at: Math.floor(Date.now() / 1000),
          is_completed: closingPage >= closingTotal - 1,
        }, closingLocal);
      } catch { /* not critical */ }
    })();
    autoPlay = false;
    showSettings = false;
    const source = $readerSourceGallery;
    $readerGallery = null;
    $readerPage = 0;
    $readerSessionId = null;
    $readerSourceGallery = null;
    $readerLocal = false;
    if (closingLocal) {
      // The local detail page lists its own pages; it does not use the session.
      releaseGallerySession();
      if (source !== null) $localDetailGallery = source;
    } else if (source !== null) {
      // Back to the detail page, which reuses the same session.
      $detailGallery = source;
    } else {
      releaseGallerySession();
    }
  }

  // ── Derived view state ────────────────────────────────────────────────────

  let progressPct = $derived(totalPages > 0 ? Math.round(((lastVisible + 1) / totalPages) * 100) : 0);
  let pageLabel = $derived(
    visiblePages.length === 2 ? `${currentPage + 1}–${currentPage + 2}` : `${currentPage + 1}`,
  );
</script>

<svelte:window onkeydown={handleKeydown} />

{#if $readerGallery}
  <div
    class="reader-overlay"
    class:cursor-hidden={cursorHidden && !showControls}
    transition:fade={{ duration: 160 }}
    onpointermove={onPointerActivity}
    role="dialog"
    aria-modal="true"
    aria-label={$readerGallery.title}
  >
    {#if showControls}
      <div class="reader-bar top-bar" transition:fly={{ y: -24, duration: 180 }}>
        <button class="icon-btn" onclick={handleClose} aria-label={$t("common.back")} title="{$t('common.back')} (Esc)">
          <svg width="18" height="18" viewBox="0 0 16 16" fill="none">
            <path d="M10 4L6 8l4 4" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>
          </svg>
        </button>
        <span class="reader-title" title={$readerGallery.title}>{$readerGallery.title}</span>
        <div class="bar-group">
          {#if mode === "page"}
            <button
              class="icon-btn"
              class:on={autoPlay}
              onclick={toggleAutoPlay}
              aria-pressed={autoPlay}
              aria-label={$t("reader.auto")}
              title="{$t('reader.auto')} (P)"
            >
              {#if autoPlay}
                <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="5" width="4" height="14" rx="1"/><rect x="14" y="5" width="4" height="14" rx="1"/></svg>
              {:else}
                <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><path d="M8 5.5v13a1 1 0 0 0 1.5.86l10.5-6.5a1 1 0 0 0 0-1.72L9.5 4.64A1 1 0 0 0 8 5.5z"/></svg>
              {/if}
            </button>
          {/if}
          <button
            class="icon-btn"
            class:on={showSettings}
            onclick={openSettings}
            aria-expanded={showSettings}
            aria-label={$t("reader.settings")}
            title="{$t('reader.settings')} (S)"
          >
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M4 7h10M18 7h2M4 17h4M12 17h8"/><circle cx="16" cy="7" r="2"/><circle cx="10" cy="17" r="2"/></svg>
          </button>
          <button class="icon-btn" onclick={toggleFullscreen} aria-label={$t("reader.fullscreen")} title="{$t('reader.fullscreen')} (F)">
            {#if isFullscreen}
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3v3a2 2 0 0 1-2 2H3M21 8h-3a2 2 0 0 1-2-2V3M3 16h3a2 2 0 0 1 2 2v3M16 21v-3a2 2 0 0 1 2-2h3"/></svg>
            {:else}
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3H5a2 2 0 0 0-2 2v3M21 8V5a2 2 0 0 0-2-2h-3M3 16v3a2 2 0 0 0 2 2h3M16 21h3a2 2 0 0 0 2-2v-3"/></svg>
            {/if}
          </button>
        </div>
      </div>
    {/if}

    {#if showSettings && showControls}
      <div class="settings-pop" transition:fly={{ y: -6, duration: 140 }} role="dialog" tabindex="-1" aria-label={$t("reader.settings")}>
        <div class="set-row">
          <span class="set-label">{$t("reader.mode")}</span>
          <div class="seg">
            <button class:active={mode === "page"} onclick={() => mode !== "page" && toggleMode()}>{$t("reader.page_mode")}</button>
            <button class:active={mode === "scroll"} onclick={() => mode !== "scroll" && toggleMode()}>{$t("reader.scroll_mode")}</button>
          </div>
        </div>
        {#if mode === "page"}
          <div class="set-row">
            <span class="set-label">{$t("reader.layout")}</span>
            <div class="seg">
              <button class:active={!spread} onclick={() => setLayout("single")}>{$t("reader.single")}</button>
              <button class:active={spread} onclick={() => setLayout("double")} disabled={totalPages < 2}>{$t("reader.double")}</button>
            </div>
          </div>
          {#if spread}
            <label class="set-row check">
              <span class="set-label">
                {$t("reader.cover_alone")}
                <small>{$t("reader.cover_alone_hint")}</small>
              </span>
              <input
                type="checkbox"
                checked={coverAlone}
                onchange={(e) => ($readerCoverAlone = (e.currentTarget as HTMLInputElement).checked ? "on" : "off")}
              />
            </label>
          {/if}
          <div class="set-row">
            <span class="set-label">{$t("reader.direction")}</span>
            <div class="seg">
              <button class:active={!rtl} onclick={() => ($readerDirection = "ltr")}>{$t("reader.ltr")}</button>
              <button class:active={rtl} onclick={() => ($readerDirection = "rtl")}>{$t("reader.rtl")}</button>
            </div>
          </div>
          <div class="set-row">
            <span class="set-label">{$t("reader.fit")}</span>
            <div class="seg">
              <button class:active={!fitWidth} onclick={() => setFit("contain")}>{$t("reader.fit_screen")}</button>
              <button class:active={fitWidth} onclick={() => setFit("width")}>{$t("reader.fit_width")}</button>
            </div>
          </div>
          <div class="set-row">
            <span class="set-label">{$t("reader.auto_every")}</span>
            <div class="seg">
              {#each ["3", "5", "8", "12"] as const as sec (sec)}
                <button class:active={$readerAutoInterval === sec} onclick={() => ($readerAutoInterval = sec)}>{sec}s</button>
              {/each}
            </div>
          </div>
        {/if}
        <div class="shortcuts">
          <div class="set-label">{$t("reader.shortcuts")}</div>
          <dl>
            <dt><kbd>←</kbd><kbd>→</kbd> <kbd>Space</kbd></dt><dd>{$t("reader.key_turn")}</dd>
            <dt><kbd>Home</kbd><kbd>End</kbd></dt><dd>{$t("reader.key_first_last")}</dd>
            <dt><kbd>D</kbd></dt><dd>{$t("reader.key_layout")}</dd>
            <dt><kbd>P</kbd></dt><dd>{$t("reader.key_auto")}</dd>
            <dt><kbd>M</kbd></dt><dd>{$t("reader.key_mode")}</dd>
            <dt><kbd>F</kbd></dt><dd>{$t("reader.key_fullscreen")}</dd>
            <dt><kbd>Ctrl</kbd> + {$t("reader.wheel")}</dt><dd>{$t("reader.key_zoom")}</dd>
            <dt><kbd>Esc</kbd></dt><dd>{$t("reader.key_close")}</dd>
          </dl>
        </div>
      </div>
    {/if}

    {#if mode === "page"}
      <div
        class="page-view"
        class:fit-width={fitWidth}
        class:zoomed={zoom > 1}
        bind:this={pageViewEl}
        onclick={handlePageViewClick}
        ondblclick={handleDblClick}
        onpointerdown={onPointerDown}
        onpointermove={onPointerMove}
        onpointerup={onPointerUp}
        onpointercancel={() => (dragId = null)}
        use:wheelAction
        role="presentation"
      >
        <div
          class="page-stage"
          class:spread={screenPages.length === 2}
          bind:this={stageEl}
          style="transform: translate({tx}px, {ty}px) scale({zoom});"
        >
          {#each screenPages as p, i (p)}
            {@const src = session?.images.get(p) ?? null}
            {@const thumb = session?.thumbs.get(p) ?? null}
            <div class="page-slot" class:slot-left={screenPages.length === 2 && i === 0} class:slot-right={screenPages.length === 2 && i === 1}>
              {#if src}
                {#key src}
                  <img
                    {src}
                    alt={$t("reader.page_alt", { page: p + 1 })}
                    class="page-image"
                    draggable="false"
                    decoding="async"
                    use:fadeIn
                  />
                {/key}
              {:else if session?.failedImages.has(p)}
                <div class="page-status error">
                  <span>{$t("reader.failed_page", { page: p + 1 })}</span>
                  <button class="retry-btn" onclick={(e) => { e.stopPropagation(); session?.retryImage(p); }}>
                    {$t("reader.retry")}
                  </button>
                </div>
              {:else}
                <div class="page-loading">
                  {#if thumb}
                    <img class="page-placeholder" src={thumb} alt="" draggable="false" />
                  {/if}
                  <svg class="arc-spinner" viewBox="0 0 44 44" width="44" height="44" aria-label={$t("reader.loading_page", { page: p + 1 })}>
                    <circle class="arc-track" cx="22" cy="22" r="18" />
                    <circle class="arc-fill" cx="22" cy="22" r="18" />
                  </svg>
                </div>
              {/if}
            </div>
          {/each}
        </div>
      </div>
    {:else}
      <div class="scroll-view" bind:this={scrollContainer} onscroll={handleScroll}>
        {#each { length: totalPages } as _, idx (idx)}
          {@const src = session?.images.get(idx)}
          <div class="scroll-page" use:scrollPageAction={idx}>
            {#if src}
              <img {src} alt={$t("reader.page_alt", { page: idx + 1 })} decoding="async" draggable="false" use:fadeIn />
            {:else if session?.failedImages.has(idx)}
              <div class="scroll-placeholder error">
                {$t("reader.failed_page", { page: idx + 1 })}
                <button class="retry-btn" onclick={() => session?.retryImage(idx)}>{$t("reader.retry")}</button>
              </div>
            {:else}
              <div class="scroll-placeholder"><span class="page-num">{idx + 1}</span></div>
            {/if}
          </div>
        {/each}
      </div>
    {/if}

    {#if showControls}
      <div class="reader-bar bottom-bar" transition:fly={{ y: 24, duration: 180 }}>
        {#if mode === "page"}
          <div
            class="thumb-strip"
            bind:this={stripEl}
            use:stripWheelAction
            role="listbox"
            aria-label={$t("reader.page_previews")}
          >
            {#each { length: totalPages } as _, idx (idx)}
              {@const thumb = session?.thumbs.get(idx)}
              <button
                class="thumb-item"
                class:active={visiblePages.includes(idx)}
                onclick={() => goToPage(idx)}
                use:stripThumbAction={idx}
                aria-label={$t("reader.page_alt", { page: idx + 1 })}
                aria-selected={idx === currentPage}
                role="option"
              >
                {#if thumb}
                  <img src={thumb} alt="" class="thumb-img" draggable="false" loading="lazy" decoding="async" use:fadeIn />
                {:else}
                  <div class="thumb-skeleton"><span>{idx + 1}</span></div>
                {/if}
              </button>
            {/each}
          </div>
        {/if}
        <div class="slider-row">
          <span class="page-label">{pageLabel} / {totalPages}</span>
          <div class="page-slider-wrap">
            <Slider min={1} max={Math.max(1, totalPages)} value={currentPage + 1} onChange={(v) => goToPage(v - 1)} />
          </div>
          <span class="pct-label">{progressPct}%</span>
        </div>
      </div>
    {:else}
      <div class="mini-counter" transition:fade={{ duration: 150 }}>
        {mode === "page" ? pageLabel : currentPage + 1} / {totalPages}{#if autoPlay}&nbsp;·&nbsp;▶{/if}
      </div>
    {/if}
  </div>
{/if}

<style>
  .reader-overlay {
    position: fixed;
    inset: 0;
    z-index: 1000;
    background: #000;
    display: flex;
    flex-direction: column;
    color: #fff;
    user-select: none;
  }
  .reader-overlay.cursor-hidden,
  .reader-overlay.cursor-hidden * {
    cursor: none !important;
  }

  .reader-bar {
    background: linear-gradient(rgba(0, 0, 0, 0.82), rgba(0, 0, 0, 0.72));
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    z-index: 10;
  }

  .top-bar {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0.6rem 1rem;
    padding-top: max(0.6rem, env(safe-area-inset-top));
    border-bottom: 1px solid rgba(255, 255, 255, 0.06);
  }

  .bar-group {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .bottom-bar {
    position: absolute;
    bottom: 0;
    left: 0;
    right: 0;
    display: flex;
    flex-direction: column;
    padding: 0.75rem 1.25rem;
    padding-bottom: max(0.75rem, env(safe-area-inset-bottom));
    gap: 0.5rem;
    border-top: 1px solid rgba(255, 255, 255, 0.06);
  }

  .slider-row {
    display: flex;
    align-items: center;
    gap: 0.9rem;
  }

  .page-slider-wrap {
    flex: 1;
    min-width: 0;
  }

  .pct-label,
  .page-label {
    font-size: 0.75rem;
    color: rgba(255, 255, 255, 0.55);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    min-width: 3.25rem;
  }
  .pct-label { text-align: right; }

  .icon-btn {
    height: 30px;
    border-radius: 8px;
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: rgba(255, 255, 255, 0.07);
    color: #fff;
    font-size: 0.75rem;
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 0.25rem;
    transition: background 0.15s, border-color 0.15s;
    white-space: nowrap;
  }
  .icon-btn { width: 30px; padding: 0; }
  .icon-btn:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }

  @media (hover: hover) {
    .icon-btn:hover {
      background: rgba(255, 255, 255, 0.16);
      border-color: rgba(255, 255, 255, 0.24);
    }
    .thumb-item:hover { opacity: 0.8; }
    .retry-btn:hover { background: rgba(255, 255, 255, 0.1); }
  }

  .reader-title {
    flex: 1;
    min-width: 0;
    font-size: 0.85rem;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    opacity: 0.8;
    font-weight: 500;
  }

  .page-view {
    flex: 1;
    min-height: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
    touch-action: pan-y;
    position: relative;
  }
  .page-view.zoomed {
    cursor: grab;
    touch-action: none;
  }
  .page-view.zoomed:active { cursor: grabbing; }
  .page-view.fit-width {
    overflow-y: auto;
    align-items: flex-start;
  }

  .page-stage {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    transform-origin: center center;
    will-change: transform;
  }
  .page-slot {
    position: relative;
    width: 100%;
    height: 100%;
    min-width: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .spread .page-slot { width: 50%; }
  .page-slot.slot-left { justify-content: flex-end; }
  .page-slot.slot-right { justify-content: flex-start; }
  .page-image {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
    display: block;
  }
  .fit-width .page-stage {
    height: auto;
    min-height: 100%;
    align-items: flex-start;
  }
  .fit-width .page-slot {
    height: auto;
    min-height: 100vh;
  }
  .fit-width .page-image {
    max-height: none;
    width: min(100%, 1100px);
    height: auto;
  }

  .icon-btn.on {
    background: rgba(255, 255, 255, 0.2);
    border-color: rgba(255, 255, 255, 0.32);
  }

  /* Reader settings panel: dark glass, below the top bar on the right. */
  .settings-pop {
    position: absolute;
    top: calc(max(0.6rem, env(safe-area-inset-top)) + 46px);
    right: 0.75rem;
    z-index: 11;
    width: min(340px, calc(100vw - 1.5rem));
    max-height: calc(100vh - 140px);
    overflow-y: auto;
    padding: 0.85rem;
    border-radius: 10px;
    background: rgba(24, 24, 26, 0.94);
    border: 1px solid rgba(255, 255, 255, 0.1);
    box-shadow: 0 16px 40px rgba(0, 0, 0, 0.5);
    display: flex;
    flex-direction: column;
    gap: 0.7rem;
    font-size: 0.8rem;
  }
  .set-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
  }
  .set-row.check { cursor: pointer; }
  .set-row.check input { accent-color: var(--accent); width: 16px; height: 16px; flex-shrink: 0; }
  .set-label {
    color: rgba(255, 255, 255, 0.72);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .set-label small { color: rgba(255, 255, 255, 0.45); font-size: 0.7rem; }
  .seg {
    display: inline-flex;
    padding: 2px;
    border-radius: 7px;
    background: rgba(255, 255, 255, 0.07);
    flex-shrink: 0;
  }
  .seg button {
    border: none;
    background: transparent;
    color: rgba(255, 255, 255, 0.7);
    font-size: 0.75rem;
    padding: 4px 9px;
    border-radius: 5px;
    cursor: pointer;
    white-space: nowrap;
  }
  .seg button.active { background: rgba(255, 255, 255, 0.16); color: #fff; }
  .seg button:disabled { opacity: 0.4; cursor: default; }
  .seg button:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .shortcuts {
    border-top: 1px solid rgba(255, 255, 255, 0.08);
    padding-top: 0.7rem;
  }
  .shortcuts dl {
    margin: 0.5rem 0 0;
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 0.35rem 0.75rem;
    align-items: center;
  }
  .shortcuts dt { white-space: nowrap; color: rgba(255, 255, 255, 0.55); }
  .shortcuts dd { margin: 0; color: rgba(255, 255, 255, 0.72); }
  kbd {
    display: inline-block;
    min-width: 1.4em;
    padding: 1px 5px;
    margin-right: 2px;
    border-radius: 4px;
    border: 1px solid rgba(255, 255, 255, 0.16);
    background: rgba(255, 255, 255, 0.06);
    font: inherit;
    font-size: 0.7rem;
    text-align: center;
    color: rgba(255, 255, 255, 0.85);
  }
  @media (pointer: coarse) {
    .shortcuts { display: none; }
  }

  :global(.page-image.fade-in),
  :global(.scroll-page img.fade-in) {
    transition: opacity 0.18s ease;
  }

  .page-loading {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
  }
  .page-placeholder {
    position: absolute;
    max-width: 100%;
    max-height: 100%;
    width: auto;
    height: 100%;
    object-fit: contain;
    filter: blur(6px) brightness(0.55);
    transform: scale(1.01);
  }
  .arc-spinner {
    position: relative;
    animation: arc-rotate 1s linear infinite;
    overflow: visible;
  }
  .arc-track {
    fill: none;
    stroke: rgba(255, 255, 255, 0.15);
    stroke-width: 4;
  }
  .arc-fill {
    fill: none;
    stroke: var(--accent, #7c3aed);
    stroke-width: 4;
    stroke-linecap: round;
    stroke-dasharray: 84.8 28.3;
  }
  @keyframes arc-rotate {
    to { transform: rotate(360deg); }
  }

  .page-status {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.75rem;
    font-size: 0.85rem;
  }
  .page-status.error { color: #fca5a5; }

  .retry-btn {
    padding: 0.4rem 0.9rem;
    border-radius: 8px;
    border: 1px solid rgba(255, 255, 255, 0.22);
    background: transparent;
    color: #fff;
    cursor: pointer;
    font-size: 0.78rem;
  }

  .mini-counter {
    position: absolute;
    bottom: max(12px, env(safe-area-inset-bottom));
    left: 50%;
    transform: translateX(-50%);
    padding: 3px 10px;
    border-radius: 999px;
    background: rgba(0, 0, 0, 0.55);
    color: rgba(255, 255, 255, 0.75);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    pointer-events: none;
  }

  .scroll-view {
    flex: 1;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
  }
  .scroll-page {
    width: 100%;
    max-width: 900px;
    display: flex;
    justify-content: center;
    flex-shrink: 0;
  }
  .scroll-page img {
    width: 100%;
    height: auto;
    display: block;
  }
  .scroll-placeholder {
    width: 100%;
    aspect-ratio: 1 / 1.414;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 0.5rem;
    font-size: 0.85rem;
    background: rgba(255, 255, 255, 0.03);
  }
  .scroll-placeholder.error { color: #fca5a5; }
  .page-num {
    font-size: 1.8rem;
    font-weight: 200;
    opacity: 0.3;
    font-variant-numeric: tabular-nums;
  }

  .thumb-strip {
    display: flex;
    gap: 4px;
    overflow-x: auto;
    overflow-y: hidden;
    height: 76px;
    align-items: center;
    padding: 0 2px;
    scrollbar-width: none;
  }
  .thumb-strip::-webkit-scrollbar { display: none; }

  .thumb-item {
    flex-shrink: 0;
    width: 52px;
    height: 68px;
    border-radius: 4px;
    overflow: hidden;
    border: 1.5px solid rgba(255, 255, 255, 0.12);
    background: rgba(255, 255, 255, 0.06);
    padding: 0;
    cursor: pointer;
    opacity: 0.5;
    transition: opacity 0.12s, border-color 0.12s, transform 0.12s;
  }
  .thumb-item.active {
    opacity: 1;
    border-color: var(--accent);
    transform: scale(1.08);
  }
  .thumb-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .thumb-skeleton {
    width: 100%;
    height: 100%;
    display: grid;
    place-items: center;
    font-size: 10px;
    color: rgba(255, 255, 255, 0.35);
    background: rgba(255, 255, 255, 0.06);
    animation: skeleton-pulse 1.8s ease-in-out infinite;
  }
  @keyframes skeleton-pulse {
    0%, 100% { opacity: 0.5; }
    50% { opacity: 0.9; }
  }
</style>
